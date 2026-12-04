//! Shared application services independent of the GUI.
mod store;
pub mod artwork;
pub mod playback;
pub mod epg;
pub mod transfers;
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
    Play(Selection, Reply<(Playback, oneshot::Sender<()>)>),
    Capture {
        account: String,
        selection: Selection,
        reply: Reply<transfers::CaptureLink>,
    },
    Details(Entry),
    SyncSeries(String, Reply<usize>),
    PortalFavorites(Option<String>, Reply<usize>),
    Finish(Playback, Option<u64>),
    Epg {
        account: String,
        channel: String,
        force: bool,
        reply: Reply<iptv_library::Guide>,
    },
    Shutdown(oneshot::Sender<()>),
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

pub fn worker(commands: mpsc::UnboundedReceiver<Command>, events: mpsc::UnboundedSender<Event>) {
    worker_with_store(None, commands, events);
}

pub fn worker_with_store(store: Option<Store>, mut commands: mpsc::UnboundedReceiver<Command>, events: mpsc::UnboundedSender<Event>) {
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    rt.block_on(async move {
        let mut portal = None;
        let mut active_account: Option<String> = None;
        let mut captures = tokio::task::JoinSet::new();
        loop {
            let command = tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => command,
                    None => break,
                },
                _ = captures.join_next(), if !captures.is_empty() => continue,
            };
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
                            active_account = Some(account.clone());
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
                        let portal = portal.as_mut().ok_or("Connect first")?;
                        let account = active_account.clone().ok_or("Connect first")?;
                        match portal.series_entries(&movie, season.as_deref()).await {
                            Ok(entries) => {
                                if let Some(store) = &store {
                                    let nodes: Vec<_> = entries.iter().map(|e| iptv_library::SeriesNode { id:e.id.clone(), title:e.title.clone(), number:e.number.clone() }).collect();
                                    store.run(move |db| db.cache_series_nodes(&account,&movie,season.as_deref(),&nodes)).await?;
                                }
                                Ok(entries)
                            }
                            Err(error) => {
                                if let Some(store) = &store {
                                    if let Some(nodes) = store.run(move |db| db.cached_series_nodes(&account,&movie,season.as_deref())).await? {
                                        return Ok(nodes.into_iter().map(|n| SeriesEntry {id:n.id,title:n.title,number:n.number}).collect());
                                    }
                                }
                                Err(error.to_string())
                            }
                        }
                    })
                    .await;
                    continue;
                }
                Command::SyncSeries(movie, reply) => {
                    respond(reply, async {
                        let portal=portal.as_mut().ok_or("Connect first")?;
                        let account=active_account.clone().ok_or("Connect first")?;
                        let store=store.as_ref().ok_or("Library unavailable")?;
                        let (a,m)=(account.clone(),movie.clone());
                        store.run(move|db|db.merge_series(&a,&m,&[],false)).await?;
                        let seasons=portal.series_entries(&movie,None).await.map_err(|e|e.to_string())?;
                        let mut records=Vec::new();
                        let season_nodes:Vec<_>=seasons.iter().map(|s|iptv_library::SeriesNode{id:s.id.clone(),title:s.title.clone(),number:s.number.clone()}).collect();
                        let (a,m)=(account.clone(),movie.clone());
                        store.run(move |db|db.cache_series_nodes(&a,&m,None,&season_nodes)).await?;
                        for (si,season) in seasons.iter().enumerate() {
                            let entries=portal.series_entries(&movie,Some(&season.id)).await.map_err(|e|e.to_string())?;
                            let nodes:Vec<_>=entries.iter().map(|e|iptv_library::SeriesNode{id:e.id.clone(),title:e.title.clone(),number:e.number.clone()}).collect();
                            for (ei,e) in entries.into_iter().enumerate() {
                                records.push(iptv_library::EpisodeRecord{watch_id:serde_json::json!([movie,season.id,e.id]).to_string(),season:season.id.clone(),id:e.id,title:e.title,season_order:si as i64,episode_order:ei as i64});
                            }
                            let (a,m,id)=(account.clone(),movie.clone(),season.id.clone());
                            store.run(move |db|db.cache_series_nodes(&a,&m,Some(&id),&nodes)).await?;
                        }
                        let count=records.len();
                        store.run(move |db|db.merge_series(&account,&movie,&records,true)).await?;
                        Ok(count)
                    }).await;
                    continue;
                }
                Command::PortalFavorites(toggle,reply) => {
                    respond(reply,async {
                        let portal=portal.as_mut().ok_or("Connect first")?;
                        let account=active_account.clone().ok_or("Connect first")?;
                        let store=store.as_ref().ok_or("Library unavailable")?;
                        if let Some(id)=toggle{portal.toggle_live_favorite(&id).await.map_err(|e|e.to_string())?;}
                        let raw=portal.live_favorite_ids().await.map_err(|e|e.to_string())?;
                        let ids=raw.as_array().ok_or("Invalid portal favorite list")?.iter().map(|v|v.as_str().map(str::to_owned).or_else(||v.as_u64().map(|n|n.to_string())).filter(|id|!id.is_empty()&&id.bytes().all(|b|b.is_ascii_digit())).ok_or("Invalid portal favorite ID")).collect::<Result<Vec<_>,_>>()?;
                        let count=ids.len();
                        store.run(move |db|db.replace_portal_favorites(&account,&ids)).await?;
                        Ok(count)
                    }).await;
                    continue;
                }
                Command::Epg { account, channel, force, reply } => {
                    respond(reply,async {
                        if active_account.as_deref() != Some(&account) {
                            return Err("Connect to this channel's portal first".into());
                        }
                        let store=store.as_ref().ok_or("Library unavailable")?;
                        let (a,c)=(account.clone(),channel.clone());
                        let cached=store.run(move|db|db.guide(&a,&c)).await?;
                        let now=epg::unix_now();
                        if !force && cached.as_ref().is_some_and(|g|g.is_fresh(now)){return Ok(cached.unwrap());}
                        let result=async {
                            let portal=portal.as_mut().ok_or("Connect first")?;
                            let raw=portal.short_epg(&channel).await.map_err(|_|"EPG request failed")?;
                            let programs=epg::normalize(&raw)?;
                            let (a,c)=(account.clone(),channel.clone());
                            store.run(move|db|db.replace_guide(&a,&c,now,&programs)).await?;
                            store.run(move|db|db.guide(&account,&channel)).await?.ok_or_else(||"EPG cache unavailable".to_owned())
                        }.await;
                        match result{Ok(g)=>Ok(g),Err(e)=>cached.map(|mut g|{g.refresh_failed=true;g}).ok_or(e)}
                    }).await;
                    continue;
                }
                Command::Play(selection, reply) => {
                    if reply.is_closed() {
                        continue;
                    }
                    match resolve_playback(portal.as_mut(), &selection, false).await {
                        Ok(link) => {
                            // Keep cleanup with the resolving portal if the caller stops
                            // after receiving the reply but before taking ownership.
                            let (accept, accepted) = oneshot::channel();
                            if reply.send(Ok((link.clone(), accept))).is_err()
                                || accepted.await.is_err()
                            {
                                finish_playback(portal.as_mut(), &link, None).await;
                            }
                        }
                        Err(error) => { let _ = reply.send(Err(error)); }
                    }
                    continue;
                }
                Command::Capture { account, selection, reply } => {
                    match portal.as_ref().filter(|_| active_account.as_ref() == Some(&account)) {
                        Some(portal) => {
                            captures.spawn(transfers::resolve_capture(portal.clone(), selection, reply));
                        }
                        None => {
                            let _ = reply.send(Err("Connect to this item's portal first.".into()));
                        }
                    }
                    continue;
                }
                Command::Finish(link, position) => {
                    finish_playback(portal.as_mut(), &link, position).await;
                    continue;
                }
                Command::Shutdown(reply) => {
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(4), async {
                        while captures.join_next().await.is_some() {}
                    }).await;
                    let _ = reply.send(());
                    break;
                }
                Command::Details(entry) => details(portal.as_mut(), store.as_ref(), active_account.as_deref(), entry)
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
    capture: bool,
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
        "live" if capture => portal.create_link(Kind::Live, cmd.ok_or("Missing channel command")?, "").await,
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

async fn details(portal: Option<&mut Stalker>, store: Option<&Store>, account: Option<&str>, entry: Entry) -> Result<String, String> {
    let raw: Value = serde_json::from_str(&entry.item.raw).map_err(|_| "Invalid item")?;
    let cached = if let (Some(store),Some(account))=(store,account) {
        let (a,k,id)=(account.to_owned(),entry.item.kind.clone(),entry.item.id.clone());
        store.run(move |db|db.cached_metadata(&a,&k,&id)).await?
            .and_then(|s|serde_json::from_str::<Value>(&s).ok())
    } else {None};
    let data = if entry.item.kind == "movie" || entry.item.kind == "series" {
        let id=field(&raw,&["movie_id"]).filter(|id|id!="0").unwrap_or_else(||entry.item.id.clone());
        match portal {
            Some(portal)=>match portal.movie_details(&id).await {
                Ok(value)=>value,
                Err(_)=>cached.unwrap_or(raw),
            },
            None=>cached.unwrap_or(raw),
        }
    } else {raw};
    if let (Some(store),Some(account))=(store,account) {
        let (a,k,id,payload)=(account.to_owned(),entry.item.kind.clone(),entry.item.id.clone(),data.to_string());
        store.run(move |db|db.cache_metadata(&a,&k,&id,&payload)).await?;
    }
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

#[derive(Clone,Copy,Debug)]
pub struct SyncProgress { pub processed:usize,pub total:usize,pub failed:usize }
#[derive(Clone,Copy,Debug)]
pub struct SyncReport { pub complete:u64,pub total:u64,pub failed:usize }

/// Dropping the future cancels outstanding requests; completed categories remain committed.
pub async fn sync_catalog(store:&Store,portal:&PortalSender,account:&str,profile:i64,kind:Kind,force:bool,mut progress:impl FnMut(SyncProgress))->Result<SyncReport,String>{
    let ids=store.run(move |db|db.visible_categories(profile,kind_name(kind))).await?;
    let total=ids.len();
    let mut failed=0;
    for (index,id) in ids.into_iter().enumerate(){
        let (a,c)=(account.to_owned(),id.clone());
        if force || !store.run(move |db|db.category_synced(&a,kind_name(kind),&c)).await? {
            let (reply,response)=oneshot::channel();
            portal.send(Command::CategoryItems(kind,id.clone(),reply)).map_err(|_|"Portal worker unavailable")?;
            match response.await.map_err(|_|"Portal worker unavailable")? {
                Ok(items)=>{
                    let a=account.to_owned();
                    store.run(move |db|db.merge_category(&a,kind_name(kind),&id,&items,true)).await?;
                }
                Err(_)=>failed+=1,
            }
        }
        progress(SyncProgress{processed:index+1,total,failed});
    }
    let (total,complete)=store.run(move |db|db.catalog_coverage(profile,kind_name(kind))).await?;
    Ok(SyncReport{complete,total,failed})
}

#[cfg(test)]
mod sync_tests {
    use super::*;
    #[tokio::test]
    async fn sync_skips_exclusions_and_preserves_failed_refresh() {
        let store=Store::new(iptv_library::Library::memory().unwrap());
        let profile=store.run(|db| {
            let p=db.profile("a","p").map_err(|e|e.to_string())?;
            for c in ["good","bad","hidden"] {db.category("a","live",c,c).map_err(|e|e.to_string())?;}
            db.exclude(p,"live","hidden",true).map_err(|e|e.to_string())?;
            db.merge_category("a","live","bad",&[Item{id:"old".into(),kind:"live".into(),parent:None,title:"Old".into(),raw:"{}".into(),added:None}],true).map_err(|e|e.to_string())?;
            Ok::<_,String>(p)
        }).await.unwrap();
        let (tx,mut rx)=mpsc::unbounded_channel();
        let mock=tokio::spawn(async move {
            for expected in ["bad","good"] {
                match rx.recv().await.unwrap() {
                    Command::CategoryItems(_,id,reply)=>{
                        assert_eq!(id,expected);
                        let result=if id=="bad"{Err("mock failure".into())}else{Ok(vec![Item{id:"new".into(),kind:"live".into(),parent:None,title:"New".into(),raw:"{}".into(),added:None}])};
                        assert!(reply.send(result).is_ok());
                    }
                    _=>panic!("unexpected command"),
                }
            }
        });
        let report=sync_catalog(&store,&tx,"a",profile,Kind::Live,true,|_|{}).await.unwrap();
        mock.await.unwrap();
        assert_eq!((report.total,report.complete,report.failed),(2,2,1));
        let ids=store.run(move |db|db.query(profile,"live",None,"",iptv_library::Sort::Name,20,0)).await.unwrap();
        assert_eq!(ids.len(),2);
    }
    #[tokio::test]
    async fn cancel_drops_pending_portal_reply() {
        let store=Store::new(iptv_library::Library::memory().unwrap());
        let profile=store.run(|db| {
            let p=db.profile("a","p").map_err(|e|e.to_string())?;
            db.category("a","live","c","c").map_err(|e|e.to_string())?;
            Ok::<_,String>(p)
        }).await.unwrap();
        let (tx,mut rx)=mpsc::unbounded_channel();
        let mut future=Box::pin(sync_catalog(&store,&tx,"a",profile,Kind::Live,false,|_|{}));
        let command=tokio::select!{c=rx.recv()=>c.unwrap(),_= &mut future=>panic!("sync unexpectedly completed")};
        drop(future);
        match command {Command::CategoryItems(_,_,reply)=>assert!(reply.is_closed()),_=>panic!("unexpected command")}
    }
}

impl From<iptv_library::PersonalItem> for Selection {
    fn from(item:iptv_library::PersonalItem)->Self{
        Self{entry:item.entry,episode:item.episode.map(|(movie,season,id,number)|Episode{movie,season,id,number})}
    }
}
