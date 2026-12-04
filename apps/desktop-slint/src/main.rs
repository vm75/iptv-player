use gst::glib::prelude::Cast;
use gst::prelude::*;
use slint::Model;
slint::include_modules!();
mod player;
mod video_surface;

#[derive(Clone)]
struct CatalogRow {
    id: String,
    kind: String,
    title: String,
    favorite: bool,
    watched: bool,
}

fn media_rows(rows: &[CatalogRow]) -> Vec<MediaRow> {
    rows.iter()
        .map(|row| MediaRow {
            id: row.id.clone().into(),
            kind: row.kind.clone().into(),
            title: row.title.clone().into(),
            favorite: row.favorite,
            watched: row.watched,
            artwork: slint::Image::default(),
        })
        .collect()
}

fn group_search_rows(rows: &[CatalogRow]) -> (Vec<MediaRow>, Vec<MediaRow>, Vec<MediaRow>) {
    let live = rows
        .iter()
        .filter(|row| row.kind == "live")
        .cloned()
        .collect::<Vec<_>>();
    let movies = rows
        .iter()
        .filter(|row| row.kind == "movie")
        .cloned()
        .collect::<Vec<_>>();
    let series = rows
        .iter()
        .filter(|row| row.kind == "series")
        .cloned()
        .collect::<Vec<_>>();
    (media_rows(&live), media_rows(&movies), media_rows(&series))
}

fn search_coverage_label(total: u64, complete: u64) -> String {
    if total == 0 {
        "Catalog coverage is unknown; sync categories in Live TV, Movies, and TV Series to expand search.".to_owned()
    } else if total == complete {
        format!(
            "All {total} visible catalog categories are synced. Search uses cached catalog data."
        )
    } else {
        format!("Catalog coverage: {complete}/{total} visible categories synced across Live TV, Movies, and TV Series.")
    }
}

fn set_search_rows(window: &AppWindow, rows: &[CatalogRow]) {
    let (live, movies, series) = group_search_rows(rows);
    window.set_search_results(media_rows(rows).as_slice().into());
    window.set_search_live_results(live.as_slice().into());
    window.set_search_movie_results(movies.as_slice().into());
    window.set_search_series_results(series.as_slice().into());
}

fn media_rows_with_artwork(window: &AppWindow, rows: &[CatalogRow]) -> Vec<MediaRow> {
    let current = window.get_live_items();
    let artwork_by_id = (0..current.row_count())
        .filter_map(|index| current.row_data(index))
        .map(|row| ((row.kind.to_string(), row.id.to_string()), row.artwork))
        .collect::<std::collections::HashMap<_, _>>();
    rows.iter()
        .map(|row| MediaRow {
            id: row.id.clone().into(),
            kind: row.kind.clone().into(),
            title: row.title.clone().into(),
            favorite: row.favorite,
            watched: row.watched,
            artwork: artwork_by_id
                .get(&(row.kind.clone(), row.id.clone()))
                .cloned()
                .unwrap_or_default(),
        })
        .collect()
}

fn catalog_grid_rows(rows: &[MediaRow]) -> Vec<CatalogGridRow> {
    rows.chunks(3)
        .map(|group| CatalogGridRow {
            first: group[0].clone(),
            second: group.get(1).cloned().unwrap_or_default(),
            third: group.get(2).cloned().unwrap_or_default(),
            second_visible: group.len() > 1,
            third_visible: group.len() > 2,
        })
        .collect()
}

fn set_catalog_rows(window: &AppWindow, rows: Vec<MediaRow>) {
    let grid = catalog_grid_rows(&rows);
    window.set_live_items(rows.as_slice().into());
    window.set_catalog_grid(grid.as_slice().into());
}

fn update_catalog_grid_artwork(window: &AppWindow, kind: &str, id: &str, artwork: slint::Image) {
    let model = window.get_catalog_grid();
    for index in 0..model.row_count() {
        let Some(mut group) = model.row_data(index) else {
            continue;
        };
        let row = if group.first.id.as_str() == id && group.first.kind.as_str() == kind {
            Some(&mut group.first)
        } else if group.second_visible
            && group.second.id.as_str() == id
            && group.second.kind.as_str() == kind
        {
            Some(&mut group.second)
        } else if group.third_visible
            && group.third.id.as_str() == id
            && group.third.kind.as_str() == kind
        {
            Some(&mut group.third)
        } else {
            None
        };
        if let Some(row) = row {
            row.artwork = artwork;
            model.set_row_data(index, group);
            break;
        }
    }
}

fn collection_rows(items: Vec<iptv_library::PersonalItem>) -> Vec<CatalogRow> {
    items
        .into_iter()
        .map(|item| CatalogRow {
            id: item.entry.item.id.into(),
            kind: item.entry.item.kind.into(),
            title: item.entry.item.title.into(),
            favorite: item.entry.favorite,
            watched: item.entry.watched,
        })
        .collect()
}

fn transfer_rows(items: Vec<iptv_library::Transfer>) -> Vec<TransferRow> {
    items
        .into_iter()
        .map(|item| TransferRow {
            id: item.id.to_string().into(),
            title: item.title.into(),
            state: format!("{:?}", item.state).into(),
            bytes: format!("{} bytes", item.bytes).into(),
            error: item.error.unwrap_or_default().into(),
        })
        .collect()
}

fn queue_series_download(
    portal: iptv_core::PortalSender,
    account: String,
    movie: String,
    title: String,
    season: Option<(String, String)>,
    window: slint::Weak<AppWindow>,
) {
    std::thread::spawn(move || {
        let result = tokio::runtime::Runtime::new()
            .map_err(|error| error.to_string())
            .and_then(|runtime| {
                runtime.block_on(async move {
                    let (reply, response) = tokio::sync::oneshot::channel();
                    portal
                        .send(iptv_core::Command::SeriesDownload {
                            account,
                            movie,
                            title,
                            season,
                            reply,
                        })
                        .map_err(|_| "Portal worker is unavailable".to_owned())?;
                    response
                        .await
                        .map_err(|_| "Series download request was cancelled".to_owned())?
                })
            });
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = window.upgrade() {
                window.set_status(match result {
                    Ok(count) => {
                        window.invoke_load_transfers();
                        format!("Queued {count} episode downloads.").into()
                    }
                    Err(error) => format!("Could not queue series downloads: {error}").into(),
                });
            }
        });
    });
}

fn filter_media_rows(rows: &[CatalogRow], filter: &str) -> Vec<CatalogRow> {
    let filter = filter.trim().to_lowercase();
    if filter.is_empty() {
        return rows.to_vec();
    }
    rows.iter()
        .filter(|row| row.title.to_lowercase().contains(&filter))
        .cloned()
        .collect()
}

fn catalog_sort_from_index(index: u32) -> iptv_library::Sort {
    match index {
        1 => iptv_library::Sort::NameDescending,
        2 => iptv_library::Sort::Added,
        3 => iptv_library::Sort::Watched,
        4 => iptv_library::Sort::Provider,
        _ => iptv_library::Sort::Name,
    }
}

fn saved_catalog_sort(value: Option<String>) -> u32 {
    value
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|index| *index < 5)
        .unwrap_or(0)
}

fn should_force_software_gl(is_wsl: bool, software_setting_is_set: bool) -> bool {
    is_wsl && !software_setting_is_set
}

fn decode_artwork(
    path: &std::path::Path,
) -> Result<slint::SharedPixelBuffer<slint::Rgba8Pixel>, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let thumbnail = reader
        .decode()
        .map_err(|error| error.to_string())?
        .thumbnail(480, 480)
        .to_rgba8();
    let (width, height) = thumbnail.dimensions();
    let pixels = thumbnail
        .pixels()
        .map(|pixel| slint::Rgba8Pixel {
            r: pixel[0],
            g: pixel[1],
            b: pixel[2],
            a: pixel[3],
        })
        .collect::<Vec<_>>();
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
    buffer.make_mut_slice().copy_from_slice(&pixels);
    Ok(buffer)
}

fn epg_clock(seconds: i64) -> String {
    let seconds = seconds.rem_euclid(86_400);
    format!("{:02}:{:02}", seconds / 3_600, seconds % 3_600 / 60)
}

fn request_epg(
    window: slint::Weak<AppWindow>,
    portal: iptv_core::PortalSender,
    active_account: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    account: String,
    channel: String,
    force: bool,
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
) {
    let request = generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
    if let Some(window) = window.upgrade() {
        window.set_selected_channel_id(channel.clone().into());
        window.set_epg_state("Loading guide…".into());
        window.set_epg_current_title("".into());
        window.set_epg_next_title("".into());
        window.set_epg_progress_label("".into());
        window.set_epg_progress(0.0);
        window.set_epg_progress_step(0.0);
        window.set_epg_programs([].as_slice().into());
    }
    std::thread::spawn(move || {
        let request_account = account.clone();
        let result = tokio::runtime::Runtime::new()
            .map_err(|error| error.to_string())
            .and_then(|runtime| {
                runtime.block_on(async move {
                    let (reply, response) = tokio::sync::oneshot::channel();
                    portal
                        .send(iptv_core::Command::Epg {
                            account: request_account.clone(),
                            channel,
                            force,
                            reply,
                        })
                        .map_err(|_| "Portal worker is unavailable".to_owned())?;
                    let guide = response
                        .await
                        .map_err(|_| "Guide request was cancelled".to_owned())??;
                    let now = iptv_core::epg::unix_now();
                    let (current, next) = guide.now_next(now);
                    let current_title = current
                        .map(|program| program.title.clone())
                        .unwrap_or_default();
                    let next_title = next
                        .map(|program| program.title.clone())
                        .unwrap_or_default();
                    let progress = current.map_or(0.0, |program| {
                        ((now - program.start) as f64 / (program.end - program.start) as f64)
                            .clamp(0.0, 1.0) as f32
                    });
                    let progress_step = current.map_or(0.0, |program| {
                        1.0 / (program.end - program.start).max(1) as f32
                    });
                    let rows = guide
                        .programs
                        .iter()
                        .filter(|program| program.end > now)
                        .take(12)
                        .map(|program| {
                            (
                                format!("{}–{}", epg_clock(program.start), epg_clock(program.end)),
                                program.title.clone(),
                                program.description.clone(),
                            )
                        })
                        .collect::<Vec<_>>();
                    let state = if guide.refresh_failed {
                        "Stale guide · refresh failed".to_owned()
                    } else if guide.is_fresh(now) {
                        "Guide current".to_owned()
                    } else {
                        "Cached guide · stale".to_owned()
                    };
                    Ok::<_, String>((
                        rows,
                        current_title,
                        next_title,
                        progress,
                        progress_step,
                        state,
                    ))
                })
            });
        let _ = slint::invoke_from_event_loop(move || {
            if generation.load(std::sync::atomic::Ordering::Acquire) != request
                || active_account.lock().ok().and_then(|value| value.clone()) != Some(account)
            {
                return;
            }
            if let Some(window) = window.upgrade() {
                match result {
                    Ok((rows, current, next, progress, progress_step, state)) => {
                        let rows = rows
                            .into_iter()
                            .map(|(time, title, description)| EpgRow {
                                time: time.into(),
                                title: title.into(),
                                description: description.into(),
                            })
                            .collect::<Vec<_>>();
                        window.set_epg_programs(rows.as_slice().into());
                        window.set_epg_current_title(current.into());
                        window.set_epg_next_title(next.into());
                        window.set_epg_progress(progress);
                        window.set_epg_progress_step(progress_step);
                        window.set_epg_progress_label(if progress > 0.0 {
                            format!("Current program · {:.0}%", progress * 100.0).into()
                        } else {
                            "Current program progress unavailable".into()
                        });
                        window.set_epg_state(state.into());
                    }
                    Err(error) => {
                        window.set_epg_state("Guide unavailable".into());
                        window.set_status(format!("Could not load guide: {error}").into());
                    }
                }
            }
        });
    });
}

fn configure_wsl_renderer() {
    let is_wsl = std::env::var_os("WSL_INTEROP").is_some()
        || std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .is_ok_and(|release| release.to_ascii_lowercase().contains("microsoft"));
    if should_force_software_gl(is_wsl, std::env::var_os("LIBGL_ALWAYS_SOFTWARE").is_some()) {
        std::env::set_var("LIBGL_ALWAYS_SOFTWARE", "1");
        eprintln!("WSL detected; using Mesa software GL by default. Set LIBGL_ALWAYS_SOFTWARE=0 to override.");
    }
}

fn main() -> Result<(), slint::PlatformError> {
    configure_wsl_renderer();
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .require_opengl_es()
        .select()?;
    gst::init().expect("initialize GStreamer");
    let Some(data_root) = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/share"))
        })
    else {
        eprintln!("Cannot determine the application data directory (set XDG_DATA_HOME or HOME).");
        return Ok(());
    };
    let data_dir = data_root.join("iptv-player");
    let directory_result = std::fs::create_dir_all(&data_dir).and_then(|()| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&data_dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    });
    if let Err(error) = directory_result {
        eprintln!("Cannot create application data directory: {error}");
        return Ok(());
    }
    let portal_path = data_dir.join("portal.json");
    let artwork_cache =
        iptv_core::artwork::ArtworkCache::new(data_dir.join("artwork"), 256 * 1024 * 1024).ok();
    let mut startup_error = String::new();
    let library = match iptv_library::Library::open(data_dir.join("library.sqlite")) {
        Ok(library) => Some(library),
        Err(error) => {
            startup_error = format!("Library unavailable: {error}");
            None
        }
    };
    let store = library.map(iptv_core::Store::new);
    let (portal, commands) = tokio::sync::mpsc::unbounded_channel();
    let transfers = store.as_ref().and_then(|store| {
        match iptv_core::transfers::Transfers::open(
            data_dir.join("downloads"),
            store.clone(),
            portal.clone(),
        ) {
            Ok(transfers) => Some(transfers),
            Err(error) => {
                eprintln!("Transfer manager unavailable: {error}");
                None
            }
        }
    });
    let (events_tx, mut events_rx) = tokio::sync::mpsc::unbounded_channel();
    let worker_store = store.clone();
    std::thread::spawn(move || iptv_core::worker_with_store(worker_store, commands, events_tx));
    let window = AppWindow::new()?;
    let playbin = gst::ElementFactory::make("playbin")
        .build()
        .expect("GStreamer playbin is unavailable")
        .downcast::<gst::Pipeline>()
        .expect("playbin is not a GStreamer pipeline");
    let (bus_sender, bus_receiver) = futures::channel::mpsc::unbounded::<gst::Message>();
    let _video_sink = video_surface::install(&window, &playbin, bus_sender)
        .map_err(slint::PlatformError::Other)?;
    let auto_connect = portal_path.is_file();
    if let Ok(Some(settings)) = iptv_core::portal_settings::PortalSettings::load(&portal_path) {
        if !settings.profile.is_empty() {
            window.set_active_profile_name(settings.profile.into());
        }
    }
    window.set_status(
        if auto_connect && startup_error.is_empty() {
            "Connecting to saved portal…".to_owned()
        } else if startup_error.is_empty() {
            "Library ready. Configure a portal, then connect.".to_owned()
        } else {
            startup_error
        }
        .into(),
    );
    let weak = window.as_weak();
    let active_account = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let active_profile = std::sync::Arc::new(std::sync::Mutex::new(None::<i64>));
    let connection_ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let player = if let Some(store) = store.clone() {
        Some(std::rc::Rc::new(
            player::PlayerHandle::install(
                &window,
                playbin.clone(),
                portal.clone(),
                store,
                active_profile.clone(),
                bus_receiver,
            )
            .map_err(slint::PlatformError::Other)?,
        ))
    } else {
        None
    };
    let restart_store = store.clone();
    let restart_profile = active_profile.clone();
    let restart_window = window.as_weak();
    window.on_restart_media(move |kind, id| {
        let Some(profile) = restart_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(store) = restart_store.clone() else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        let mark_kind = kind.clone();
        let mark_id = id.clone();
        let current_profile = restart_profile.clone();
        let weak = restart_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.mark(profile, &mark_kind, &mark_id, false)
                            .map_err(|error| error.to_string())
                    }))
                });
            let _ = slint::invoke_from_event_loop(move || {
                if current_profile.lock().ok().and_then(|value| *value) != Some(profile) {
                    return;
                }
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok(()) => window.invoke_play_media(kind.into(), id.into()),
                        Err(error) => window.set_status(
                            format!("Could not restart from the beginning: {error}").into(),
                        ),
                    }
                }
            });
        });
    });
    let account_for_events = active_account.clone();
    let profile_for_events = active_profile.clone();
    let connection_for_events = connection_ready.clone();
    let portal_for_categories = portal.clone();
    let store_for_home = store.clone();
    let artwork_cache_for_home = artwork_cache.clone();
    let artwork_settings_for_home = portal_path.clone();
    let home_artwork_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let home_artwork_generation_events = home_artwork_generation.clone();
    let epg_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let epg_generation_events = epg_generation.clone();
    let transfers_for_events = transfers.clone();
    std::thread::spawn(move || {
        while let Some(event) = events_rx.blocking_recv() {
            let connected = match &event {
                iptv_core::Event::Connected {
                    account,
                    endpoint,
                    profile,
                } => Some((
                    account.clone(),
                    *profile,
                    format!("Connected to {endpoint}"),
                )),
                _ => None,
            };
            if matches!(&event, iptv_core::Event::ConnectFailed(_)) {
                connection_for_events.store(false, std::sync::atomic::Ordering::Release);
                if let Some(transfers) = &transfers_for_events {
                    transfers.disconnected();
                }
            }
            let text = match event {
                iptv_core::Event::Connected { endpoint, .. } => format!("Connected to {endpoint}"),
                iptv_core::Event::ConnectFailed(error) | iptv_core::Event::Error(error) => {
                    format!("Connection failed: {error}")
                }
                iptv_core::Event::Details(details) => details,
            };
            let _ = slint::invoke_from_event_loop({
                let weak = weak.clone();
                move || {
                    if let Some(window) = weak.upgrade() {
                        window.set_status(text.into());
                    }
                }
            });
            if let Some((account, profile, _)) = connected {
                let artwork_generation = home_artwork_generation_events
                    .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
                    .wrapping_add(1);
                epg_generation_events.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                connection_for_events.store(true, std::sync::atomic::Ordering::Release);
                let active_profile_id = profile.to_string();
                let weak_profile = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(window) = weak_profile.upgrade() {
                        window.set_active_profile_id(active_profile_id.into());
                        window.set_selected_channel_id("".into());
                        window.set_epg_state("Select a channel to load its guide.".into());
                        window.set_epg_current_title("".into());
                        window.set_epg_next_title("".into());
                        window.set_epg_progress(0.0);
                        window.set_epg_progress_step(0.0);
                        window.set_epg_programs([].as_slice().into());
                    }
                });
                if let Some(transfers) = &transfers_for_events {
                    transfers.connected(account.clone());
                }
                if let Ok(mut current) = account_for_events.lock() {
                    *current = Some(account.clone());
                }
                if let Ok(mut current) = profile_for_events.lock() {
                    *current = Some(profile);
                }
                if let Some(store) = store_for_home.clone() {
                    let artwork_cache = artwork_cache_for_home.clone();
                    let settings_path = artwork_settings_for_home.clone();
                    let artwork_generation_state = home_artwork_generation_events.clone();
                    let active_profile_state = profile_for_events.clone();
                    let weak = weak.clone();
                    std::thread::spawn(move || {
                        let items = tokio::runtime::Runtime::new()
                            .map_err(|error| error.to_string())
                            .and_then(|runtime| {
                                runtime.block_on(store.run(move |db| {
                                    let mut entries = db
                                        .personal_items(
                                            profile,
                                            iptv_library::PersonalView::Resume,
                                            20,
                                        )
                                        .map_err(|error| error.to_string())?;
                                    entries.extend(
                                        db.personal_items(
                                            profile,
                                            iptv_library::PersonalView::ContinueSeries,
                                            20,
                                        )
                                        .map_err(|error| error.to_string())?,
                                    );
                                    entries.sort_by_key(|item| std::cmp::Reverse(item.last_played));
                                    entries.truncate(20);
                                    Ok::<_, String>(
                                        entries
                                            .into_iter()
                                            .map(|item| {
                                                let (artwork_kind, artwork_id, raw) =
                                                    if let Some((series, _, _, _)) =
                                                        item.episode.as_ref()
                                                    {
                                                        let raw = db
                                                            .entry(profile, "series", series)
                                                            .ok()
                                                            .flatten()
                                                            .map(|entry| entry.item.raw);
                                                        ("series".to_owned(), series.clone(), raw)
                                                    } else {
                                                        (
                                                            item.entry.item.kind.clone(),
                                                            item.entry.item.id.clone(),
                                                            Some(item.entry.item.raw.clone()),
                                                        )
                                                    };
                                                (item, artwork_kind, artwork_id, raw)
                                            })
                                            .collect::<Vec<_>>(),
                                    )
                                }))
                            });
                        match items {
                            Ok(entries) => {
                                let mut artwork_jobs = Vec::new();
                                let rows = entries
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (item, artwork_kind, artwork_id, raw))| {
                                        let episode_label =
                                            item.episode.as_ref().map(|(_, _, _, number)| {
                                                number
                                                    .as_deref()
                                                    .map(|n| format!("Episode {n}"))
                                                    .unwrap_or_else(|| "Next episode".into())
                                            });
                                        let progress = if item.entry.position > 0 {
                                            format!("Resume at {} min", item.entry.position / 60)
                                        } else {
                                            "Start watching".into()
                                        };
                                        let subtitle = episode_label
                                            .map_or(progress.clone(), |label| {
                                                format!("{label} · {progress}")
                                            });
                                        if let Some(raw) = raw {
                                            artwork_jobs.push((index, raw));
                                        }
                                        (
                                            item.entry.item.id,
                                            item.entry.item.kind,
                                            item.entry.item.title,
                                            subtitle,
                                            artwork_kind,
                                            artwork_id,
                                        )
                                    })
                                    .collect::<Vec<_>>();
                                let initial_rows = rows.clone();
                                let weak_for_rows = weak.clone();
                                let profile_for_rows = active_profile_state.clone();
                                let generation_for_rows = artwork_generation_state.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if generation_for_rows
                                        .load(std::sync::atomic::Ordering::Acquire)
                                        != artwork_generation
                                        || profile_for_rows.lock().ok().and_then(|profile| *profile)
                                            != Some(profile)
                                    {
                                        return;
                                    }
                                    if let Some(window) = weak_for_rows.upgrade() {
                                        let rows = initial_rows
                                            .into_iter()
                                            .map(
                                                |(
                                                    id,
                                                    kind,
                                                    title,
                                                    subtitle,
                                                    artwork_kind,
                                                    artwork_id,
                                                )| {
                                                    HomeRow {
                                                        id: id.into(),
                                                        kind: kind.into(),
                                                        title: title.into(),
                                                        subtitle: subtitle.into(),
                                                        artwork_kind: artwork_kind.into(),
                                                        artwork_id: artwork_id.into(),
                                                        artwork: slint::Image::default(),
                                                    }
                                                },
                                            )
                                            .collect::<Vec<_>>();
                                        window.set_home_items(rows.as_slice().into());
                                        window.set_active_screen("Home".into());
                                    }
                                });
                                let (Some(cache), Some(runtime)) =
                                    (artwork_cache, tokio::runtime::Runtime::new().ok())
                                else {
                                    return;
                                };
                                let base = iptv_core::portal_settings::PortalSettings::load(
                                    &settings_path,
                                )
                                .ok()
                                .flatten()
                                .and_then(|settings| settings.config().ok())
                                .and_then(|config| {
                                    config.portal_endpoint().ok().map(|url| url.to_string())
                                });
                                let Some(base) = base else {
                                    return;
                                };
                                for (index, raw) in artwork_jobs {
                                    if artwork_generation_state
                                        .load(std::sync::atomic::Ordering::Acquire)
                                        != artwork_generation
                                    {
                                        return;
                                    }
                                    let relative = serde_json::from_str::<serde_json::Value>(&raw)
                                        .ok()
                                        .and_then(|raw| iptv_core::artwork::artwork_url(&raw));
                                    let Some(url) = relative.and_then(|relative| {
                                        iptv_core::artwork::resolve_artwork_url(&base, &relative)
                                    }) else {
                                        continue;
                                    };
                                    let Ok(path) = runtime.block_on(cache.get(&url)) else {
                                        continue;
                                    };
                                    let Ok(pixels) = decode_artwork(&path) else {
                                        continue;
                                    };
                                    let weak = weak.clone();
                                    let profile_state = active_profile_state.clone();
                                    let generation_state = artwork_generation_state.clone();
                                    let _ = slint::invoke_from_event_loop(move || {
                                        if generation_state
                                            .load(std::sync::atomic::Ordering::Acquire)
                                            != artwork_generation
                                            || profile_state.lock().ok().and_then(|p| *p)
                                                != Some(profile)
                                        {
                                            return;
                                        }
                                        if let Some(window) = weak.upgrade() {
                                            let model = window.get_home_items();
                                            if let Some(mut row) = model.row_data(index) {
                                                row.artwork = slint::Image::from_rgba8(pixels);
                                                model.set_row_data(index, row);
                                            }
                                        }
                                    });
                                }
                            }
                            Err(error) => {
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(window) = weak.upgrade() {
                                        window.set_status(
                                            format!("Could not load Continue Watching: {error}")
                                                .into(),
                                        );
                                    }
                                });
                            }
                        }
                    });
                }
                let (reply, result) = tokio::sync::oneshot::channel();
                if portal_for_categories
                    .send(iptv_core::Command::Categories(
                        account,
                        iptv_providers::stalker::Kind::Live,
                        reply,
                    ))
                    .is_ok()
                {
                    let weak = weak.clone();
                    std::thread::spawn(move || {
                        let response = tokio::runtime::Runtime::new()
                            .map_err(|error| error.to_string())
                            .and_then(|runtime| {
                                runtime
                                    .block_on(result)
                                    .map_err(|_| "Category request was cancelled".to_owned())
                            })
                            .and_then(|response| response);
                        match response {
                            Ok(categories) => {
                                let rows = categories
                                    .into_iter()
                                    .map(|(id, title)| CategoryItem {
                                        id: id.into(),
                                        title: title.into(),
                                        hidden: false,
                                    })
                                    .collect::<Vec<_>>();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(window) = weak.upgrade() {
                                        window.set_live_categories(rows.as_slice().into());
                                        window.set_status("Live TV categories loaded.".into());
                                    }
                                });
                            }
                            Err(error) => {
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(window) = weak.upgrade() {
                                        window.set_status(
                                            format!("Could not load Live TV categories: {error}")
                                                .into(),
                                        );
                                    }
                                });
                            }
                        }
                    });
                }
            }
        }
    });
    let weak = window.as_weak();
    let nav_portal = portal.clone();
    let nav_account = active_account.clone();
    let nav_profile = active_profile.clone();
    let nav_store = store.clone();
    let nav_connected = connection_ready.clone();
    let selected_kind =
        std::sync::Arc::new(std::sync::Mutex::new(iptv_providers::stalker::Kind::Live));
    let selected_catalog_category = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let nav_kind = selected_kind.clone();
    window.on_navigate(move |page| {
        if page == "Settings" {
            if let (Some(profile), Some(store)) = (
                nav_profile.lock().ok().and_then(|value| *value),
                nav_store.clone(),
            ) {
                let profile_state = nav_profile.clone();
                let weak = weak.clone();
                std::thread::spawn(move || {
                    let result = tokio::runtime::Runtime::new().map_err(|error| error.to_string()).and_then(|runtime| {
                        runtime.block_on(store.run(move |db| db.preference(profile, "autoplay").map(|value| value.as_deref() == Some("true")).map_err(|error| error.to_string())))
                    });
                    let _ = slint::invoke_from_event_loop(move || {
                        if profile_state.lock().ok().and_then(|value| *value) != Some(profile) { return; }
                        if let Some(window) = weak.upgrade() {
                            match result {
                                Ok(enabled) => window.set_autoplay_next(enabled),
                                Err(error) => window.set_status(format!("Could not load playback settings: {error}").into()),
                            }
                        }
                    });
                });
            }
        }
        if page == "Home" {
            let Some(profile) = nav_profile.lock().ok().and_then(|value| *value) else {
                if let Some(window) = weak.upgrade() {
                    window.set_status("Configure or connect to a portal to load Continue Watching.".into());
                }
                return;
            };
            let Some(store) = nav_store.clone() else { return; };
            let profile_state = nav_profile.clone();
            let weak = weak.clone();
            std::thread::spawn(move || {
                let result = tokio::runtime::Runtime::new().map_err(|error| error.to_string()).and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        let mut entries = db.personal_items(profile, iptv_library::PersonalView::Resume, 20).map_err(|error| error.to_string())?;
                        entries.extend(db.personal_items(profile, iptv_library::PersonalView::ContinueSeries, 20).map_err(|error| error.to_string())?);
                        entries.sort_by_key(|item| std::cmp::Reverse(item.last_played));
                        entries.truncate(20);
                        Ok::<_, String>(entries.into_iter().map(|item| {
                            let episode = item.episode.as_ref();
                            let episode_label = episode.map(|(_, _, _, number)| number.as_deref().map(|n| format!("Episode {n}")).unwrap_or_else(|| "Next episode".into()));
                            let progress = if item.entry.position > 0 { format!("Resume at {} min", item.entry.position / 60) } else { "Start watching".into() };
                            let subtitle = episode_label.map_or(progress.clone(), |label| format!("{label} · {progress}"));
                            let (artwork_kind, artwork_id) = episode.map(|(series, _, _, _)| ("series".to_owned(), series.clone())).unwrap_or((item.entry.item.kind.clone(), item.entry.item.id.clone()));
                            (item.entry.item.id, item.entry.item.kind, item.entry.item.title, subtitle, artwork_kind, artwork_id)
                        }).collect::<Vec<_>>())
                    }))
                });
                let _ = slint::invoke_from_event_loop(move || {
                    if profile_state.lock().ok().and_then(|value| *value) != Some(profile) { return; }
                    if let Some(window) = weak.upgrade() {
                        match result {
                            Ok(rows) => {
                                let rows = rows.into_iter().map(|(id, kind, title, subtitle, artwork_kind, artwork_id)| HomeRow {
                                    id: id.into(), kind: kind.into(), title: title.into(), subtitle: subtitle.into(),
                                    artwork_kind: artwork_kind.into(), artwork_id: artwork_id.into(), artwork: slint::Image::default(),
                                }).collect::<Vec<_>>();
                                window.set_home_items(rows.as_slice().into());
                                window.set_active_screen("Home".into());
                                window.set_status("Showing cached Continue Watching.".into());
                            }
                            Err(error) => window.set_status(format!("Could not load Continue Watching: {error}").into()),
                        }
                    }
                });
            });
            return;
        }
        if page == "Profiles" {
            let Some(account) = nav_account.lock().ok().and_then(|value| value.clone()) else {
                if let Some(window) = weak.upgrade() {
                    window.set_status("Connect to a portal to manage its profiles.".into());
                }
                return;
            };
            let Some(store) = nav_store.clone() else {
                return;
            };
            let weak = weak.clone();
            std::thread::spawn(move || {
                let result = tokio::runtime::Runtime::new()
                    .map_err(|e| e.to_string())
                    .and_then(|runtime| {
                        runtime.block_on(
                            store.run(move |db| db.profiles(&account).map_err(|e| e.to_string())),
                        )
                    });
                match result {
                    Ok(profiles) => {
                        let rows = profiles
                            .into_iter()
                            .map(|profile| ProfileRow {
                                id: profile.id.to_string().into(),
                                title: profile.name.into(),
                            })
                            .collect::<Vec<_>>();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = weak.upgrade() {
                                window.set_profiles(rows.as_slice().into());
                                window.set_active_screen("Profiles".into());
                                window.set_status("Profiles loaded.".into());
                            }
                        });
                    }
                    Err(error) => {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = weak.upgrade() {
                                window
                                    .set_status(format!("Could not load profiles: {error}").into());
                            }
                        });
                    }
                }
            });
            return;
        }
        if page == "Collections" {
            let profile = nav_profile.lock().ok().and_then(|value| *value);
            let Some(profile) = profile else {
                if let Some(window) = weak.upgrade() {
                    window.set_status("Connect to a portal to load collections.".into());
                }
                return;
            };
            let Some(store) = nav_store.clone() else {
                return;
            };
            let weak = weak.clone();
            std::thread::spawn(move || {
                let result = tokio::runtime::Runtime::new()
                    .map_err(|error| error.to_string())
                    .and_then(|runtime| {
                        runtime.block_on(store.run(move |db| {
                            db.collections(profile).map_err(|error| error.to_string())
                        }))
                    });
                match result {
                    Ok(collections) => {
                        let rows = collections
                            .into_iter()
                            .map(|collection| CollectionItem {
                                id: collection.id.to_string().into(),
                                title: collection.name.into(),
                            })
                            .collect::<Vec<_>>();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = weak.upgrade() {
                                window.set_collections(rows.as_slice().into());
                                window.set_active_screen("Collections".into());
                                window.set_status("Collections loaded.".into());
                            }
                        });
                    }
                    Err(error) => {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = weak.upgrade() {
                                window.set_status(
                                    format!("Could not load collections: {error}").into(),
                                );
                            }
                        });
                    }
                }
            });
            return;
        }
        if page == "Favorites" || page == "Watch History" {
            let profile = nav_profile.lock().ok().and_then(|value| *value);
            let Some(profile) = profile else {
                if let Some(window) = weak.upgrade() {
                    window.set_status("Connect to a portal to load this profile's library.".into());
                }
                return;
            };
            let Some(store) = nav_store.clone() else {
                return;
            };
            let history = page == "Watch History";
            let weak = weak.clone();
            std::thread::spawn(move || {
                let result = tokio::runtime::Runtime::new()
                    .map_err(|error| error.to_string())
                    .and_then(|runtime| {
                        runtime.block_on(store.run(move |db| {
                            let mut entries = db
                                .personal_items(
                                    profile,
                                    if history {
                                        iptv_library::PersonalView::Recent
                                    } else {
                                        iptv_library::PersonalView::Favorites
                                    },
                                    100,
                                )
                                .map_err(|error| error.to_string())?;
                            if history {
                                entries.extend(
                                    db.personal_items(
                                        profile,
                                        iptv_library::PersonalView::LiveHistory,
                                        100,
                                    )
                                    .map_err(|error| error.to_string())?,
                                );
                            }
                            entries.sort_by_key(|item| std::cmp::Reverse(item.last_played));
                            Ok::<_, String>(entries)
                        }))
                    });
                match result {
                    Ok(entries) => {
                        let rows = entries
                            .into_iter()
                            .map(|item| CatalogRow {
                                id: item.entry.item.id.into(),
                                kind: item.entry.item.kind.into(),
                                title: item.entry.item.title.into(),
                                favorite: item.entry.favorite,
                                watched: item.entry.watched,
                            })
                            .collect::<Vec<_>>();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = weak.upgrade() {
                                window.set_personal_items(media_rows(&rows).as_slice().into());
                                window.set_active_screen(if history {
                                    "Watch History".into()
                                } else {
                                    "Favorites".into()
                                });
                                window.set_status("Profile library loaded.".into());
                            }
                        });
                    }
                    Err(error) => {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = weak.upgrade() {
                                window.set_status(
                                    format!("Could not load profile library: {error}").into(),
                                );
                            }
                        });
                    }
                }
            });
        }
        let kind = match page.as_str() {
            "Live TV" => Some(iptv_providers::stalker::Kind::Live),
            "Movies" => Some(iptv_providers::stalker::Kind::Movie),
            "TV Series" => Some(iptv_providers::stalker::Kind::Series),
            "Categories" => nav_kind.lock().ok().map(|kind| *kind),
            _ => None,
        };
        if let Some(kind) = kind {
            if let Ok(mut selected) = nav_kind.lock() {
                *selected = kind;
            }
            let account = nav_account.lock().ok().and_then(|value| value.clone());
            if let Some(account) = account {
                if !nav_connected.load(std::sync::atomic::Ordering::Acquire) {
                    let profile = nav_profile.lock().ok().and_then(|value| *value);
                    if let (Some(store), Some(profile)) = (nav_store.clone(), profile) {
                        let cached_kind = iptv_core::kind_name(kind).to_owned();
                        let weak = weak.clone();
                        let target_page = page.clone();
                        std::thread::spawn(move || {
                            let result = tokio::runtime::Runtime::new()
                                .map_err(|error| error.to_string())
                                .and_then(|runtime| {
                                    runtime.block_on(store.run(move |db| {
                                        db.cached_categories(profile, &cached_kind)
                                            .map_err(|error| error.to_string())
                                    }))
                                });
                            if let Ok(categories) = result {
                                let rows = categories
                                    .into_iter()
                                    .map(|category| CategoryItem {
                                        id: category.id.into(),
                                        title: category.name.into(),
                                        hidden: category.hidden,
                                    })
                                    .collect::<Vec<_>>();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(window) = weak.upgrade() {
                                        window.set_live_categories(rows.as_slice().into());
                                        window.set_active_screen(target_page);
                                        window.set_status(if rows.is_empty() {
                                            "No cached categories. Connect to refresh the catalog."
                                                .into()
                                        } else {
                                            "Showing cached categories while offline.".into()
                                        });
                                    }
                                });
                            }
                        });
                    }
                    return;
                }
                let account_for_cache = account.clone();
                let profile_for_cache = nav_profile.lock().ok().and_then(|value| *value);
                let store_for_cache = nav_store.clone();
                let (reply, response) = tokio::sync::oneshot::channel();
                if nav_portal
                    .send(iptv_core::Command::Categories(account, kind, reply))
                    .is_ok()
                {
                    let weak = weak.clone();
                    let is_category_management = page == "Categories";
                    let page_for_cache = page.clone();
                    let page_for_result = page.clone();
                    std::thread::spawn(move || {
                        let result = tokio::runtime::Runtime::new()
                            .map_err(|error| error.to_string())
                            .and_then(|runtime| {
                                let kind_name = iptv_core::kind_name(kind).to_owned();
                                if let (Some(store), Some(profile)) =
                                    (store_for_cache.clone(), profile_for_cache)
                                {
                                    let cached = runtime
                                        .block_on(store.run(move |db| {
                                            db.cached_categories(profile, &kind_name)
                                                .map_err(|error| error.to_string())
                                        }))
                                        .unwrap_or_default()
                                        .into_iter()
                                        .map(|category| CategoryItem {
                                            id: category.id.into(),
                                            title: category.name.into(),
                                            hidden: category.hidden,
                                        })
                                        .collect::<Vec<_>>();
                                    let weak = weak.clone();
                                    let page = page_for_cache.clone();
                                    let _ = slint::invoke_from_event_loop(move || {
                                        if let Some(window) = weak.upgrade() {
                                            if window.get_active_screen() == page {
                                                window.set_live_categories(cached.as_slice().into());
                                                window.set_status(if cached.is_empty() {
                                                    "Loading categories…".into()
                                                } else {
                                                    "Showing cached categories; checking for updates…".into()
                                                });
                                            }
                                        }
                                    });
                                }
                                runtime
                                    .block_on(response)
                                    .map_err(|_| "Category request was cancelled".to_owned())?
                            });
                        match result {
                            Ok(categories) => {
                                let rows = if let (Some(store), Some(profile)) =
                                    (store_for_cache, profile_for_cache)
                                {
                                    let cached_categories = categories.clone();
                                    let result = tokio::runtime::Runtime::new()
                                        .map_err(|error| error.to_string())
                                        .and_then(|runtime| {
                                            runtime.block_on(store.run(move |db| {
                                                db.register_categories(
                                                    &account_for_cache,
                                                    profile,
                                                    iptv_core::kind_name(kind),
                                                    categories,
                                                )
                                                .map_err(|error| error.to_string())
                                            }))
                                        });
                                    match result {
                                        Ok(categories) => categories
                                            .into_iter()
                                            .map(|category| CategoryItem {
                                                id: category.id.into(),
                                                title: category.name.into(),
                                                hidden: category.hidden,
                                            })
                                            .collect::<Vec<_>>(),
                                        Err(_) => cached_categories
                                            .into_iter()
                                            .map(|(id, title)| CategoryItem {
                                                id: id.into(),
                                                title: title.into(),
                                                hidden: false,
                                            })
                                            .collect(),
                                    }
                                } else {
                                    categories
                                        .into_iter()
                                        .map(|(id, title)| CategoryItem {
                                            id: id.into(),
                                            title: title.into(),
                                            hidden: false,
                                        })
                                        .collect::<Vec<_>>()
                                };
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(window) = weak.upgrade() {
                                        if window.get_active_screen() == page_for_result {
                                            window.set_live_categories(rows.as_slice().into());
                                            if !is_category_management {
                                                set_catalog_rows(&window, Vec::new());
                                            }
                                            window.set_status("Categories loaded.".into());
                                        }
                                    }
                                });
                            }
                            Err(error) => {
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(window) = weak.upgrade() {
                                        if window.get_active_screen() == page_for_result {
                                            window.set_status(
                                                format!("Could not load categories: {error}").into(),
                                            );
                                        }
                                    }
                                });
                            }
                        }
                    });
                }
            }
        }
        if let Some(window) = weak.upgrade() {
            window.set_active_screen(page.clone());
            if page == "Downloads/Recordings" {
                window.invoke_load_transfers();
            }
            if matches!(page.as_str(), "Live TV" | "Movies" | "TV Series") {
                let selected_profile = nav_profile.lock().ok().and_then(|value| *value);
                if let (Some(profile), Some(store)) = (selected_profile, nav_store.clone()) {
                    let profile_state = nav_profile.clone();
                    let page_state = page.clone();
                    let weak = weak.clone();
                    std::thread::spawn(move || {
                        let result = tokio::runtime::Runtime::new()
                            .map_err(|error| error.to_string())
                            .and_then(|runtime| runtime.block_on(store.run(move |db| {
                                db.preference(profile, "catalog_sort")
                                    .map(saved_catalog_sort)
                                    .map_err(|error| error.to_string())
                            })));
                        let _ = slint::invoke_from_event_loop(move || {
                            if profile_state.lock().ok().and_then(|value| *value) != Some(profile) { return; }
                            if let Some(window) = weak.upgrade() {
                                if window.get_active_screen() == page_state {
                                    if let Ok(index) = result { window.set_catalog_sort_index(index as i32); }
                                }
                            }
                        });
                    });
                }
            }
        }
    });
    let autoplay_store = store.clone();
    let autoplay_profile = active_profile.clone();
    let autoplay_window = window.as_weak();
    window.on_save_autoplay_next(move |enabled| {
        let Some(profile) = autoplay_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(store) = autoplay_store.clone() else {
            return;
        };
        let profile_state = autoplay_profile.clone();
        let weak = autoplay_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.set_preference(
                            profile,
                            "autoplay",
                            if enabled { "true" } else { "false" },
                        )
                        .map_err(|error| error.to_string())
                    }))
                });
            let _ = slint::invoke_from_event_loop(move || {
                if profile_state.lock().ok().and_then(|value| *value) != Some(profile) {
                    return;
                }
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok(()) => {
                            window.set_autoplay_next(enabled);
                            window.set_status("Playback preference saved.".into());
                        }
                        Err(error) => window.set_status(
                            format!("Could not save playback preference: {error}").into(),
                        ),
                    }
                }
            });
        });
    });
    let sort_store = store.clone();
    let sort_profile = active_profile.clone();
    let sort_window = window.as_weak();
    let sort_category = selected_catalog_category.clone();
    window.on_save_catalog_sort(move |index| {
        if !(0..5).contains(&index) {
            return;
        }
        let Some(profile) = sort_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(store) = sort_store.clone() else {
            return;
        };
        let profile_state = sort_profile.clone();
        let weak = sort_window.clone();
        let category = sort_category
            .lock()
            .map(|value| value.clone())
            .unwrap_or_default();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.set_preference(profile, "catalog_sort", &index.to_string())
                            .map_err(|error| error.to_string())
                    }))
                });
            let _ = slint::invoke_from_event_loop(move || {
                if profile_state.lock().ok().and_then(|value| *value) != Some(profile) {
                    return;
                }
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok(()) => {
                            window.set_catalog_sort_index(index);
                            if matches!(
                                window.get_active_screen().as_str(),
                                "Live TV" | "Movies" | "TV Series"
                            ) {
                                window.invoke_select_live_category(category.into());
                            }
                            window.set_status("Catalog sort preference saved.".into());
                        }
                        Err(error) => window.set_status(
                            format!("Could not save catalog sort preference: {error}").into(),
                        ),
                    }
                }
            });
        });
    });
    let collection_profile = active_profile.clone();
    let collection_store = store.clone();
    let collection_window = window.as_weak();
    window.on_create_collection(move |name| {
        let profile = collection_profile.lock().ok().and_then(|value| *value);
        let Some(profile) = profile else { return };
        let Some(store) = collection_store.clone() else {
            return;
        };
        let name = name.to_string();
        let weak = collection_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.create_collection(profile, &name)
                            .map_err(|error| error.to_string())
                    }))
                });
            match result {
                Ok(_) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_collection_name("".into());
                            window.invoke_navigate("Collections".into());
                            window.set_status("Collection created.".into());
                        }
                    });
                }
                Err(error) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window
                                .set_status(format!("Could not create collection: {error}").into());
                        }
                    });
                }
            }
        });
    });
    let open_store = store.clone();
    let open_profile = active_profile.clone();
    let open_window = window.as_weak();
    let active_collection = std::sync::Arc::new(std::sync::Mutex::new(None::<i64>));
    let active_collection_for_open = active_collection.clone();
    window.on_open_collection(move |id| {
        let profile = open_profile.lock().ok().and_then(|value| *value);
        let Some(profile) = profile else { return };
        let Ok(id) = id.parse::<i64>() else { return };
        if let Ok(mut current) = active_collection_for_open.lock() {
            *current = Some(id);
        }
        let Some(store) = open_store.clone() else {
            return;
        };
        let weak = open_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.personal_items(profile, iptv_library::PersonalView::Collection(id), 200)
                            .map_err(|error| error.to_string())
                    }))
                });
            match result {
                Ok(items) => {
                    let rows = items
                        .into_iter()
                        .map(|item| CatalogRow {
                            id: item.entry.item.id.into(),
                            kind: item.entry.item.kind.into(),
                            title: item.entry.item.title.into(),
                            favorite: item.entry.favorite,
                            watched: item.entry.watched,
                        })
                        .collect::<Vec<_>>();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_personal_items(media_rows(&rows).as_slice().into());
                            window.set_collection_title(id.to_string().into());
                            window.set_active_screen("Collection".into());
                            window.set_status("Collection loaded.".into());
                        }
                    });
                }
                Err(error) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_status(format!("Could not open collection: {error}").into());
                        }
                    });
                }
            }
        });
    });
    let remove_store = store.clone();
    let remove_profile = active_profile.clone();
    let remove_collection_id = active_collection.clone();
    let remove_window = window.as_weak();
    window.on_remove_collection_item(move |kind, id| {
        let Some(profile) = remove_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(collection) = remove_collection_id.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(store) = remove_store.clone() else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        let weak = remove_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.set_collection_member(profile, collection, &kind, &id, false)
                            .map_err(|e| e.to_string())?;
                        db.personal_items(
                            profile,
                            iptv_library::PersonalView::Collection(collection),
                            200,
                        )
                        .map(collection_rows)
                        .map_err(|e| e.to_string())
                    }))
                });
            match result {
                Ok(rows) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_personal_items(media_rows(&rows).as_slice().into());
                            window.set_status("Item removed from collection.".into());
                        }
                    });
                }
                Err(error) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_status(
                                format!("Could not remove collection item: {error}").into(),
                            );
                        }
                    });
                }
            }
        });
    });
    let move_store = store.clone();
    let move_profile = active_profile.clone();
    let move_collection_id = active_collection.clone();
    let move_window = window.as_weak();
    window.on_move_collection_item(move |kind, id, up| {
        let Some(profile) = move_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(collection) = move_collection_id.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(store) = move_store.clone() else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        let weak = move_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.move_collection_item(profile, collection, &kind, &id, up)
                            .map_err(|e| e.to_string())?;
                        db.personal_items(
                            profile,
                            iptv_library::PersonalView::Collection(collection),
                            200,
                        )
                        .map(collection_rows)
                        .map_err(|e| e.to_string())
                    }))
                });
            match result {
                Ok(rows) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_personal_items(media_rows(&rows).as_slice().into());
                            window.set_status("Collection order updated.".into());
                        }
                    });
                }
                Err(error) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_status(
                                format!("Could not reorder collection item: {error}").into(),
                            );
                        }
                    });
                }
            }
        });
    });
    let add_store = store.clone();
    let add_profile = active_profile.clone();
    let add_collection = active_collection.clone();
    let add_window = window.as_weak();
    window.on_add_collection_item(move |kind, id| {
        let Some(profile) = add_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(collection) = add_collection.lock().ok().and_then(|value| *value) else {
            if let Some(window) = add_window.upgrade() {
                window.set_status("Open a collection first, then add catalog items to it.".into());
            }
            return;
        };
        let Some(store) = add_store.clone() else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        let weak = add_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.set_collection_member(profile, collection, &kind, &id, true)
                            .map_err(|e| e.to_string())
                    }))
                });
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    window.set_status(match result {
                        Ok(()) => "Added item to collection.".into(),
                        Err(error) => format!("Could not add item to collection: {error}").into(),
                    });
                }
            });
        });
    });
    let settings_path = portal_path.clone();
    let editor = window.as_weak();
    window.on_configure_portal(move || {
        let settings = match iptv_core::portal_settings::PortalSettings::load(&settings_path) {
            Ok(Some(settings)) => settings,
            Ok(None) => iptv_core::portal_settings::PortalSettings::default(),
            Err(error) => {
                if let Some(window) = editor.upgrade() {
                    window.set_status(format!("Could not load portal settings: {error}").into());
                }
                return;
            }
        };
        if let Some(window) = editor.upgrade() {
            window.set_portal_endpoint(settings.endpoint.into());
            window.set_portal_mac(settings.mac.into());
            window.set_portal_profile(if settings.profile.is_empty() {
                "Default".into()
            } else {
                settings.profile.into()
            });
            window.set_portal_serial(settings.serial.into());
            window.set_portal_device_id(settings.device_id.into());
            window.set_portal_device_id2(settings.device_id2.into());
            window.set_portal_editor_open(true);
        }
    });
    let save_path = portal_path.clone();
    let save_window = window.as_weak();
    window.on_save_portal(
        move |endpoint, mac, profile, serial, device_id, device_id2| {
            let mut settings = match iptv_core::portal_settings::PortalSettings::load(&save_path) {
                Ok(Some(settings)) => settings,
                Ok(None) => iptv_core::portal_settings::PortalSettings::default(),
                Err(error) => {
                    if let Some(window) = save_window.upgrade() {
                        window.set_status(
                            format!("Could not load existing settings: {error}").into(),
                        );
                    }
                    return;
                }
            };
            settings.endpoint = endpoint.to_string();
            settings.mac = mac.to_string();
            settings.profile = profile.to_string();
            settings.serial = serial.to_string();
            settings.device_id = device_id.to_string();
            settings.device_id2 = device_id2.to_string();
            match settings.save(&save_path) {
                Ok(()) => {
                    if let Some(window) = save_window.upgrade() {
                        window.set_portal_editor_open(false);
                        window.set_status("Portal settings saved securely.".into());
                    }
                }
                Err(error) => {
                    if let Some(window) = save_window.upgrade() {
                        window
                            .set_status(format!("Could not save portal settings: {error}").into());
                    }
                }
            }
        },
    );
    let create_profile_store = store.clone();
    let create_profile_account = active_account.clone();
    let create_profile_window = window.as_weak();
    window.on_create_profile(move |name| {
        if name.trim().is_empty() {
            if let Some(window) = create_profile_window.upgrade() {
                window.set_status("Profile name cannot be empty.".into());
            }
            return;
        }
        let Some(account) = create_profile_account
            .lock()
            .ok()
            .and_then(|value| value.clone())
        else {
            return;
        };
        let Some(store) = create_profile_store.clone() else {
            return;
        };
        let name = name.to_string();
        let weak = create_profile_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(
                        store.run(move |db| db.profile(&account, &name).map_err(|e| e.to_string())),
                    )
                });
            match result {
                Ok(_) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_profile_name("".into());
                            window.invoke_navigate("Profiles".into());
                            window.set_status("Profile created.".into());
                        }
                    });
                }
                Err(error) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_status(format!("Could not create profile: {error}").into());
                        }
                    });
                }
            }
        });
    });
    let switch_path = portal_path.clone();
    let switch_portal = portal.clone();
    let switch_window = window.as_weak();
    let player_for_switch = player.clone();
    let switch_account_state = active_account.clone();
    let switch_profile_state = active_profile.clone();
    let switch_connection_state = connection_ready.clone();
    window.on_switch_profile(move |id, name| {
        if let Some(player) = &player_for_switch {
            player.stop();
        }
        let Ok(profile) = id.parse::<i64>() else {
            return;
        };
        let mut settings = match iptv_core::portal_settings::PortalSettings::load(&switch_path) {
            Ok(Some(settings)) => settings,
            Ok(None) => {
                if let Some(window) = switch_window.upgrade() {
                    window.set_status("Portal settings are missing.".into());
                }
                return;
            }
            Err(error) => {
                if let Some(window) = switch_window.upgrade() {
                    window.set_status(format!("Could not load portal settings: {error}").into());
                }
                return;
            }
        };
        let config = match settings.config() {
            Ok(config) => config,
            Err(error) => {
                if let Some(window) = switch_window.upgrade() {
                    window.set_status(format!("Invalid portal settings: {error}").into());
                }
                return;
            }
        };
        let account = match config.portal_endpoint() {
            Ok(endpoint) => iptv_library::portal_account_key(endpoint.as_str(), &config.mac),
            Err(error) => {
                if let Some(window) = switch_window.upgrade() {
                    window.set_status(format!("Invalid portal endpoint: {error}").into());
                }
                return;
            }
        };
        settings.profile = name.to_string();
        if let Err(error) = settings.save(&switch_path) {
            if let Some(window) = switch_window.upgrade() {
                window.set_status(format!("Could not save selected profile: {error}").into());
            }
            return;
        }
        match switch_portal.send(iptv_core::Command::Connect {
            config,
            account: account.clone(),
            profile,
        }) {
            Ok(()) => {
                if let Ok(mut current) = switch_account_state.lock() {
                    *current = Some(account);
                }
                if let Ok(mut current) = switch_profile_state.lock() {
                    *current = Some(profile);
                }
                switch_connection_state.store(false, std::sync::atomic::Ordering::Release);
                if let Some(window) = switch_window.upgrade() {
                    window.set_active_profile_name(name);
                    window.set_active_profile_id(profile.to_string().into());
                    window.set_status("Switching profile…".into());
                }
            }
            Err(_) => {
                if let Some(window) = switch_window.upgrade() {
                    window.set_status("Portal worker is unavailable.".into());
                }
            }
        }
    });
    let rename_store = store.clone();
    let rename_account = active_account.clone();
    let rename_active = active_profile.clone();
    let rename_path = portal_path.clone();
    let rename_window = window.as_weak();
    window.on_rename_profile(move |id, name| {
        let Some(account) = rename_account.lock().ok().and_then(|value| value.clone()) else {
            return;
        };
        let Ok(id) = id.parse::<i64>() else { return };
        if name.trim().is_empty() {
            if let Some(window) = rename_window.upgrade() {
                window.set_status("Profile name cannot be empty.".into());
            }
            return;
        }
        let Some(store) = rename_store.clone() else {
            return;
        };
        let persist_active = rename_active.lock().ok().and_then(|value| *value) == Some(id);
        let name = name.to_string();
        let persisted_name = name.clone();
        let path = rename_path.clone();
        let weak = rename_window.clone();
        std::thread::spawn(move || {
            let renamed = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.rename_profile(&account, id, &name)
                            .map_err(|e| e.to_string())
                    }))
                });
            let result = if renamed.is_ok() && persist_active {
                match iptv_core::portal_settings::PortalSettings::load(&path) {
                    Ok(Some(mut settings)) => {
                        settings.profile = persisted_name.clone();
                        settings.save(&path)
                    }
                    Ok(None) => Err("Portal settings are missing after profile rename".into()),
                    Err(error) => Err(error),
                }
            } else {
                renamed
            };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok(()) => {
                            if persist_active {
                                window.set_active_profile_name(persisted_name.into());
                            }
                            window.set_profile_name("".into());
                            window.invoke_navigate("Profiles".into());
                            window.set_status("Profile renamed.".into());
                        }
                        Err(error) => {
                            window.set_status(format!("Could not rename profile: {error}").into())
                        }
                    }
                }
            });
        });
    });
    let confirm_delete_window = window.as_weak();
    window.on_confirm_delete_profile(move |id| {
        if let Some(window) = confirm_delete_window.upgrade() {
            window.set_delete_profile_id(id);
            window.set_delete_profile_confirm_open(true);
        }
    });
    let delete_store = store.clone();
    let delete_account = active_account.clone();
    let delete_active = active_profile.clone();
    let delete_window = window.as_weak();
    window.on_delete_profile(move |id| {
        let Some(account) = delete_account.lock().ok().and_then(|value| value.clone()) else {
            return;
        };
        let Some(active) = delete_active.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Ok(id) = id.parse::<i64>() else { return };
        let Some(store) = delete_store.clone() else {
            return;
        };
        let weak = delete_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.delete_profile(&account, id, active)
                            .map_err(|e| e.to_string())
                    }))
                });
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok(()) => {
                            window.invoke_navigate("Profiles".into());
                            window.set_status("Profile deleted.".into());
                        }
                        Err(error) => {
                            window.set_status(format!("Could not delete profile: {error}").into())
                        }
                    }
                }
            });
        });
    });
    let path = portal_path.clone();
    let status = window.as_weak();
    let store_for_connect = store.clone();
    let portal_for_connect = portal.clone();
    let player_for_connect = player.clone();
    let account_for_connect = active_account.clone();
    let profile_for_connect = active_profile.clone();
    let connection_for_connect = connection_ready.clone();
    window.on_connect_portal(move || {
        connection_for_connect.store(false, std::sync::atomic::Ordering::Release);
        if let Some(player) = &player_for_connect {
            player.stop();
        }
        let result = (|| {
            let settings = iptv_core::portal_settings::PortalSettings::load(&path)?
                .ok_or("Portal settings are not configured")?;
            let config = settings.config().map_err(|error| error.to_string())?;
            let endpoint = config
                .portal_endpoint()
                .map_err(|error| error.to_string())?;
            let account = iptv_library::portal_account_key(endpoint.as_str(), &config.mac);
            let profile_name = if settings.profile.trim().is_empty() {
                "Default"
            } else {
                settings.profile.trim()
            };
            let store = store_for_connect.clone().ok_or("Library unavailable")?;
            Ok::<_, String>((config, account, profile_name.to_owned(), store))
        })();
        match result {
            Ok((config, account, profile_name, store)) => {
                if let Some(window) = status.upgrade() {
                    window.set_status("Connecting to saved portal…".into());
                }
                let portal = portal_for_connect.clone();
                let weak = status.clone();
                let account_state = account_for_connect.clone();
                let profile_state = profile_for_connect.clone();
                std::thread::spawn(move || {
                    let account_for_profile = account.clone();
                    let runtime = tokio::runtime::Runtime::new();
                    let result = runtime
                        .map_err(|error| error.to_string())
                        .and_then(|runtime| {
                            runtime.block_on(
                                store
                                    .run(move |db| db.profile(&account_for_profile, &profile_name)),
                            )
                        });
                    let message = match result {
                        Ok(profile) => {
                            if let Ok(mut current) = account_state.lock() {
                                *current = Some(account.clone());
                            }
                            if let Ok(mut current) = profile_state.lock() {
                                *current = Some(profile);
                            }
                            let profile_id = profile.to_string();
                            let _ = slint::invoke_from_event_loop({
                                let weak = weak.clone();
                                move || {
                                    if let Some(window) = weak.upgrade() {
                                        window.set_active_profile_id(profile_id.into());
                                    }
                                }
                            });
                            portal
                                .send(iptv_core::Command::Connect {
                                    config,
                                    account,
                                    profile,
                                })
                                .map_err(|_| "Portal worker is unavailable".to_owned())
                        }
                        Err(error) => Err(error),
                    };
                    if let Err(error) = message {
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = weak.upgrade() {
                                window.set_status(error.into());
                            }
                        });
                    }
                });
            }
            Err(error) => {
                if let Some(window) = status.upgrade() {
                    window.set_status(error.into());
                }
            }
        }
    });
    let portal_for_items = portal.clone();
    let account_for_items = active_account.clone();
    let profile_for_items = active_profile.clone();
    let kind_for_items = selected_kind.clone();
    let connection_for_items = connection_ready.clone();
    let item_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let items_window = window.as_weak();
    let item_store = store.clone();
    let visible_rows = std::sync::Arc::new(std::sync::Mutex::new(Vec::<CatalogRow>::new()));
    let search_rows = std::sync::Arc::new(std::sync::Mutex::new(Vec::<CatalogRow>::new()));
    let catalog_filter = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let catalog_filter_for_load = catalog_filter.clone();
    let catalog_filter_for_mutations = catalog_filter.clone();
    let filter_catalog_state = catalog_filter.clone();
    let filter_rows = visible_rows.clone();
    let filter_window = window.as_weak();
    window.on_filter_catalog(move |filter| {
        let filter = filter.to_string();
        if let Ok(mut current) = filter_catalog_state.lock() {
            *current = filter.clone();
        }
        let rows = filter_rows
            .lock()
            .map(|rows| rows.clone())
            .unwrap_or_default();
        let displayed = filter_media_rows(&rows, &filter);
        if let Some(window) = filter_window.upgrade() {
            set_catalog_rows(&window, media_rows_with_artwork(&window, &displayed));
            window
                .set_status(format!("Showing {} matching cached titles.", displayed.len()).into());
        }
    });
    let artwork_seen = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::<(
        u64,
        i64,
        String,
        String,
        String,
    )>::new()));
    let artwork_lru = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::<(
        u64,
        i64,
        String,
        String,
        String,
    )>::new()));
    let request_seen = artwork_seen.clone();
    let request_lru = artwork_lru.clone();
    let request_store = store.clone();
    let request_cache = artwork_cache.clone();
    let request_settings = portal_path.clone();
    let request_profile = active_profile.clone();
    let request_account = active_account.clone();
    let request_window = window.as_weak();
    let request_generation = item_generation.clone();
    window.on_request_catalog_artwork(move |kind, id| {
        let Some(profile) = request_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(account) = request_account.lock().ok().and_then(|value| value.clone()) else {
            return;
        };
        let (Some(store), Some(cache)) = (request_store.clone(), request_cache.clone()) else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        if kind == "episode" {
            return;
        }
        let generation = request_generation.load(std::sync::atomic::Ordering::Acquire);
        let key = (
            generation,
            profile,
            account.clone(),
            kind.clone(),
            id.clone(),
        );
        if let Ok(mut seen) = request_seen.lock() {
            if !seen.insert(key.clone()) {
                return;
            }
        }
        let settings_path = request_settings.clone();
        let weak = request_window.clone();
        let profile_state = request_profile.clone();
        let account_state = request_account.clone();
        let generation_state = request_generation.clone();
        let seen = request_seen.clone();
        let lru = request_lru.clone();
        std::thread::spawn(move || {
            let display_id = id.clone();
            let display_kind = kind.clone();
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async move {
                        let lookup_kind = kind.clone();
                        let lookup_id = id.clone();
                        let entry = store
                            .run(move |db| {
                                db.entry(profile, &lookup_kind, &lookup_id)
                                    .map_err(|error| error.to_string())?
                                    .ok_or_else(|| {
                                        "Title is no longer in the cached catalog.".to_owned()
                                    })
                            })
                            .await?;
                        let raw = serde_json::from_str::<serde_json::Value>(&entry.item.raw)
                            .map_err(|error| error.to_string())?;
                        let relative = iptv_core::artwork::artwork_url(&raw)
                            .ok_or_else(|| "No server artwork is available.".to_owned())?;
                        let base = iptv_core::portal_settings::PortalSettings::load(&settings_path)
                            .ok()
                            .flatten()
                            .and_then(|settings| settings.config().ok())
                            .and_then(|config| {
                                config.portal_endpoint().ok().map(|url| url.to_string())
                            })
                            .ok_or_else(|| {
                                "Portal endpoint is unavailable for artwork.".to_owned()
                            })?;
                        let url = iptv_core::artwork::resolve_artwork_url(&base, &relative)
                            .ok_or_else(|| "Unsupported server artwork URL.".to_owned())?;
                        let path = cache.get(&url).await?;
                        decode_artwork(&path)
                    })
                });
            let Ok(pixels) = result else {
                if let Ok(mut seen) = seen.lock() {
                    seen.remove(&key);
                }
                return;
            };
            if profile_state.lock().ok().and_then(|value| *value) != Some(profile)
                || generation_state.load(std::sync::atomic::Ordering::Acquire) != generation
                || account_state
                    .lock()
                    .ok()
                    .and_then(|value| value.clone())
                    .as_deref()
                    != Some(account.as_str())
            {
                return;
            }
            let _ = slint::invoke_from_event_loop(move || {
                if profile_state.lock().ok().and_then(|value| *value) != Some(profile)
                    || generation_state.load(std::sync::atomic::Ordering::Acquire) != generation
                    || account_state
                        .lock()
                        .ok()
                        .and_then(|value| value.clone())
                        .as_deref()
                        != Some(account.as_str())
                {
                    return;
                }
                let Some(window) = weak.upgrade() else { return };
                let model = window.get_live_items();
                let Some(index) = (0..model.row_count()).find(|index| {
                    model.row_data(*index).is_some_and(|row| {
                        row.id.as_str() == display_id && row.kind.as_str() == display_kind
                    })
                }) else {
                    if let Ok(mut seen) = seen.lock() {
                        seen.remove(&key);
                    }
                    return;
                };
                let artwork = slint::Image::from_rgba8(pixels);
                if let Some(mut row) = model.row_data(index) {
                    row.artwork = artwork.clone();
                    model.set_row_data(index, row);
                }
                update_catalog_grid_artwork(&window, &display_kind, &display_id, artwork);
                let evicted = if let Ok(mut queue) = lru.lock() {
                    queue.retain(|existing| existing != &key);
                    queue.push_back(key.clone());
                    if queue.len() > 40 {
                        queue.pop_front()
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(evicted) = evicted {
                    if let Ok(mut seen) = seen.lock() {
                        seen.remove(&evicted);
                    }
                    if evicted.0 == generation && evicted.1 == profile && evicted.2 == account {
                        let model = window.get_live_items();
                        for index in 0..model.row_count() {
                            if let Some(mut row) = model.row_data(index) {
                                if row.id.as_str() == evicted.4 && row.kind.as_str() == evicted.3 {
                                    row.artwork = slint::Image::default();
                                    model.set_row_data(index, row);
                                    break;
                                }
                            }
                        }
                    }
                }
            });
        });
    });
    let visible_rows_for_load = visible_rows.clone();
    let generation_for_load = item_generation.clone();
    let category_epg_generation = epg_generation.clone();
    let category_epg_window = items_window.clone();
    let series_store = store.clone();
    let series_portal = portal.clone();
    let series_profile = active_profile.clone();
    let series_online = connection_ready.clone();
    let series_window = window.as_weak();
    let open_series_store = series_store.clone();
    let open_series_profile = series_profile.clone();
    let open_series_window = series_window.clone();
    let series_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let open_series_generation = series_generation.clone();
    let mark_scope_portal = series_portal.clone();
    let mark_scope_online = series_online.clone();
    window.on_open_series(move |series_id, series_title| {
        let Some(profile) = open_series_profile.lock().ok().and_then(|profile| *profile) else {
            return;
        };
        let Some(store) = open_series_store.clone() else {
            return;
        };
        let series_id = series_id.to_string();
        let series_title = series_title.to_string();
        let display_series_id = series_id.clone();
        let online = series_online.load(std::sync::atomic::Ordering::Acquire);
        let generation =
            open_series_generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        let generation_state = open_series_generation.clone();
        let profile_state = open_series_profile.clone();
        let portal = series_portal.clone();
        let weak = open_series_window.clone();
        let sync_series_id = series_id.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async move {
                        let sync_warning = if online {
                            let (reply, response) = tokio::sync::oneshot::channel();
                            if portal
                                .send(iptv_core::Command::SyncSeries(
                                    profile,
                                    sync_series_id,
                                    reply,
                                ))
                                .is_err()
                            {
                                Some("Series refresh worker is unavailable.".to_owned())
                            } else {
                                response.await.ok().and_then(Result::err)
                            }
                        } else {
                            None
                        };
                        let lookup_id = series_id.clone();
                        let (rows, next_id, seasons) = store
                            .run(move |db| {
                                let status = db
                                    .series_status(profile, &lookup_id)
                                    .map_err(|error| error.to_string())?;
                                let next = status
                                    .next_unwatched()
                                    .map(|episode| episode.episode.watch_id.clone())
                                    .unwrap_or_default();
                                let mut seasons = Vec::<(String, String)>::new();
                                let rows = status
                                    .episodes
                                    .into_iter()
                                    .map(|state| {
                                        let season =
                                            format!("Season {}", state.episode.season_order + 1);
                                        let season_id = state.episode.season.clone();
                                        if seasons.last().map_or(true, |(id, _)| id != &season_id) {
                                            seasons.push((season_id.clone(), season.clone()));
                                        }
                                        let mut subtitle = format!(
                                            "Season {} · Episode {}",
                                            state.episode.season_order + 1,
                                            state.episode.episode_order + 1
                                        );
                                        if state.position > 0 && !state.watched {
                                            subtitle.push_str(&format!(
                                                " · Resume at {} min",
                                                state.position / 60
                                            ));
                                        }
                                        (
                                            state.episode.watch_id,
                                            state.episode.title,
                                            season_id,
                                            season,
                                            subtitle,
                                            state.watched,
                                            state.favorite,
                                        )
                                    })
                                    .collect::<Vec<_>>();
                                Ok::<_, String>((rows, next, seasons))
                            })
                            .await?;
                        Ok::<_, String>((rows, next_id, seasons, sync_warning))
                    })
                });
            let _ = slint::invoke_from_event_loop(move || {
                if generation_state.load(std::sync::atomic::Ordering::Acquire) != generation
                    || profile_state.lock().ok().and_then(|profile| *profile) != Some(profile)
                {
                    return;
                }
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok((rows, next_id, seasons, warning)) => {
                            let rows = rows
                                .into_iter()
                                .map(
                                    |(
                                        id,
                                        title,
                                        season_id,
                                        season,
                                        subtitle,
                                        watched,
                                        favorite,
                                    )| {
                                        EpisodeRow {
                                            id: id.into(),
                                            season_id: season_id.into(),
                                            season: season.into(),
                                            title: title.into(),
                                            subtitle: subtitle.into(),
                                            watched,
                                            favorite,
                                        }
                                    },
                                )
                                .collect::<Vec<_>>();
                            window.set_series_id(display_series_id.into());
                            window.set_series_title(series_title.into());
                            window.set_series_episodes(rows.as_slice().into());
                            let seasons = seasons
                                .into_iter()
                                .map(|(id, title)| SeasonRow {
                                    id: id.into(),
                                    title: title.into(),
                                })
                                .collect::<Vec<_>>();
                            window.set_series_seasons(seasons.as_slice().into());
                            window.set_selected_season("All".into());
                            window.set_selected_season_title("All seasons".into());
                            window.set_next_episode_id(next_id.into());
                            window.set_active_screen("Series Details".into());
                            window.set_status(
                                warning
                                    .unwrap_or_else(|| {
                                        "Episodes loaded from the series catalog.".into()
                                    })
                                    .into(),
                            );
                        }
                        Err(error) => window
                            .set_status(format!("Could not load series episodes: {error}").into()),
                    }
                }
            });
        });
    });
    let refresh_series_window = series_window.clone();
    window.on_refresh_series(move |series_id, title| {
        if let Some(window) = refresh_series_window.upgrade() {
            window.invoke_open_series(series_id, title);
        }
    });
    let mark_series_store = series_store.clone();
    let mark_series_profile = series_profile.clone();
    let mark_series_window = series_window.clone();
    window.on_mark_series_watched(move |series_id, watched| {
        let Some(profile) = mark_series_profile.lock().ok().and_then(|profile| *profile) else {
            return;
        };
        let Some(store) = mark_series_store.clone() else {
            return;
        };
        let series_id = series_id.to_string();
        let weak = mark_series_window.clone();
        let profile_state = mark_series_profile.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.mark_series(profile, &series_id, None, None, watched)
                            .map_err(|error| error.to_string())
                    }))
                });
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    if profile_state.lock().ok().and_then(|profile| *profile) != Some(profile) {
                        return;
                    }
                    match result {
                        Ok(_) => {
                            let id = window.get_series_id();
                            let title = window.get_series_title();
                            window.invoke_open_series(id, title);
                        }
                        Err(error) => window.set_status(
                            format!("Could not update series watched state: {error}").into(),
                        ),
                    }
                }
            });
        });
    });
    let mark_scope_store = series_store.clone();
    let mark_scope_profile = series_profile.clone();
    let mark_scope_account = active_account.clone();
    let mark_scope_window = series_window.clone();
    window.on_mark_series_scope(move |series_id, season_id, through_id, watched| {
        let Some(profile) = mark_scope_profile.lock().ok().and_then(|profile| *profile) else {
            return;
        };
        let Some(account) = mark_scope_account
            .lock()
            .ok()
            .and_then(|account| account.clone())
        else {
            return;
        };
        let Some(store) = mark_scope_store.clone() else {
            return;
        };
        let series_id = series_id.to_string();
        let season_id = season_id.to_string();
        let through_id = through_id.to_string();
        let online = mark_scope_online.load(std::sync::atomic::Ordering::Acquire);
        let portal = mark_scope_portal.clone();
        let profile_state = mark_scope_profile.clone();
        let account_state = mark_scope_account.clone();
        let weak = mark_scope_window.clone();
        std::thread::spawn(move || {
            let profile_state_for_ui = profile_state.clone();
            let account_state_for_ui = account_state.clone();
            let account_for_ui = account.clone();
            let series_id_for_ui = series_id.clone();
            let result =
                tokio::runtime::Runtime::new()
                    .map_err(|error| error.to_string())
                    .and_then(|runtime| {
                        runtime.block_on(async move {
                            if profile_state.lock().ok().and_then(|value| *value) != Some(profile)
                                || account_state
                                    .lock()
                                    .ok()
                                    .and_then(|value| value.clone())
                                    .as_deref()
                                    != Some(account.as_str())
                            {
                                return Err("Profile changed before the update could be applied."
                                    .to_owned());
                            }
                            if online {
                                let (reply, response) = tokio::sync::oneshot::channel();
                                if portal
                                    .send(iptv_core::Command::SyncSeries(
                                        profile,
                                        series_id.clone(),
                                        reply,
                                    ))
                                    .is_ok()
                                {
                                    let _ = response.await;
                                }
                            }
                            if profile_state.lock().ok().and_then(|value| *value) != Some(profile)
                                || account_state
                                    .lock()
                                    .ok()
                                    .and_then(|value| value.clone())
                                    .as_deref()
                                    != Some(account.as_str())
                            {
                                return Err("Profile changed before the update could be applied."
                                    .to_owned());
                            }
                            let series = series_id.clone();
                            let season = (!season_id.is_empty()).then(|| season_id.clone());
                            let through = (!through_id.is_empty()).then(|| through_id.clone());
                            store
                                .run(move |db| {
                                    db.mark_series(
                                        profile,
                                        &series,
                                        season.as_deref(),
                                        through.as_deref(),
                                        watched,
                                    )
                                    .map_err(|error| error.to_string())
                                })
                                .await
                        })
                    });
            let _ = slint::invoke_from_event_loop(move || {
                if profile_state_for_ui.lock().ok().and_then(|value| *value) != Some(profile)
                    || account_state_for_ui
                        .lock()
                        .ok()
                        .and_then(|value| value.clone())
                        .as_deref()
                        != Some(account_for_ui.as_str())
                {
                    return;
                }
                if let Some(window) = weak.upgrade() {
                    if window.get_series_id().as_str() != series_id_for_ui {
                        return;
                    }
                    match result {
                        Ok(count) => {
                            window.set_status(format!("Updated {count} known episodes.").into());
                            let title = window.get_series_title();
                            window.invoke_open_series(series_id_for_ui.into(), title);
                        }
                        Err(error) => window.set_status(
                            format!("Could not update season watch state: {error}").into(),
                        ),
                    }
                }
            });
        });
    });
    let epg_portal = portal_for_items.clone();
    let epg_account_state = account_for_items.clone();
    let epg_window = items_window.clone();
    let select_epg_portal = epg_portal.clone();
    let select_epg_account = epg_account_state.clone();
    let select_epg_window = epg_window.clone();
    let select_epg_generation = epg_generation.clone();
    window.on_select_live_channel(move |channel| {
        let Some(account) = select_epg_account
            .lock()
            .ok()
            .and_then(|value| value.clone())
        else {
            return;
        };
        request_epg(
            select_epg_window.clone(),
            select_epg_portal.clone(),
            select_epg_account.clone(),
            account,
            channel.to_string(),
            false,
            select_epg_generation.clone(),
        );
    });
    let refresh_epg_portal = epg_portal.clone();
    let refresh_epg_account = epg_account_state.clone();
    let refresh_epg_window = epg_window.clone();
    let refresh_epg_generation = epg_generation.clone();
    window.on_refresh_epg(move || {
        let Some(account) = refresh_epg_account
            .lock()
            .ok()
            .and_then(|value| value.clone())
        else {
            return;
        };
        let Some(window) = refresh_epg_window.upgrade() else {
            return;
        };
        let channel = window.get_selected_channel_id().to_string();
        if channel.is_empty() {
            return;
        }
        request_epg(
            refresh_epg_window.clone(),
            refresh_epg_portal.clone(),
            refresh_epg_account.clone(),
            account,
            channel,
            true,
            refresh_epg_generation.clone(),
        );
    });
    let details_store = store.clone();
    let details_portal = portal.clone();
    let details_profile = active_profile.clone();
    let details_account = active_account.clone();
    let details_window = window.as_weak();
    let open_details_window = details_window.clone();
    let details_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let open_details_generation = details_generation.clone();
    window.on_open_details(move |kind, id, title| {
        let Some(profile) = details_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(store) = details_store.clone() else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        let title = title.to_string();
        let account = details_account.lock().ok().and_then(|value| value.clone());
        let generation =
            open_details_generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        let generation_state = open_details_generation.clone();
        let profile_state = details_profile.clone();
        let account_state = details_account.clone();
        let portal = details_portal.clone();
        let weak = open_details_window.clone();
        if let Some(window) = weak.upgrade() {
            window.set_details_open(true);
            window.set_details_kind(kind.clone().into());
            window.set_details_id(id.clone().into());
            window.set_details_title(title.clone().into());
            window.set_details_text("Loading available metadata…".into());
            window.invoke_preview_media(kind.clone().into(), id.clone().into());
        }
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async move {
                        let lookup_kind = kind;
                        let lookup_id = id;
                        let entry = store
                            .run(move |db| {
                                db.entry(profile, &lookup_kind, &lookup_id)
                                    .map_err(|error| error.to_string())?
                                    .ok_or_else(|| {
                                        "This title is no longer in the cached catalog.".to_owned()
                                    })
                            })
                            .await?;
                        let (reply, response) = tokio::sync::oneshot::channel();
                        portal
                            .send(iptv_core::Command::DetailsReply(profile, entry, reply))
                            .map_err(|_| "Portal worker is unavailable".to_owned())?;
                        response
                            .await
                            .map_err(|_| "Metadata request was cancelled".to_owned())?
                    })
                });
            let _ = slint::invoke_from_event_loop(move || {
                if generation_state.load(std::sync::atomic::Ordering::Acquire) != generation
                    || profile_state.lock().ok().and_then(|value| *value) != Some(profile)
                    || account_state.lock().ok().and_then(|value| value.clone()) != account
                {
                    return;
                }
                if let Some(window) = weak.upgrade() {
                    if window.get_details_open() {
                        window.set_details_text(match result {
                            Ok(text) if !text.trim().is_empty() => text.into(),
                            Ok(_) => "No metadata is available for this title.".into(),
                            Err(error) => format!("Metadata unavailable: {error}").into(),
                        });
                    }
                }
            });
        });
    });
    let close_details_generation = details_generation.clone();
    let close_details_window = details_window.clone();
    window.on_close_details(move || {
        close_details_generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if let Some(window) = close_details_window.upgrade() {
            window.set_details_open(false);
        }
    });
    let category_for_load = selected_catalog_category.clone();
    window.on_select_live_category(move |category_id| {
        if let Ok(mut filter) = catalog_filter_for_load.lock() {
            filter.clear();
        }
        if let Some(window) = items_window.upgrade() {
            window.set_catalog_filter("".into());
        }
        let account = account_for_items
            .lock()
            .ok()
            .and_then(|account| account.clone());
        let Some(account) = account else { return };
        let Some(profile) = profile_for_items.lock().ok().and_then(|profile| *profile) else {
            return;
        };
        let kind = kind_for_items
            .lock()
            .map(|kind| *kind)
            .unwrap_or(iptv_providers::stalker::Kind::Live);
        if kind == iptv_providers::stalker::Kind::Live {
            category_epg_generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            if let Some(window) = category_epg_window.upgrade() {
                window.set_selected_channel_id("".into());
                window.set_epg_state("Select a channel to load its guide.".into());
                window.set_epg_current_title("".into());
                window.set_epg_next_title("".into());
                window.set_epg_progress(0.0);
                window.set_epg_progress_step(0.0);
                window.set_epg_progress_label("".into());
                window.set_epg_programs([].as_slice().into());
            }
        }
        let online = connection_for_items.load(std::sync::atomic::Ordering::Acquire);
        let category = category_id.to_string();
        if let Ok(mut selected) = category_for_load.lock() {
            *selected = category.clone();
        }
        let everything = category.is_empty();
        let favorites_only = category == "@favorites";
        let category_filter = (!everything && !favorites_only).then(|| category.clone());
        let generation = generation_for_load.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        let current_generation = generation_for_load.clone();
        let weak = items_window.clone();
        let store = item_store.clone();
        let portal = portal_for_items.clone();
        let visible_rows = visible_rows_for_load.clone();
        let filter_for_request = catalog_filter_for_load.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| runtime.block_on(async {
                    let Some(store) = store else {
                        return Err("Library unavailable".to_owned());
                    };
                    let kind_name = iptv_core::kind_name(kind);
                    let cached_category = category_filter.clone();
                    let cached_favorites = favorites_only;
                    let cached_kind = kind_name.to_owned();
                    let cached_entries = store.run(move |db| {
                        let sort = catalog_sort_from_index(saved_catalog_sort(
                            db.preference(profile, "catalog_sort")?,
                        ));
                        if cached_favorites {
                            db.query_favorites(profile, &cached_kind, "", sort, 500, 0)
                        } else {
                            db.query(profile, &cached_kind, cached_category.as_deref(), "", sort, 500, 0)
                        }
                    }).await.map_err(|error| error.to_string())?;
                    let cached_rows = cached_entries.into_iter().map(|entry| CatalogRow {
                        id: entry.item.id.into(),
                        kind: entry.item.kind.into(),
                        title: entry.item.title.into(),
                        favorite: entry.favorite,
                        watched: entry.watched,
                    }).collect::<Vec<_>>();
                    if current_generation.load(std::sync::atomic::Ordering::Acquire) != generation {
                        return Ok(());
                    }
                    if let Ok(mut visible) = visible_rows.lock() {
                        *visible = cached_rows.clone();
                    }
                    let cached_weak = weak.clone();
                    let cached_status = if online {
                        "Showing cached titles while checking for updates.".to_owned()
                    } else {
                        "Showing cached titles while offline.".to_owned()
                    };
                    let cached_display = cached_rows.clone();
                    let display_filter = filter_for_request.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = cached_weak.upgrade() {
                            let filter = display_filter.lock().map(|filter| filter.clone()).unwrap_or_default();
                            let displayed = filter_media_rows(&cached_display, &filter);
                            set_catalog_rows(&window, media_rows_with_artwork(&window, &displayed));
                            window.set_status(cached_status.into());
                        }
                    });
                    if everything || favorites_only {
                        let sync_store = store.clone();
                        let sync_portal = portal.clone();
                        let sync_account = account.clone();
                        let progress_window = weak.clone();
                        let progress_generation = current_generation.clone();
                        iptv_core::sync_catalog(
                            &sync_store,
                            &sync_portal,
                            &sync_account,
                            profile,
                            kind,
                            false,
                            move |progress| {
                                let weak = progress_window.clone();
                                let still_current = progress_generation.load(std::sync::atomic::Ordering::Acquire) == generation;
                                if still_current {
                                    let _ = slint::invoke_from_event_loop(move || {
                                        if let Some(window) = weak.upgrade() {
                                            window.set_status(format!("Syncing categories: {}/{} ({} failed)…", progress.processed, progress.total, progress.failed).into());
                                        }
                                    });
                                }
                            },
                        ).await?;
                        let refresh_kind = kind_name.to_owned();
                        let refresh_favorites = favorites_only;
                        let refreshed = store.run(move |db| {
                            let sort = catalog_sort_from_index(saved_catalog_sort(
                                db.preference(profile, "catalog_sort")?,
                            ));
                            if refresh_favorites {
                                db.query_favorites(profile, &refresh_kind, "", sort, 500, 0)
                            } else {
                                db.query(profile, &refresh_kind, None, "", sort, 500, 0)
                            }
                        }).await.map_err(|error| error.to_string())?;
                        let rows = refreshed.into_iter().map(|entry| CatalogRow {
                            id: entry.item.id.into(),
                            kind: entry.item.kind.into(),
                            title: entry.item.title.into(),
                            favorite: entry.favorite,
                            watched: entry.watched,
                        }).collect::<Vec<_>>();
                        if current_generation.load(std::sync::atomic::Ordering::Acquire) != generation {
                            return Ok(());
                        }
                        if let Ok(mut visible) = visible_rows.lock() {
                            *visible = rows.clone();
                        }
                        let refreshed_weak = weak.clone();
                        let refreshed_status = if favorites_only { "Favorites refreshed." } else { "Everything refreshed." };
                        let display_filter = filter_for_request.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(window) = refreshed_weak.upgrade() {
                                let filter = display_filter.lock().map(|filter| filter.clone()).unwrap_or_default();
                                let displayed = filter_media_rows(&rows, &filter);
                                set_catalog_rows(&window, media_rows_with_artwork(&window, &displayed));
                                window.set_status(refreshed_status.into());
                            }
                        });
                        return Ok(());
                    }
                    let account_for_sync = account.clone();
                    let category_for_sync = category.clone();
                    let kind_for_sync = kind_name.to_owned();
                    let is_synced = store.run(move |db| {
                        db.category_synced(&account_for_sync, &kind_for_sync, &category_for_sync)
                    }).await.unwrap_or(false);
                    if !online || is_synced {
                        return Ok(());
                    }
                    let (reply, response) = tokio::sync::oneshot::channel();
                    portal.send(iptv_core::Command::CategoryItems {
                        account: account.clone(),
                        kind,
                        id: category.clone(),
                        refresh_live: false,
                        reply,
                    }).map_err(|_| "Portal worker is unavailable".to_owned())?;
                    let items = response.await
                        .map_err(|_| "Category request was cancelled".to_owned())??;
                    let merge_account = account.clone();
                    let merge_category = category.clone();
                    let merge_kind = kind_name.to_owned();
                    let query_category = category_filter.clone();
                    let entries = store.run(move |db| {
                        db.merge_category(
                            &merge_account,
                            &merge_kind,
                            &merge_category,
                            &items,
                            true,
                        )?;
                        let sort = catalog_sort_from_index(saved_catalog_sort(
                            db.preference(profile, "catalog_sort")?,
                        ));
                        db.query(
                            profile,
                            &merge_kind,
                            query_category.as_deref(),
                            "",
                            sort,
                            500,
                            0,
                        )
                    }).await.map_err(|error| error.to_string())?;
                    let rows = entries.into_iter().map(|entry| CatalogRow {
                        id: entry.item.id.into(),
                        kind: entry.item.kind.into(),
                        title: entry.item.title.into(),
                        favorite: entry.favorite,
                        watched: entry.watched,
                    }).collect::<Vec<_>>();
                    if current_generation.load(std::sync::atomic::Ordering::Acquire) != generation {
                        return Ok(());
                    }
                    if let Ok(mut visible) = visible_rows.lock() {
                        *visible = rows.clone();
                    }
                    let refreshed_weak = weak.clone();
                    let display_filter = filter_for_request.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = refreshed_weak.upgrade() {
                            let filter = display_filter.lock().map(|filter| filter.clone()).unwrap_or_default();
                            let displayed = filter_media_rows(&rows, &filter);
                            set_catalog_rows(&window, media_rows_with_artwork(&window, &displayed));
                            window.set_status("Category refreshed and cached.".into());
                        }
                    });
                    Ok::<_, String>(())
                }));
            if let Err(error) = result {
                if current_generation.load(std::sync::atomic::Ordering::Acquire) == generation {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_status(format!("Could not refresh category; cached titles remain available: {error}").into());
                        }
                    });
                }
            }
        });
    });
    let action_profile = active_profile.clone();
    let action_store = store.clone();
    let action_window = window.as_weak();
    let favorite_rows = visible_rows.clone();
    let favorite_search_rows = search_rows.clone();
    let favorite_filter = catalog_filter_for_mutations.clone();
    window.on_toggle_favorite(move |kind, id| {
        let Some(profile) = action_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(store) = action_store.clone() else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        let row_kind = kind.clone();
        let row_id = id.clone();
        let favorite_rows = favorite_rows.clone();
        let favorite_search_rows = favorite_search_rows.clone();
        let display_filter = favorite_filter.clone();
        let weak = action_window.clone();
        let profile_state = action_profile.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.toggle_local_favorite(profile, &kind, &id)
                            .map_err(|error| error.to_string())
                    }))
                });
            if profile_state.lock().ok().and_then(|value| *value) != Some(profile) {
                return;
            }
            let favorite = result.ok();
            if let Some(favorite) = favorite {
                if let Ok(mut rows) = favorite_rows.lock() {
                    if let Some(row) = rows
                        .iter_mut()
                        .find(|row| row.id == row_id && row.kind == row_kind)
                    {
                        row.favorite = favorite;
                    }
                }
                if let Ok(mut rows) = favorite_search_rows.lock() {
                    if let Some(row) = rows
                        .iter_mut()
                        .find(|row| row.id == row_id && row.kind == row_kind)
                    {
                        row.favorite = favorite;
                    }
                }
            }
            let rows = favorite_rows
                .lock()
                .map(|rows| rows.clone())
                .unwrap_or_default();
            let search_results = favorite_search_rows
                .lock()
                .map(|rows| rows.clone())
                .unwrap_or_default();
            let episode_id = row_id.clone();
            let episode_kind = row_kind.clone();
            let display_filter = display_filter.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    let filter = display_filter
                        .lock()
                        .map(|filter| filter.clone())
                        .unwrap_or_default();
                    let displayed = filter_media_rows(&rows, &filter);
                    set_catalog_rows(&window, media_rows_with_artwork(&window, &displayed));
                    set_search_rows(&window, &search_results);
                    if episode_kind == "episode" {
                        if let Some(favorite) = favorite {
                            let model = window.get_series_episodes();
                            for index in 0..model.row_count() {
                                if let Some(mut row) = model.row_data(index) {
                                    if row.id.as_str() == episode_id {
                                        row.favorite = favorite;
                                        model.set_row_data(index, row);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    window.set_status(match favorite {
                        Some(true) => "Added to favorites.".into(),
                        Some(false) => "Removed from favorites.".into(),
                        None => "Could not update favorite.".into(),
                    });
                }
            });
        });
    });
    let watched_profile = active_profile.clone();
    let watched_store = store.clone();
    let watched_window = window.as_weak();
    let watched_rows = visible_rows.clone();
    let watched_search_rows = search_rows.clone();
    let watched_filter = catalog_filter_for_mutations.clone();
    window.on_toggle_watched(move |kind, id, watched| {
        let Some(profile) = watched_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(store) = watched_store.clone() else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        let row_kind = kind.clone();
        let row_id = id.clone();
        let watched_rows = watched_rows.clone();
        let watched_search_rows = watched_search_rows.clone();
        let display_filter = watched_filter.clone();
        let weak = watched_window.clone();
        let profile_state = watched_profile.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.mark(profile, &kind, &id, watched)
                            .map_err(|error| error.to_string())
                    }))
                });
            if profile_state.lock().ok().and_then(|value| *value) != Some(profile) {
                return;
            }
            if result.is_ok() {
                if let Ok(mut rows) = watched_rows.lock() {
                    if let Some(row) = rows
                        .iter_mut()
                        .find(|row| row.id == row_id && row.kind == row_kind)
                    {
                        row.watched = watched;
                    }
                }
                if let Ok(mut rows) = watched_search_rows.lock() {
                    if let Some(row) = rows
                        .iter_mut()
                        .find(|row| row.id == row_id && row.kind == row_kind)
                    {
                        row.watched = watched;
                    }
                }
            }
            let rows = watched_rows
                .lock()
                .map(|rows| rows.clone())
                .unwrap_or_default();
            let search_results = watched_search_rows
                .lock()
                .map(|rows| rows.clone())
                .unwrap_or_default();
            let episode_id = row_id.clone();
            let episode_kind = row_kind.clone();
            let display_filter = display_filter.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    let filter = display_filter
                        .lock()
                        .map(|filter| filter.clone())
                        .unwrap_or_default();
                    let displayed = filter_media_rows(&rows, &filter);
                    set_catalog_rows(&window, media_rows_with_artwork(&window, &displayed));
                    set_search_rows(&window, &search_results);
                    if result.is_ok() && episode_kind == "episode" {
                        let model = window.get_series_episodes();
                        for index in 0..model.row_count() {
                            if let Some(mut row) = model.row_data(index) {
                                if row.id.as_str() == episode_id {
                                    row.watched = watched;
                                    model.set_row_data(index, row);
                                    break;
                                }
                            }
                        }
                    }
                    window.set_status(if result.is_ok() {
                        if watched {
                            "Marked watched.".into()
                        } else {
                            "Marked unwatched.".into()
                        }
                    } else {
                        "Could not update watch state.".into()
                    });
                }
            });
        });
    });
    let category_toggle_store = store.clone();
    let category_toggle_profile = active_profile.clone();
    let category_toggle_kind = selected_kind.clone();
    let category_toggle_window = window.as_weak();
    window.on_toggle_category(move |category_id, hide| {
        let Some(profile) = category_toggle_profile
            .lock()
            .ok()
            .and_then(|profile| *profile)
        else {
            return;
        };
        let kind = category_toggle_kind
            .lock()
            .map(|kind| *kind)
            .unwrap_or(iptv_providers::stalker::Kind::Live);
        let kind_name = match kind {
            iptv_providers::stalker::Kind::Live => "live",
            iptv_providers::stalker::Kind::Movie => "movie",
            iptv_providers::stalker::Kind::Series => "series",
        };
        let Some(store) = category_toggle_store.clone() else {
            return;
        };
        let category = category_id.to_string();
        let weak = category_toggle_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.exclude(profile, kind_name, &category, hide)
                            .map_err(|error| error.to_string())
                    }))
                });
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok(()) => {
                            let rows = window
                                .get_live_categories()
                                .iter()
                                .map(|item| CategoryItem {
                                    id: item.id.clone(),
                                    title: item.title.clone(),
                                    hidden: if item.id == category_id {
                                        hide
                                    } else {
                                        item.hidden
                                    },
                                })
                                .collect::<Vec<_>>();
                            window.set_live_categories(rows.as_slice().into());
                        }
                        Err(error) => {
                            window.set_status(format!("Could not update category: {error}").into())
                        }
                    }
                }
            });
        });
    });
    let search_store = store.clone();
    let search_profile = active_profile.clone();
    let search_window = window.as_weak();
    let search_rows_for_load = search_rows.clone();
    let search_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let search_generation_for_load = search_generation.clone();
    window.on_search_catalog(move |query| {
        let Some(profile) = search_profile.lock().ok().and_then(|profile| *profile) else {
            if let Some(window) = search_window.upgrade() {
                window.set_status("Connect to a portal before searching.".into());
            }
            return;
        };
        let Some(store) = search_store.clone() else {
            return;
        };
        let query = query.to_string();
        let generation =
            search_generation_for_load.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        let current_generation = search_generation_for_load.clone();
        let profile_state = search_profile.clone();
        let weak = search_window.clone();
        let search_rows_for_load = search_rows_for_load.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async {
                        let entries = store
                            .run(move |db| db.search(profile, &query, 100, 0))
                            .await
                            .map_err(|error| error.to_string())?;
                        let coverage = store
                            .run(move |db| {
                                let mut total = 0_u64;
                                let mut complete = 0_u64;
                                for kind in ["live", "movie", "series"] {
                                    let (kind_total, kind_complete) = db
                                        .catalog_coverage(profile, kind)
                                        .map_err(|error| error.to_string())?;
                                    total += kind_total;
                                    complete += kind_complete;
                                }
                                Ok::<_, String>((total, complete))
                            })
                            .await
                            .map_err(|error| error.to_string())?;
                        Ok::<_, String>((entries, coverage))
                    })
                });
            match result {
                Ok((entries, (total_categories, complete_categories))) => {
                    if current_generation.load(std::sync::atomic::Ordering::Acquire) != generation
                        || profile_state.lock().ok().and_then(|value| *value) != Some(profile)
                    {
                        return;
                    }
                    let rows = entries
                        .into_iter()
                        .map(|entry| CatalogRow {
                            id: entry.item.id.into(),
                            kind: entry.item.kind.into(),
                            title: entry.item.title.into(),
                            favorite: entry.favorite,
                            watched: entry.watched,
                        })
                        .collect::<Vec<_>>();
                    let coverage_label =
                        search_coverage_label(total_categories, complete_categories);
                    if let Ok(mut current) = search_rows_for_load.lock() {
                        *current = rows.clone();
                    }
                    let latest_generation = current_generation.clone();
                    let latest_profile = profile_state.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if latest_generation.load(std::sync::atomic::Ordering::Acquire)
                            == generation
                            && latest_profile.lock().ok().and_then(|value| *value) == Some(profile)
                        {
                            if let Some(window) = weak.upgrade() {
                                set_search_rows(&window, &rows);
                                window.set_search_coverage(coverage_label.into());
                                window.set_status(
                                    "Search completed against cached catalog data.".into(),
                                );
                            }
                        }
                    });
                }
                Err(error) => {
                    if current_generation.load(std::sync::atomic::Ordering::Acquire) != generation
                        || profile_state.lock().ok().and_then(|value| *value) != Some(profile)
                    {
                        return;
                    }
                    let failed_generation = current_generation.clone();
                    let failed_profile = profile_state.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if failed_generation.load(std::sync::atomic::Ordering::Acquire)
                            == generation
                            && failed_profile.lock().ok().and_then(|value| *value) == Some(profile)
                        {
                            if let Some(window) = weak.upgrade() {
                                window.set_status(format!("Search failed: {error}").into());
                            }
                        }
                    });
                }
            }
        });
    });
    let artwork_generation = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let preview_generation = artwork_generation.clone();
    let preview_store = store.clone();
    let preview_cache = artwork_cache.clone();
    let preview_path = portal_path.clone();
    let preview_profile = active_profile.clone();
    let preview_window = window.as_weak();
    window.on_preview_media(move |kind, id| {
        let Some(profile) = preview_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let (Some(store), Some(cache)) = (preview_store.clone(), preview_cache.clone()) else {
            return;
        };
        let generation = preview_generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1;
        let current_generation = preview_generation.clone();
        let kind = kind.to_string();
        let id = id.to_string();
        let settings_path = preview_path.clone();
        let weak = preview_window.clone();
        if let Some(window) = weak.upgrade() {
            window.set_artwork_preview(slint::Image::default());
            window.set_artwork_preview_title("Loading artwork…".into());
        }
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async move {
                        let entry_kind = kind.clone();
                        let entry_id = id.clone();
                        let entry = store
                            .run(move |db| {
                                db.entry(profile, &entry_kind, &entry_id)
                                    .map_err(|error| error.to_string())
                            })
                            .await?;
                        let Some(entry) = entry else {
                            return Err("Selected title is no longer in the catalog.".to_owned());
                        };
                        let settings =
                            iptv_core::portal_settings::PortalSettings::load(&settings_path)
                                .map_err(|error| error.to_string())?
                                .ok_or_else(|| "Portal settings are missing.".to_owned())?;
                        let base = settings
                            .config()
                            .map_err(|error| error.to_string())?
                            .portal_endpoint()
                            .map_err(|error| error.to_string())?
                            .to_string();
                        let raw = serde_json::from_str(&entry.item.raw).unwrap_or_default();
                        let relative = iptv_core::artwork::artwork_url(&raw).ok_or_else(|| {
                            "No server artwork is available for this title.".to_owned()
                        })?;
                        let url = iptv_core::artwork::resolve_artwork_url(&base, &relative)
                            .ok_or_else(|| "The server artwork URL is invalid.".to_owned())?;
                        let path = cache.get(&url).await?;
                        let pixels = decode_artwork(&path)?;
                        Ok::<_, String>((entry.item.title, pixels))
                    })
                });
            let _ = slint::invoke_from_event_loop(move || {
                if current_generation.load(std::sync::atomic::Ordering::Acquire) != generation {
                    return;
                }
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok((title, pixels)) => {
                            window.set_artwork_preview(slint::Image::from_rgba8(pixels));
                            window.set_artwork_preview_title(title.into());
                        }
                        Err(error) => {
                            window.set_artwork_preview(slint::Image::default());
                            window.set_artwork_preview_title("".into());
                            window.set_status(format!("Artwork unavailable: {error}").into());
                        }
                    }
                }
            });
        });
    });
    let clear_preview_generation = artwork_generation.clone();
    let clear_preview_window = window.as_weak();
    window.on_clear_artwork_preview(move || {
        clear_preview_generation.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if let Some(window) = clear_preview_window.upgrade() {
            window.set_artwork_preview(slint::Image::default());
            window.set_artwork_preview_title("".into());
        }
    });
    let transfer_manager = transfers.clone();
    let transfer_account = active_account.clone();
    let transfer_window = window.as_weak();
    window.on_load_transfers(move || {
        let account = transfer_account.lock().ok().and_then(|value| value.clone());
        let Some(account) = account else {
            if let Some(window) = transfer_window.upgrade() {
                window.set_status("Connect to the transfer account to load its queue.".into());
            }
            return;
        };
        let Some(transfers) = transfer_manager.clone() else {
            if let Some(window) = transfer_window.upgrade() {
                window.set_status("Transfer manager is unavailable.".into());
            }
            return;
        };
        let weak = transfer_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| runtime.block_on(transfers.list(account)));
            match result {
                Ok(items) => {
                    let rows = transfer_rows(items);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_transfers(rows.as_slice().into());
                            window.set_active_screen("Downloads/Recordings".into());
                            window.set_status("Transfer queue loaded.".into());
                        }
                    });
                }
                Err(error) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_status(format!("Could not load transfers: {error}").into());
                        }
                    });
                }
            }
        });
    });
    let series_download_portal = portal.clone();
    let series_download_account = active_account.clone();
    let series_download_window = window.as_weak();
    window.on_enqueue_series_download(move |movie, title| {
        let Some(account) = series_download_account
            .lock()
            .ok()
            .and_then(|value| value.clone())
        else {
            return;
        };
        let movie = movie.to_string();
        let title = title.to_string();
        queue_series_download(
            series_download_portal.clone(),
            account,
            movie,
            title,
            None,
            series_download_window.clone(),
        );
    });
    let season_download_portal = portal.clone();
    let season_download_account = active_account.clone();
    let season_download_window = window.as_weak();
    window.on_enqueue_season_download(move |movie, title, season, season_title| {
        let Some(account) = season_download_account
            .lock()
            .ok()
            .and_then(|value| value.clone())
        else {
            return;
        };
        queue_series_download(
            season_download_portal.clone(),
            account,
            movie.to_string(),
            title.to_string(),
            Some((season.to_string(), season_title.to_string())),
            season_download_window.clone(),
        );
    });

    let enqueue_manager = transfers.clone();
    let enqueue_store = store.clone();
    let enqueue_profile = active_profile.clone();
    let enqueue_account = active_account.clone();
    let enqueue_window = window.as_weak();
    window.on_enqueue_transfer(move |kind, id, title| {
        let Some(profile) = enqueue_profile.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Some(account) = enqueue_account.lock().ok().and_then(|value| value.clone()) else {
            return;
        };
        let Some(manager) = enqueue_manager.clone() else {
            return;
        };
        let Some(store) = enqueue_store.clone() else {
            return;
        };
        let kind = kind.to_string();
        let id = id.to_string();
        let title = title.to_string();
        let weak = enqueue_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async {
                        let search_title = title.clone();
                        let search_kind = kind.clone();
                        let expected_id = id.clone();
                        let (entry, episode) = store
                            .run(move |db| {
                                if search_kind == "episode" {
                                    let [series, season, episode]: [String; 3] =
                                        serde_json::from_str(&expected_id)
                                            .map_err(|_| "Invalid episode identity".to_owned())?;
                                    let status = db
                                        .series_status(profile, &series)
                                        .map_err(|error| error.to_string())?;
                                    let state = status
                                        .episodes
                                        .into_iter()
                                        .find(|state| {
                                            state.episode.season == season
                                                && state.episode.id == episode
                                        })
                                        .ok_or_else(|| {
                                            "The selected episode is no longer available."
                                                .to_owned()
                                        })?;
                                    let entry = iptv_library::Entry {
                                        item: iptv_library::Item {
                                            id: state.episode.watch_id,
                                            kind: "episode".into(),
                                            parent: Some(series.clone()),
                                            title: search_title,
                                            raw: "{}".into(),
                                            added: None,
                                        },
                                        favorite: state.favorite,
                                        watched: state.watched,
                                        position: state.position,
                                    };
                                    Ok::<_, String>((
                                        entry,
                                        Some(iptv_core::Episode {
                                            movie: series,
                                            season,
                                            id: episode,
                                            number: None,
                                        }),
                                    ))
                                } else {
                                    let entry = db
                                        .query(
                                            profile,
                                            &search_kind,
                                            None,
                                            &search_title,
                                            iptv_library::Sort::Provider,
                                            100,
                                            0,
                                        )
                                        .map_err(|error| error.to_string())?
                                        .into_iter()
                                        .find(|entry| entry.item.id == expected_id)
                                        .ok_or_else(|| {
                                            "The selected catalog item is no longer available."
                                                .to_owned()
                                        })?;
                                    Ok((entry, None))
                                }
                            })
                            .await?;
                        manager
                            .enqueue(account, iptv_core::Selection { entry, episode })
                            .await
                    })
                });
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    window.set_status(match result {
                        Ok(_) => "Added to transfer queue.".into(),
                        Err(error) => format!("Could not enqueue transfer: {error}").into(),
                    });
                }
            });
        });
    });
    let confirm_window = window.as_weak();
    window.on_confirm_remove_transfer(move |id| {
        if let Some(window) = confirm_window.upgrade() {
            window.set_remove_transfer_id(id);
            window.set_remove_transfer_confirm_open(true);
        }
    });
    let action_manager = transfers.clone();
    let action_account = active_account.clone();
    let action_window = window.as_weak();
    window.on_transfer_action(move |id, action| {
        let Some(account) = action_account.lock().ok().and_then(|value| value.clone()) else {
            return;
        };
        let Ok(id) = id.parse::<i64>() else { return };
        let Some(transfers) = action_manager.clone() else {
            return;
        };
        let action = action.to_string();
        let weak = action_window.clone();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async {
                        match action.as_str() {
                            "stop" => transfers.stop(account.clone(), id).await?,
                            "retry" => transfers.retry(account.clone(), id).await?,
                            "remove" => transfers.remove(account.clone(), id).await?,
                            _ => return Err("Unknown transfer action".into()),
                        }
                        transfers.list(account).await
                    })
                });
            match result {
                Ok(items) => {
                    let rows = transfer_rows(items);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_transfers(rows.as_slice().into());
                            window.set_status("Transfer queue updated.".into());
                        }
                    });
                }
                Err(error) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_status(format!("Transfer action failed: {error}").into());
                        }
                    });
                }
            }
        });
    });
    let epg_progress_timer = slint::Timer::default();
    let epg_progress_window = window.as_weak();
    epg_progress_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_secs(30),
        move || {
            let Some(window) = epg_progress_window.upgrade() else {
                return;
            };
            if window.get_selected_channel_id().is_empty() {
                return;
            }
            let step = window.get_epg_progress_step();
            if step <= 0.0 {
                return;
            }
            let progress = (window.get_epg_progress() + step * 30.0).min(1.0);
            window.set_epg_progress(progress);
            window.set_epg_progress_label(
                format!("Current program · {:.0}%", progress * 100.0).into(),
            );
            if progress >= 1.0 {
                window.invoke_refresh_epg();
            }
        },
    );
    let auto_connect_timer = slint::Timer::default();
    if auto_connect {
        let weak = window.as_weak();
        auto_connect_timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(1),
            move || {
                if let Some(window) = weak.upgrade() {
                    window.invoke_connect_portal();
                }
            },
        );
    }
    let run_result = window.run();
    auto_connect_timer.stop();
    epg_progress_timer.stop();
    if let Some(player) = &player {
        player.shutdown();
    }
    let _ = playbin.set_state(gst::State::Null);
    if let Some(transfers) = &transfers {
        if let Ok(runtime) = tokio::runtime::Runtime::new() {
            runtime.block_on(transfers.shutdown());
        }
    }
    let (shutdown, reply) = tokio::sync::oneshot::channel();
    if portal.send(iptv_core::Command::Shutdown(shutdown)).is_ok() {
        if let Ok(runtime) = tokio::runtime::Runtime::new() {
            let _ = runtime.block_on(reply);
        }
    }
    if let Some(store) = &store {
        store.flush();
    }
    run_result
}

#[cfg(test)]
mod renderer_environment_tests {
    use super::{
        catalog_grid_rows, filter_media_rows, group_search_rows, media_rows, search_coverage_label,
        should_force_software_gl, CatalogRow,
    };

    #[test]
    fn catalog_filter_is_case_insensitive_and_only_filters_loaded_rows() {
        let rows = vec![
            CatalogRow {
                id: "1".into(),
                kind: "movie".into(),
                title: "The Expanse".into(),
                favorite: false,
                watched: false,
            },
            CatalogRow {
                id: "2".into(),
                kind: "movie".into(),
                title: "Arrival".into(),
                favorite: true,
                watched: false,
            },
        ];
        let filtered = filter_media_rows(&rows, "  EXPANSE ");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id.as_str(), "1");
        assert_eq!(filter_media_rows(&rows, "").len(), 2);
    }

    #[test]
    fn catalog_grid_groups_three_posters_per_virtualized_row() {
        let rows = (0..4)
            .map(|index| CatalogRow {
                id: index.to_string(),
                kind: "movie".into(),
                title: format!("Movie {index}"),
                favorite: false,
                watched: false,
            })
            .collect::<Vec<_>>();
        let media = media_rows(&rows);
        let grid = catalog_grid_rows(&media);
        assert_eq!(grid.len(), 2);
        assert!(grid[0].second_visible && grid[0].third_visible);
        assert!(!grid[1].second_visible && !grid[1].third_visible);
        assert_eq!(grid[1].first.id.as_str(), "3");
    }

    #[test]
    fn search_groups_results_by_content_type_without_losing_rows() {
        let rows = ["series", "live", "movie", "live"]
            .iter()
            .enumerate()
            .map(|(index, kind)| CatalogRow {
                id: index.to_string(),
                kind: (*kind).to_owned(),
                title: format!("Result {index}"),
                favorite: false,
                watched: false,
            })
            .collect::<Vec<_>>();
        let (live, movies, series) = group_search_rows(&rows);
        assert_eq!((live.len(), movies.len(), series.len()), (2, 1, 1));
        assert_eq!(live[0].id.as_str(), "1");
        assert_eq!(series[0].id.as_str(), "0");
    }

    #[test]
    fn search_coverage_reports_unknown_partial_and_complete_catalogs() {
        assert!(search_coverage_label(0, 0).contains("unknown"));
        assert!(search_coverage_label(5, 3).contains("3/5"));
        assert!(search_coverage_label(5, 5).contains("All 5"));
    }

    #[test]
    fn software_gl_default_is_wsl_only_and_respects_explicit_setting() {
        assert!(should_force_software_gl(true, false));
        assert!(!should_force_software_gl(true, true));
        assert!(!should_force_software_gl(false, false));
    }

    #[test]
    fn artwork_decode_bounds_size_without_changing_aspect_ratio() {
        use image::{ImageBuffer, ImageFormat, Rgba};
        use std::time::{SystemTime, UNIX_EPOCH};

        let encoded = ImageBuffer::from_pixel(1000, 500, Rgba([30, 60, 90, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(encoded)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("iptv-slint-artwork-{}-{nonce}", std::process::id()));
        std::fs::write(&path, bytes.into_inner()).unwrap();

        let pixels = super::decode_artwork(&path).unwrap();
        let _ = std::fs::remove_file(path);
        assert_eq!((pixels.width(), pixels.height()), (480, 240));
    }
}
