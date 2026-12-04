mod catalog;
mod diagnostics;
mod picker;
mod portal_settings;
mod store;

use catalog::Catalog;
use gst::prelude::*;
use gtk::{glib, prelude::*};
use iptv_library::{Entry, Item, Library};
use iptv_providers::stalker::{field, Config, Kind, Playback, Stalker};
use portal_settings::PortalSettings;
use serde_json::Value;
use std::{cell::RefCell, future::Future, rc::Rc, time::Duration};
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
    Play(Entry),
    Details(Entry),
    Finish(Playback, Option<u64>),
}

enum Event {
    Connected { account: String, profile: i64 },
    ConnectFailed(String),
    Playing(Entry, Playback),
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
                command => playback_command(&mut portal, command)
                    .await
                    .unwrap_or_else(Event::Error),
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

async fn playback_command(portal: &mut Option<Stalker>, command: Command) -> Result<Event, String> {
    let portal = portal.as_mut().ok_or("Connect first")?;
    match command {
        Command::Play(entry) => {
            let raw: Value = serde_json::from_str(&entry.item.raw).map_err(|_| "Invalid item")?;
            let link = match entry.item.kind.as_str() {
                "live" => {
                    portal
                        .resolve_channel(
                            &entry.item.id,
                            raw["cmd"].as_str().ok_or("Missing channel command")?,
                        )
                        .await
                }
                "movie" => portal.resolve_video(&entry.item.id, None, None, None).await,
                _ => return Err("Series navigation is not implemented yet".into()),
            }
            .map_err(|error| error.to_string())?;
            Ok(Event::Playing(entry, link))
        }
        Command::Details(entry) => {
            let raw: Value = serde_json::from_str(&entry.item.raw).map_err(|_| "Invalid item")?;
            let data = if entry.item.kind == "movie" {
                portal
                    .movie_details(&entry.item.id)
                    .await
                    .map_err(|error| error.to_string())?
            } else {
                raw
            };
            let text = [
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
            .join("\n");
            Ok(Event::Details(text))
        }
        Command::Finish(link, position) => {
            portal
                .finish_playback(&link, position)
                .await
                .map_err(|error| error.to_string())?;
            Ok(Event::Details("Playback stopped".into()))
        }
        _ => unreachable!("handled in the portal worker"),
    }
}

struct ActivePlayback {
    profile: i64,
    entry: Entry,
    link: Playback,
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
    let play = gtk::Button::with_label("Play / resume");
    let pause = gtk::Button::with_label("Pause");
    let stop = gtk::Button::with_label("Stop");
    let favorite = gtk::Button::with_label("Favorite");
    let watched = gtk::Button::with_label("Watched");
    let details = gtk::Button::with_label("Details");
    for button in [&play, &pause, &stop, &favorite, &watched, &details] {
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

    let player = setup_player(&picture, &info);
    let active = Rc::new(RefCell::new(None));
    {
        let portal = portal.clone();
        let status = portal_status.clone();
        let catalog = catalog.clone();
        let player = player.clone();
        let controls = controls.clone();
        let active = active.clone();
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
            if let Some(player) = &player {
                finish(&active, player, &portal, &store, false);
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
    for (button, action) in [
        (&details, Command::Details as fn(Entry) -> Command),
        (&play, Command::Play),
    ] {
        let catalog = catalog.clone();
        let portal = portal.clone();
        button.connect_clicked(move |_| {
            if let Some(entry) = catalog.selected_entry() {
                let _ = portal.send(action(entry));
            }
        });
    }

    let playback_sources = player.as_ref().map(|player| {
        let player = player.clone();
        {
            let player = player.clone();
            pause.connect_clicked(move |_| {
                let next = if player.current_state() == gst::State::Playing {
                    gst::State::Paused
                } else {
                    gst::State::Playing
                };
                let _ = player.set_state(next);
            });
        }
        {
            let (player, active, portal, store) = (
                player.clone(),
                active.clone(),
                portal.clone(),
                store.clone(),
            );
            stop.connect_clicked(move |_| finish(&active, &player, &portal, &store, false));
        }
        let guard = {
            let (player, active, portal, store, info) = (
                player.clone(),
                active.clone(),
                portal.clone(),
                store.clone(),
                info.clone(),
            );
            player
                .bus()
                .expect("bus")
                .add_watch_local(move |_, message| {
                    match message.view() {
                        gst::MessageView::Eos(..) => {
                            finish(&active, &player, &portal, &store, true)
                        }
                        gst::MessageView::Error(..) => {
                            info.set_text("Playback failed");
                            finish(&active, &player, &portal, &store, false);
                        }
                        _ => {}
                    }
                    glib::ControlFlow::Continue
                })
                .expect("bus watch")
        };
        let (active, store) = (active.clone(), store.clone());
        let checkpoint = glib::timeout_add_local(Duration::from_secs(10), move || {
            checkpoint(&active, &player, &store, false);
            glib::ControlFlow::Continue
        });
        (guard, checkpoint)
    });
    if player.is_none() {
        for button in [&play, &pause, &stop] {
            button.set_sensitive(false);
        }
    }

    let event_task = {
        let (catalog, portal, store, player, active, connect) = (
            catalog.clone(),
            portal.clone(),
            store.clone(),
            player.clone(),
            active.clone(),
            connect.clone(),
        );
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
                    Event::Playing(entry, link) => {
                        if !connect.is_sensitive() {
                            continue;
                        }
                        let (Some(player), Some(profile)) = (&player, catalog.profile()) else {
                            continue;
                        };
                        finish(&active, player, &portal, &store, false);
                        player.set_property("uri", link.url.as_str());
                        let _ = player.set_state(gst::State::Playing);
                        if entry.position > 0 && !entry.watched {
                            let player = player.clone();
                            let position = gst::ClockTime::from_seconds(entry.position as u64);
                            glib::timeout_add_local_once(Duration::from_secs(2), move || {
                                let _ = player.seek_simple(
                                    gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                                    position,
                                );
                            });
                        }
                        info.set_text(&entry.item.title);
                        active.replace(Some(ActivePlayback {
                            profile,
                            entry,
                            link,
                        }));
                    }
                }
            }
        })
    };

    let playback_sources = RefCell::new(playback_sources);
    window.connect_close_request(move |_| {
        catalog.cancel_loads();
        event_task.abort();
        if let Some(player) = &player {
            finish(&active, player, &portal, &store, false);
        }
        if let Some((_, checkpoint)) = playback_sources.take() {
            checkpoint.remove();
        }
        glib::Propagation::Proceed
    });
    window.present();
    if auto_connect {
        connect.emit_clicked();
    }
}

fn setup_player(picture: &gtk::Picture, info: &gtk::Label) -> Option<gst::Element> {
    let player = match gst::ElementFactory::make("playbin").build() {
        Ok(player) => player,
        Err(_) => {
            info.set_text("GStreamer playbin is missing");
            return None;
        }
    };
    let sink = match gst::ElementFactory::make("gtk4paintablesink").build() {
        Ok(sink) => sink,
        Err(_) => {
            info.set_text("Install GStreamer gtk4paintablesink plugin");
            return None;
        }
    };
    let paintable = sink.property::<gtk::gdk::Paintable>("paintable");
    picture.set_paintable(Some(&paintable));
    player.set_property("video-sink", &sink);
    Some(player)
}

fn checkpoint(
    active: &RefCell<Option<ActivePlayback>>,
    player: &gst::Element,
    store: &Store,
    finished: bool,
) -> Option<u64> {
    let active = active.borrow();
    let ActivePlayback { profile, entry, .. } = active.as_ref()?;
    let position = player
        .query_position::<gst::ClockTime>()
        .map(|time| time.seconds())
        .unwrap_or(0);
    let duration = player
        .query_duration::<gst::ClockTime>()
        .map(|time| time.seconds())
        .unwrap_or(0);
    let (profile, kind, id) = (*profile, entry.item.kind.clone(), entry.item.id.clone());
    let _ = store.post(move |db| {
        if let Err(error) = db.progress(
            profile,
            &kind,
            &id,
            position as i64,
            duration as i64,
            finished && kind != "live",
        ) {
            eprintln!("Could not save playback progress: {error}");
        }
    });
    Some(position)
}

fn finish(
    active: &RefCell<Option<ActivePlayback>>,
    player: &gst::Element,
    portal: &PortalSender,
    store: &Store,
    finished: bool,
) {
    let position = checkpoint(active, player, store, finished);
    let _ = player.set_state(gst::State::Null);
    if let Some(playback) = active.take() {
        let _ = portal.send(Command::Finish(playback.link, position));
    }
}
