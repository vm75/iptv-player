//! Shared application services independent of the GUI.
mod store;
pub use store::Store;
use iptv_library::{Entry, Item};
use iptv_providers::stalker::{field, Config, Kind, Playback, SeriesEntry, Stalker};
use serde_json::Value;
use std::future::Future;
use tokio::sync::{mpsc, oneshot};

#[derive(Clone)]
pub struct Episode {
    pub movie: String,
    pub season: String,
    pub id: String,
    pub number: Option<String>,
}

#[derive(Clone)]
pub struct Selection {
    pub entry: Entry,
    pub episode: Option<Episode>,
}

impl Selection {
    pub fn is_live(&self) -> bool {
        self.entry.item.kind == "live"
    }
}

pub type PortalSender = mpsc::UnboundedSender<Command>;
pub type Reply<T> = oneshot::Sender<Result<T, String>>;

pub enum Command {
    Connect {
        config: Config,
        account: String,
        profile: i64,
    },
    Categories(Kind, Reply<Vec<(String, String)>>),
    CategoryItems(Kind, String, Reply<Vec<Item>>),
    SeriesEntries(String, Option<String>, Reply<Vec<SeriesEntry>>),
    Play(Selection, Reply<Playback>),
    Details(Entry),
    Finish(Playback, Option<u64>),
}

pub enum Event {
    Connected { account: String, profile: i64 },
    ConnectFailed(String),
    Details(String),
    Error(String),
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Live => "live",
        Kind::Movie => "movie",
        Kind::Series => "series",
    }
}

pub fn worker(mut commands: mpsc::UnboundedReceiver<Command>, events: mpsc::UnboundedSender<Event>) {
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    rt.block_on(async move {
        let mut portal = None;
        while let Some(command) = commands.recv().await {
            let event = match command {
                Command::Connect {
                    config,
                    account,
                    profile,
                } => {
                    let connection: Result<_, iptv_providers::stalker::Error> = async {
                        let mut pending = Stalker::new(config)?;
                        pending.authenticate().await?;
                        Ok(pending)
                    }
                    .await;
                    match connection {
                        Ok(connected) => {
                            portal = Some(connected);
                            Event::Connected { account, profile }
                        }
                        Err(error) => Event::ConnectFailed(error.to_string()),
                    }
                }
                Command::Categories(kind, reply) => {
                    respond(reply, async {
                        let portal = portal.as_mut().ok_or("Connect first")?;
                        let categories = portal
                            .categories(kind)
                            .await
                            .map_err(|error| error.to_string())?;
                        Ok(categories
                            .iter()
                            .filter_map(|category| {
                                let id = field(category, &["id", "category_id"])?;
                                // The portal wildcard loads the entire section on the server.
                                if id == "*" {
                                    return None;
                                }
                                let name = field(category, &["title", "name", "category_name"])
                                    .unwrap_or_else(|| id.clone());
                                Some((id, name))
                            })
                            .collect())
                    })
                    .await;
                    continue;
                }
                Command::CategoryItems(kind, id, reply) => {
                    respond(reply, async {
                        let portal = portal.as_mut().ok_or("Connect first")?;
                        category_items(portal, kind, &id).await
                    })
                    .await;
                    continue;
                }
                Command::SeriesEntries(movie, season, reply) => {
                    respond(reply, async {
                        portal
                            .as_mut()
                            .ok_or("Connect first")?
                            .series_entries(&movie, season.as_deref())
                            .await
                            .map_err(|error| error.to_string())
                    })
                    .await;
                    continue;
                }
                Command::Play(selection, reply) => {
                    if reply.is_closed() {
                        continue;
                    }
                    let result = resolve_playback(portal.as_mut(), &selection).await;
                    if let Err(Ok(link)) = reply.send(result) {
                        finish_playback(portal.as_mut(), &link, None).await;
                    }
                    continue;
                }
                Command::Finish(link, position) => {
                    finish_playback(portal.as_mut(), &link, position).await;
                    continue;
                }
                Command::Details(entry) => details(portal.as_mut(), entry)
                    .await
                    .map_or_else(Event::Error, Event::Details),
            };
            if events.send(event).is_err() {
                break;
            }
        }
    });
}

async fn respond<T>(mut reply: Reply<T>, request: impl Future<Output = Result<T, String>>) {
    let result = tokio::select! {
        biased;
        _ = reply.closed() => return,
        result = request => result,
    };
    let _ = reply.send(result);
}

async fn category_items(
    portal: &mut Stalker,
    kind: Kind,
    category: &str,
) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    let mut page = 1;
    loop {
        let data = portal
            .catalog_page(kind, category, page)
            .await
            .map_err(|error| error.to_string())?;
        let pages = data.total_pages();
        if pages > 10_000 || (data.rows.is_empty() && page < pages) {
            return Err("Incomplete catalog page".into());
        }
        for row in data.rows {
            if let (Some(id), Some(title)) = (
                field(&row, &["id", "movie_id", "channel_id", "video_id"]),
                field(&row, &["name", "title"]),
            ) {
                items.push(Item {
                    id,
                    kind: kind_name(kind).into(),
                    parent: None,
                    title,
                    raw: row.to_string(),
                    added: field(&row, &["added", "added_at"]).and_then(|value| value.parse().ok()),
                });
            }
        }
        if page >= pages {
            return Ok(items);
        }
        page += 1;
    }
}

async fn resolve_playback(
    portal: Option<&mut Stalker>,
    selection: &Selection,
) -> Result<Playback, String> {
    let portal = portal.ok_or("Connect first")?;
    if let Some(episode) = &selection.episode {
        return portal
            .resolve_video(
                &episode.movie,
                Some(&episode.season),
                Some(&episode.id),
                episode.number.as_deref(),
            )
            .await
            .map_err(|error| error.to_string());
    }

    let item = &selection.entry.item;
    let raw: Value = serde_json::from_str(&item.raw).map_err(|_| "Invalid item")?;
    let cmd = raw["cmd"].as_str().filter(|cmd| !cmd.trim().is_empty());
    match item.kind.as_str() {
        "live" => {
            portal
                .resolve_channel(&item.id, cmd.ok_or("Missing channel command")?)
                .await
        }
        "movie" => {
            let movie = field(&raw, &["movie_id", "id", "video_id"]).filter(|id| id != "0");
            portal
                .resolve_video_with_command(
                    movie.as_deref().unwrap_or(&item.id),
                    None,
                    None,
                    None,
                    cmd,
                )
                .await
        }
        _ => return Err("Select a channel, movie, or episode.".into()),
    }
    .map_err(|error| error.to_string())
}

async fn finish_playback(portal: Option<&mut Stalker>, link: &Playback, position: Option<u64>) {
    if let Some(portal) = portal {
        if let Err(error) = portal.finish_playback(link, position).await {
            let _ = error; // Avoid logging signed stream URLs.
        }
    }
}

async fn details(portal: Option<&mut Stalker>, entry: Entry) -> Result<String, String> {
    let raw: Value = serde_json::from_str(&entry.item.raw).map_err(|_| "Invalid item")?;
    let data = if entry.item.kind == "movie" {
        portal
            .ok_or("Connect first")?
            .movie_details(&entry.item.id)
            .await
            .map_err(|error| error.to_string())?
    } else {
        raw
    };
    Ok([
        "name",
        "title",
        "description",
        "plot",
        "year",
        "director",
        "actors",
    ]
    .iter()
    .filter_map(|key| field(&data, &[*key]).map(|value| format!("{key}: {value}")))
    .collect::<Vec<_>>()
    .join("\n"))
}


#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn disconnected_worker_rejects_catalog_requests() {
        let (tx,rx)=mpsc::unbounded_channel();
        let (events,_)=mpsc::unbounded_channel();
        let handle=std::thread::spawn(move || worker(rx,events));
        let (reply,result)=oneshot::channel();
        assert!(tx.send(Command::Categories(Kind::Live,reply)).is_ok());
        assert_eq!(result.await.unwrap().unwrap_err(),"Connect first");
        drop(tx);
        handle.join().unwrap();
    }
    #[tokio::test]
    async fn store_serializes_jobs() {
        let store=Store::new(iptv_library::Library::memory().unwrap());
        let p=store.run(|db| db.profile("account","profile")).await.unwrap();
        assert_eq!(p,store.run(|db| db.profile("account","profile")).await.unwrap());
        store.flush();
    }
}
