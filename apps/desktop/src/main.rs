mod catalog;
mod diagnostics;
mod picker;
mod player;
mod playback_controls;
mod personal;
mod portal_settings;
#[cfg(test)]
mod portal_smoke;
mod series;
mod store;
mod transfers;

use catalog::Catalog;
use gtk::{glib, prelude::*};
use media_hub_library::Library;
use media_hub_providers::stalker::video_id;
use media_hub_core::{Command, Event, PortalSender, kind_name, worker_with_store};
use player::{Player, Selection};
use portal_settings::PortalSettings;
use serde_json::Value;
use series::SeriesBrowser;
use store::Store;
use tokio::sync::mpsc;

fn main() {
    gst::init().expect("GStreamer initialization");
    let app = gtk::Application::builder()
        .application_id("org.iptvplayer.desktop")
        .build();
    app.connect_activate(build);
    app.run();
}

fn prepare_data_dir(path: &std::path::Path) -> std::io::Result<()> {
    let mut directory = std::fs::DirBuilder::new();
    directory.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        directory.mode(0o700).create(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    directory.create(path)
}

fn build(app: &gtk::Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }

    let path = glib::user_data_dir().join("media-hub");
    if let Err(error) = prepare_data_dir(&path) {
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
    let transfers = media_hub_core::transfers::Transfers::open(path.join("downloads"), store.clone(), portal.clone());
    let worker_store=store.clone();
    std::thread::spawn(move || worker_with_store(Some(worker_store), commands, event_sender));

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
    let downloads = gtk::Button::with_label("Downloads");
    let portal_status = gtk::Label::builder().xalign(0.0).wrap(true).build();
    if !auto_connect {
        portal_status.set_text("Configure a portal, then connect.");
    }
    portal_bar.append(&settings);
    portal_bar.append(&connect);
    portal_bar.append(&downloads);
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
    let sidebar = gtk::Stack::new();
    sidebar.set_hhomogeneous(false);
    sidebar.set_vhomogeneous(false);
    sidebar.add_named(&catalog.scroller, Some("catalog"));
    split.set_start_child(Some(&sidebar));
    let right = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let picture = gtk::Picture::new();
    picture.set_vexpand(true);
    picture.set_can_shrink(true);
    right.append(&picture);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let play = gtk::Button::with_label("Play / Browse series");
    let favorite = gtk::Button::with_label("Favorite");
    let watched = gtk::Button::with_label("Watched");
    let details_button = gtk::Button::with_label("Details");
    let sync_series = gtk::Button::with_label("Sync episodes");
    let capture = gtk::Button::with_label("Download / Record");
    for button in [&play, &favorite, &watched, &details_button, &sync_series, &capture] {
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
    {
        let (catalog, transfers) = (catalog.clone(), transfers.clone());
        capture.connect_clicked(move |_| {
            if let Some(entry) = catalog.selected_entry() {
                transfers::enqueue(&transfers, &catalog, Selection { entry, episode: None });
            } else {
                catalog.activity.set_text("Select a movie or live channel first.");
            }
        });
    }
    {
        let (catalog, transfers, store, player) =
            (catalog.clone(), transfers.clone(), store.clone(), player.clone());
        let parent = window.downgrade();
        let path = settings_path.clone();
        downloads.connect_clicked(move |_| {
            let Some(parent) = parent.upgrade() else { return };
            match &transfers {
                Ok(transfers) => transfers::open(&parent, transfers, &catalog, store.clone(), player.clone(), &path),
                Err(error) => catalog.activity.set_text(error),
            }
        });
    }
    let series = SeriesBrowser::new(
        portal.clone(),
        store.clone(),
        {
            let player = player.clone();
            let catalog = catalog.clone();
            move |episode| {
                if let (Some(player), Some(profile)) = (&player, catalog.profile()) {
                    player.play(profile, episode);
                }
            }
        },
        {
            let catalog = catalog.clone();
            let transfers = transfers.clone();
            move |episode| transfers::enqueue(&transfers, &catalog, episode)
        },
        {
            let catalog = catalog.clone();
            let transfers = transfers.clone();
            move || {
                transfers.as_ref().map_err(Clone::clone)?;
                catalog.account().ok_or_else(|| "Connect to this series' portal first".into())
            }
        },
    );
    sidebar.add_named(&series.panel, Some("series"));
    series.panel.connect_visible_notify({
        let sidebar = sidebar.downgrade();
        move |panel| {
            if let Some(sidebar) = sidebar.upgrade() {
                sidebar.set_visible_child_name(if panel.get_visible() { "series" } else { "catalog" });
            }
        }
    });
    if let Some(player) = &player {
        let (catalog_ref, series_ref) = (std::rc::Rc::downgrade(&catalog), std::rc::Rc::downgrade(&series));
        player.connect_started(move |profile, selection| {
            if let Some(series) = series_ref.upgrade() {
                if let Some(episode) = &selection.episode {
                    series.show_playing(profile, episode);
                } else {
                    series.close();
                }
            }
            if selection.is_live() {
                if let Some(catalog) = catalog_ref.upgrade() {
                    catalog.select_channel(&selection.entry.item.id);
                }
            }
        });
        playback_controls::install(
            &window, &right, [sidebar.upcast_ref(), catalog.toolbar.upcast_ref(),
                portal_bar.upcast_ref(), footer.upcast_ref(), controls.upcast_ref()],
            &catalog, player.clone(), store.clone(), portal.clone(),
        );
    }
    personal::install(&window,&catalog.toolbar,catalog.clone(),store.clone(),portal.clone(),player.clone(),series.clone(),settings_path.clone());
    {
        let portal = portal.clone();
        let status = portal_status.clone();
        let catalog = catalog.clone();
        let player = player.clone();
        let controls = controls.clone();
        let series = series.clone();
        let store = store.clone();
        let transfers = transfers.clone();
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
            let account = media_hub_library::portal_account_key(endpoint.as_str(), &config.mac);
            catalog.cancel_loads();
            series.close();
            if let Some(player) = &player {
                player.stop();
            }
            if let Ok(transfers) = &transfers {
                transfers.disconnected();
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
                    Ok(profile) => {
                        catalog.set_scope(account.clone(), profile, endpoint.to_string(), false);
                        catalog.toolbar.set_sensitive(true);
                        controls.set_sensitive(true);
                        portal.send(Command::Connect { config, account, profile })
                            .map_err(|_| "The portal worker is unavailable.".to_owned())
                    }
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

    {
        let catalog=catalog.clone();
        let portal=portal.clone();
        sync_series.connect_clicked(move |_| {
            let (Some(entry), Some(profile)) = (catalog.selected_entry(), catalog.profile()) else {return;};
            if entry.item.kind!="series" {return;}
            let raw:Value=serde_json::from_str(&entry.item.raw).unwrap_or_default();
            let movie=video_id(&raw).unwrap_or(entry.item.id);
            let (reply,response)=tokio::sync::oneshot::channel();
            if portal.send(Command::SyncSeries(profile,movie,reply)).is_err() {return;}
            let catalog=catalog.clone();
            glib::MainContext::default().spawn_local(async move {
                catalog.activity.set_text("Synchronizing episodes…");
                match response.await {
                    Ok(Ok(n))=>catalog.activity.set_text(&format!("Synchronized {n} episodes")),
                    Ok(Err(e))=>catalog.activity.set_text(&e),
                    Err(_)=>catalog.activity.set_text("Episode synchronization canceled"),
                }
            });
        });
    }
    {
        let cache=media_hub_core::artwork::ArtworkCache::new(path.join("artwork"),256*1024*1024);
        let runtime=std::rc::Rc::new(tokio::runtime::Runtime::new().expect("artwork runtime"));
        let preview=gtk::Picture::new();
        preview.set_size_request(160,100);
        preview.set_visible(false);
        right.append(&preview);
        let weak=std::rc::Rc::downgrade(&catalog);
        let pending=std::rc::Rc::new(std::cell::RefCell::new(None::<glib::JoinHandle<()>>));
        let fetch_pending=std::rc::Rc::new(std::cell::RefCell::new(None::<tokio::task::AbortHandle>));
        let store=store.clone();
        catalog.connect_selection_changed(move || {
            if let Some(task)=pending.borrow_mut().take(){task.abort();}
            if let Some(task)=fetch_pending.borrow_mut().take(){task.abort();}
            preview.set_visible(false);
            let Some(catalog)=weak.upgrade() else{return;};
            let (Some(entry),Some(account),Some(base))=(catalog.selected_entry(),catalog.account(),catalog.endpoint()) else{return;};
            let Ok(cache)=&cache else{return;};
            let cache=cache.clone();
            let preview=preview.clone();
            let store=store.clone();
            let runtime=runtime.clone();
            let fetch_pending=fetch_pending.clone();
            let task=glib::MainContext::default().spawn_local(async move {
                let raw:Value=serde_json::from_str(&entry.item.raw).unwrap_or_default();
                let (a,k,id)=(account.clone(),entry.item.kind.clone(),entry.item.id.clone());
                let cached=store.run(move |db|db.cached_metadata(&a,&k,&id)).await.ok().flatten()
                    .and_then(|s|serde_json::from_str::<Value>(&s).ok());
                let url=cached.as_ref().and_then(media_hub_core::artwork::artwork_url)
                    .or_else(||media_hub_core::artwork::artwork_url(&raw))
                    .and_then(|url|media_hub_core::artwork::resolve_artwork_url(&base,&url));
                let Some(url)=url else{return;};
                let request=runtime.spawn(async move {cache.get(&url).await});
                fetch_pending.replace(Some(request.abort_handle()));
                if let Ok(Ok(file))=request.await {
                    preview.set_filename(Some(file));
                    preview.set_visible(true);
                }
            });
            pending.replace(Some(task));
        });
    }
    for (button, is_favorite) in [(&favorite, true), (&watched, false)] {
        let catalog = catalog.clone();
        let store = store.clone();
        let portal = portal.clone();
        button.connect_clicked(move |_| {
            let Some(entry) = catalog.selected_entry() else {
                return;
            };
            let Some(profile) = catalog.profile() else {
                return;
            };
            let catalog = catalog.clone();
            let store = store.clone();
            let portal=portal.clone();
            glib::MainContext::default().spawn_local(async move {
                let raw:Value=serde_json::from_str(&entry.item.raw).unwrap_or_default();
                let flag=&raw["is_series"];
                let is_series=entry.item.kind=="series" || (entry.item.kind=="movie" && (flag==true||flag==1||flag=="1"));
                if !is_favorite && is_series {
                    let id=video_id(&raw).unwrap_or_else(||entry.item.id.clone());
                    let (reply,response)=tokio::sync::oneshot::channel();
                    catalog.activity.set_text("Refreshing known episodes…");
                    if portal.send(Command::SyncSeries(profile,id,reply)).is_ok(){let _=response.await;}
                }
                let result = store
                    .run(move |db| {
                        if is_favorite {
                            db.favorite(profile, &entry.item.kind, &entry.item.id, !entry.favorite)
                        } else if is_series {
                            let raw:Value=serde_json::from_str(&entry.item.raw).unwrap_or_default();
                            let movie=video_id(&raw).unwrap_or(entry.item.id);
                            let status=db.series_status(profile,&movie)?;
                            db.mark_series(profile,&movie,None,None,!(!status.episodes.is_empty()&&status.episodes.iter().all(|e|e.watched))).map(|_|())
                        } else if entry.item.kind=="movie" {
                            db.mark(profile, &entry.item.kind, &entry.item.id, !entry.watched)
                        } else {Ok(())}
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
            if let (Some(entry), Some(profile)) = (catalog.selected_entry(), catalog.profile()) {
                let _ = portal.send(Command::Details(profile, entry));
            }
        });
    }
    {
        catalog.connect_activate({
            let play = play.downgrade();
            move || {
                if let Some(play) = play.upgrade().filter(|p| p.is_sensitive()) {
                    play.emit_clicked();
                }
            }
        });
        let catalog = catalog.clone();
        let player = player.clone();
        let series = series.clone();
        play.connect_clicked(move |_| {
            let (Some(entry), Some(profile)) = (catalog.selected_entry(), catalog.profile()) else {
                return;
            };
            let raw: Value = serde_json::from_str(&entry.item.raw).unwrap_or_default();
            if entry.item.kind == "series" || media_hub_core::transfers::is_series(&entry.item.raw) {
                let movie = video_id(&raw)
                    .unwrap_or(entry.item.id);
                series.open(profile, movie, entry.item.title);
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
    let event_task = {
        let (catalog, player, connect) = (catalog.clone(), player.clone(), connect.clone());
        let transfers = transfers.clone();
        glib::MainContext::default().spawn_local(async move {
            while let Some(event) = events.recv().await {
                match event {
                    Event::Connected { account, profile, endpoint } => {
                        if player.is_some() {
                            info.set_text("");
                        }
                        portal_status.set_text("Connected.");
                        connect.set_sensitive(true);
                        catalog.toolbar.set_sensitive(true);
                        controls.set_sensitive(true);
                        if let Ok(transfers) = &transfers {
                            transfers.connected(account.clone());
                        }
                        let profile = catalog.profile().filter(|_| catalog.account().as_deref() == Some(&account))
                            .unwrap_or(profile);
                        catalog.set_scope(account, profile, endpoint, true);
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

    let event_task = std::rc::Rc::new(event_task);
    window.connect_close_request(move |window| {
        catalog.cancel_loads();
        series.close();
        if let Some(player) = &player {
            player.stop();
        }
        if let Some(app) = window.application() {
            let hold = app.hold();
            let transfers = transfers.clone();
            let portal = portal.clone();
            let event_task = event_task.clone();
            glib::spawn_future_local(async move {
                if let Ok(transfers) = transfers {
                    transfers.shutdown().await;
                }
                let (reply, finished) = tokio::sync::oneshot::channel();
                if portal.send(Command::Shutdown(reply)).is_ok() {
                    tokio::select! {
                        _ = finished => {},
                        _ = glib::timeout_future(std::time::Duration::from_secs(5)) => {},
                    }
                }
                event_task.abort();
                drop(hold);
            });
        }
        glib::Propagation::Proceed
    });
    window.present();
    if auto_connect {
        connect.emit_clicked();
    }
}
