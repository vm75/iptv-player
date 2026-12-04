mod catalog;
mod diagnostics;
mod picker;
mod player;
mod portal_settings;
mod series;
mod store;

use catalog::Catalog;
use gtk::{glib, prelude::*};
use iptv_library::{Entry, Item, Library};
use iptv_providers::stalker::{field, Config, Kind, Playback, SeriesEntry, Stalker};
use player::{Player, Selection};
use portal_settings::PortalSettings;
use serde_json::Value;
use series::SeriesBrowser;
use std::future::Future;
use store::Store;
use tokio::sync::{mpsc, oneshot};

type PortalSender = mpsc::UnboundedSender<Command>;
type Reply<T> = oneshot::Sender<Result<T, String>>;

enum Command {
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

enum Event {
    Connected { account: String, profile: i64 },
    ConnectFailed(String),
    Details(String),
    Error(String),
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Live => "live",
        Kind::Movie => "movie",
        Kind::Series => "series",
    }
}

fn worker(mut commands: mpsc::UnboundedReceiver<Command>, events: mpsc::UnboundedSender<Event>) {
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
            diagnostics::log(format_args!("Could not finish portal playback: {error}"));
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

fn main() {
    gst::init().expect("GStreamer initialization");
    let app = gtk::Application::builder()
        .application_id("org.iptvplayer.desktop")
        .build();
    app.connect_activate(build);
    app.run();
}

fn build(app: &gtk::Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }

    let path = glib::user_data_dir().join("iptv-player");
    if let Err(error) = std::fs::create_dir_all(&path) {
        eprintln!("Cannot create application data directory: {error}");
        return;
    }
    let library = match Library::open(path.join("library.sqlite")) {
        Ok(library) => library,
        Err(error) => {
            eprintln!("Database error: {error}");
            return;
        }
    };
    let store = Store::new(library);
    {
        let store = store.clone();
        app.connect_shutdown(move |_| store.flush());
    }
    let (portal, commands) = mpsc::unbounded_channel();
    let (event_sender, mut events) = mpsc::unbounded_channel();
    std::thread::spawn(move || worker(commands, event_sender));

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("IPTV Player")
        .default_width(1200)
        .default_height(760)
        .build();
    if let Some(display) = gtk::gdk::Display::default() {
        diagnostics::log(format_args!("display backend={}", display.type_().name()));
    }
    diagnostics::window_input("main window", &window);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.set_margin_top(10);
    root.set_margin_bottom(10);
    root.set_margin_start(10);
    root.set_margin_end(10);
    window.set_child(Some(&root));

    let settings_path = path.join("portal.json");
    let auto_connect = settings_path.is_file();
    let portal_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let settings = gtk::Button::with_label("Portal settings");
    let connect = gtk::Button::with_label("Connect");
    let portal_status = gtk::Label::builder().xalign(0.0).wrap(true).build();
    if !auto_connect {
        portal_status.set_text("Configure a portal, then connect.");
    }
    portal_bar.append(&settings);
    portal_bar.append(&connect);
    portal_bar.append(&portal_status);
    root.append(&portal_bar);
    {
        let parent = window.downgrade();
        let path = settings_path.clone();
        let status = portal_status.clone();
        settings.connect_clicked(move |_| {
            if let Some(window) = parent.upgrade() {
                portal_settings::show(&window, &path, &status);
            }
        });
    }

    let catalog = Catalog::new(&window, store.clone(), portal.clone());
    root.append(&catalog.toolbar);
    let split = gtk::Paned::new(gtk::Orientation::Horizontal);
    split.set_vexpand(true);
    split.set_position(360);
    split.set_start_child(Some(&catalog.scroller));
    let right = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let picture = gtk::Picture::new();
    picture.set_vexpand(true);
    picture.set_can_shrink(true);
    right.append(&picture);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let play = gtk::Button::with_label("Play / Browse series");
    let pause = gtk::Button::with_label("Pause");
    let stop = gtk::Button::with_label("Stop");
    let favorite = gtk::Button::with_label("Favorite");
    let watched = gtk::Button::with_label("Watched");
    let details_button = gtk::Button::with_label("Details");
    for button in [&play, &pause, &stop, &favorite, &watched, &details_button] {
        controls.append(button);
    }
    right.append(&controls);
    let info = gtk::Label::builder().wrap(true).xalign(0.0).build();
    right.append(&info);
    split.set_end_child(Some(&right));
    root.append(&split);
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    footer.append(&catalog.activity);
    footer.append(&catalog.count);
    root.append(&footer);

    let player = Player::new(&picture, &info, portal.clone(), store.clone());
    let series = SeriesBrowser::new(portal.clone(), {
        let player = player.clone();
        let catalog = catalog.clone();
        move |episode| {
            if let (Some(player), Some(profile)) = (&player, catalog.profile()) {
                player.play(profile, episode);
            }
        }
    });
    right.prepend(&series.panel);
    {
        let portal = portal.clone();
        let status = portal_status.clone();
        let catalog = catalog.clone();
        let player = player.clone();
        let controls = controls.clone();
        let series = series.clone();
        let store = store.clone();
        let window = window.downgrade();
        connect.connect_clicked(move |button| {
            let settings = match PortalSettings::load(&settings_path) {
                Ok(Some(settings)) => settings,
                Ok(None) => return status.set_text("Save portal settings before connecting."),
                Err(error) => {
                    return status.set_text(&format!("Could not load portal settings: {error}"))
                }
            };
            let config = match settings.config() {
                Ok(config) => config,
                Err(error) => return status.set_text(&format!("Invalid portal URL: {error}")),
            };
            let endpoint = match config.portal_endpoint() {
                Ok(endpoint) => endpoint,
                Err(error) => return status.set_text(&error.to_string()),
            };
            let account = format!("{}|{}", endpoint, config.mac);
            catalog.cancel_loads();
            series.close();
            if let Some(player) = &player {
                player.stop();
            }

            button.set_sensitive(false);
            catalog.toolbar.set_sensitive(false);
            controls.set_sensitive(false);
            status.set_text("Connecting…");
            let button = button.clone();
            let portal = portal.clone();
            let catalog = catalog.clone();
            let controls = controls.clone();
            let status = status.clone();
            let store = store.clone();
            let window = window.clone();
            glib::MainContext::default().spawn_local(async move {
                let profile_account = account.clone();
                let profile = store
                    .run(move |db| db.profile(&profile_account, &settings.profile))
                    .await;
                if !window.upgrade().is_some_and(|window| window.is_visible()) {
                    return;
                }
                let result = match profile {
                    Ok(profile) => portal
                        .send(Command::Connect {
                            config,
                            account,
                            profile,
                        })
                        .map_err(|_| "The portal worker is unavailable.".to_owned()),
                    Err(error) => Err(format!("Could not open profile: {error}")),
                };
                if let Err(error) = result {
                    status.set_text(&error);
                    button.set_sensitive(true);
                    catalog.toolbar.set_sensitive(true);
                    controls.set_sensitive(true);
                }
            });
        });
    }

    for (button, is_favorite) in [(&favorite, true), (&watched, false)] {
        let catalog = catalog.clone();
        let store = store.clone();
        button.connect_clicked(move |_| {
            let Some(entry) = catalog.selected_entry() else {
                return;
            };
            let Some(profile) = catalog.profile() else {
                return;
            };
            let catalog = catalog.clone();
            let store = store.clone();
            glib::MainContext::default().spawn_local(async move {
                let result = store
                    .run(move |db| {
                        if is_favorite {
                            db.favorite(profile, &entry.item.kind, &entry.item.id, !entry.favorite)
                        } else {
                            db.mark(profile, &entry.item.kind, &entry.item.id, !entry.watched)
                        }
                    })
                    .await;
                match result {
                    Ok(()) => catalog.refresh_rows(),
                    Err(error) => catalog
                        .activity
                        .set_text(&format!("Could not update title: {error}")),
                }
            });
        });
    }
    {
        let catalog = catalog.clone();
        let portal = portal.clone();
        details_button.connect_clicked(move |_| {
            if let Some(entry) = catalog.selected_entry() {
                let _ = portal.send(Command::Details(entry));
            }
        });
    }
    {
        let catalog = catalog.clone();
        let player = player.clone();
        let series = series.clone();
        play.connect_clicked(move |_| {
            let (Some(entry), Some(profile)) = (catalog.selected_entry(), catalog.profile()) else {
                return;
            };
            let raw: Value = serde_json::from_str(&entry.item.raw).unwrap_or_default();
            let series_flag = &raw["is_series"];
            if entry.item.kind == "series"
                || series_flag == true
                || series_flag == 1
                || series_flag == "1"
            {
                let movie = field(&raw, &["movie_id"])
                    .filter(|id| id != "0")
                    .unwrap_or(entry.item.id);
                series.open(movie, entry.item.title);
            } else if let Some(player) = &player {
                series.close();
                player.play(
                    profile,
                    Selection {
                        entry,
                        episode: None,
                    },
                );
            }
        });
    }
    if let Some(player) = &player {
        pause.connect_clicked({
            let player = player.clone();
            move |_| player.toggle_pause()
        });
        stop.connect_clicked({
            let player = player.clone();
            move |_| player.stop()
        });
    } else {
        pause.set_sensitive(false);
        stop.set_sensitive(false);
    }

    let event_task = {
        let (catalog, player, connect) = (catalog.clone(), player.clone(), connect.clone());
        glib::MainContext::default().spawn_local(async move {
            while let Some(event) = events.recv().await {
                match event {
                    Event::Connected { account, profile } => {
                        if player.is_some() {
                            info.set_text("");
                        }
                        portal_status.set_text("Connected.");
                        connect.set_sensitive(true);
                        catalog.toolbar.set_sensitive(true);
                        controls.set_sensitive(true);
                        catalog.connected(account, profile);
                    }
                    Event::ConnectFailed(error) => {
                        portal_status.set_text(&format!("Connection failed: {error}"));
                        connect.set_sensitive(true);
                        catalog.toolbar.set_sensitive(true);
                        controls.set_sensitive(true);
                    }
                    Event::Error(error) | Event::Details(error) => info.set_text(&error),
                }
            }
        })
    };

    window.connect_close_request(move |_| {
        catalog.cancel_loads();
        series.close();
        event_task.abort();
        if let Some(player) = &player {
            player.stop();
        }
        glib::Propagation::Proceed
    });
    window.present();
    if auto_connect {
        connect.emit_clicked();
    }
}
