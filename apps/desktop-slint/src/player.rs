use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gst::prelude::*;
use iptv_core::{Command, Episode, PlaybackSession, PortalSender, Selection, Store};
use slint::{ComponentHandle, TimerMode};

use crate::AppWindow;

struct ActiveSession {
    entry: iptv_library::Entry,
    resume_position: Option<u64>,
    portal_session: PlaybackSession,
    history_id: i64,
    played: Duration,
    playing_since: Option<Instant>,
}

pub struct PlayerHandle {
    pipeline: gst::Pipeline,
    active: Rc<RefCell<Option<ActiveSession>>>,
    store: Store,
    portal: PortalSender,
    _checkpoint_timer: slint::Timer,
    _status_timer: slint::Timer,
    generation: Rc<Cell<u64>>,
    last_selection: Rc<RefCell<Option<(String, String)>>>,
}

fn step_live_channel(
    window: slint::Weak<AppWindow>,
    active: Rc<RefCell<Option<ActiveSession>>>,
    store: Store,
    profile: Arc<Mutex<Option<i64>>>,
    generation: Rc<Cell<u64>>,
    direction: i32,
) {
    let Some(profile) = profile.lock().ok().and_then(|value| *value) else {
        return;
    };
    let Some(current) = active
        .borrow()
        .as_ref()
        .filter(|session| session.entry.item.kind == "live")
        .map(|session| session.entry.item.id.clone())
    else {
        return;
    };
    let current_generation = generation.get();
    let _ = slint::spawn_local(async move {
        let result = store
            .run(move |db| db.adjacent_media(profile, "live", &current, None, direction))
            .await;
        if generation.get() != current_generation {
            return;
        }
        if let Some(window) = window.upgrade() {
            match result {
                Ok(Some(item)) => {
                    window.invoke_play_media("live".into(), item.entry.item.id.into())
                }
                Ok(None) => {
                    window.set_playback_status("No adjacent cached channel is available.".into())
                }
                Err(error) => window.set_playback_status(
                    format!("Could not load adjacent channel: {error}").into(),
                ),
            }
        }
    });
}

impl PlayerHandle {
    pub fn install(
        window: &AppWindow,
        pipeline: gst::Pipeline,
        portal: PortalSender,
        store: Store,
        profile: Arc<Mutex<Option<i64>>>,
        mut bus: futures::channel::mpsc::UnboundedReceiver<gst::Message>,
    ) -> Result<Self, String> {
        let weak = window.as_weak();
        let active = Rc::new(RefCell::new(None::<ActiveSession>));
        let generation = Rc::new(Cell::new(0_u64));
        let playback_rate = Rc::new(Cell::new(1.0_f64));
        let user_agent = Arc::new(Mutex::new(String::new()));
        {
            let user_agent = user_agent.clone();
            pipeline.connect_deep_element_added(move |_, _, element| {
                let is_http = element
                    .factory()
                    .is_some_and(|factory| factory.name() == "souphttpsrc");
                if is_http {
                    let agent = user_agent
                        .lock()
                        .map(|agent| agent.clone())
                        .unwrap_or_default();
                    if !agent.is_empty() {
                        element.set_property("user-agent", agent);
                        element.set_property(
                            "extra-headers",
                            gst::Structure::builder("headers")
                                .field("Accept-Encoding", "identity")
                                .build(),
                        );
                    }
                }
            });
        }

        let pipeline_for_bus = pipeline.clone();
        let active_for_bus = active.clone();
        let store_for_bus = store.clone();
        let portal_for_bus = portal.clone();
        let profile_for_bus = profile.clone();
        let generation_for_bus = generation.clone();
        let weak_for_bus = weak.clone();
        slint::spawn_local(async move {
            use futures::StreamExt;
            while let Some(message) = bus.next().await {
                if active_for_bus.borrow().is_none() { continue; }
                match message.view() {
                    gst::MessageView::Buffering(value) => {
                        if let Some(window) = weak_for_bus.upgrade() {
                            window.set_playback_status(
                                format!("Buffering: {}%", value.percent()).into(),
                            );
                        }
                    }
                    gst::MessageView::StateChanged(value)
                        if value.src().is_some_and(|src| *src == pipeline_for_bus) =>
                    {
                        let playing = value.current() == gst::State::Playing;
                        if let Some(current) = active_for_bus.borrow_mut().as_mut() {
                            if playing {
                                current.playing_since.get_or_insert_with(Instant::now);
                            } else if let Some(started) = current.playing_since.take() {
                                current.played += started.elapsed();
                            }
                        }
                        if let Some(window) = weak_for_bus.upgrade() {
                            window.set_playback_playing(playing);
                        }
                    }
                    gst::MessageView::AsyncDone(_)
                        if message.src() == Some(pipeline_for_bus.upcast_ref()) =>
                    {
                        let resume_position = active_for_bus
                            .borrow_mut()
                            .as_mut()
                            .and_then(|session| session.resume_position.take());
                        if let Some(seconds) = resume_position.filter(|seconds| *seconds > 0) {
                            if pipeline_for_bus
                                .seek_simple(
                                    gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                                    gst::ClockTime::from_seconds(seconds),
                                )
                                .is_err()
                            {
                                if let Some(window) = weak_for_bus.upgrade() {
                                    window.set_playback_status(
                                        "Could not resume this stream. Playback started from the beginning.".into(),
                                    );
                                }
                            }
                        }
                    }
                    gst::MessageView::Eos(..) => {
                        let eos_generation = generation_for_bus.get();
                        let next_series = active_for_bus
                            .borrow()
                            .as_ref()
                            .filter(|session| session.entry.item.kind == "episode")
                            .and_then(|session| session.entry.item.parent.clone());
                        finish_current(
                            &pipeline_for_bus,
                            &store_for_bus,
                            &portal_for_bus,
                            &active_for_bus,
                            true,
                        );
                        let mut started_next = false;
                        if let (Some(series), Some(profile)) = (
                            next_series,
                            profile_for_bus.lock().ok().and_then(|value| *value),
                        ) {
                            let preferences = iptv_core::playback::preferences(&store_for_bus, profile)
                                .await.unwrap_or_default();
                            if preferences.autoplay {
                                let series_for_query = series.clone();
                                if let Ok(Some(next)) = store_for_bus
                                    .run(move |db| db.next_episode(profile, &series_for_query))
                                    .await
                                {
                                    if generation_for_bus.get() == eos_generation {
                                        if let Some(window) = weak_for_bus.upgrade() {
                                        window.set_playback_status("Starting the next episode…".into());
                                        window.invoke_play_media("episode".into(), next.entry.item.id.into());
                                        started_next = true;
                                        }
                                    }
                                }
                            }
                        }
                        if !started_next && generation_for_bus.get() == eos_generation {
                            if let Some(window) = weak_for_bus.upgrade() {
                                window.set_playback_status("Playback ended.".into());
                                window.set_playback_playing(false);
                            }
                        }
                    }
                    gst::MessageView::Error(error) => {
                        let message = error.error().to_string();
                        eprintln!("GStreamer playback error: {message}; debug: {:?}", error.debug());
                        finish_current(
                            &pipeline_for_bus,
                            &store_for_bus,
                            &portal_for_bus,
                            &active_for_bus,
                            false,
                        );
                        stop_and_flush(&pipeline_for_bus);
                        if let Some(window) = weak_for_bus.upgrade() {
                            window.set_video_frame(slint::Image::default());
                            window
                                .set_playback_status(format!("Playback failed: {message}").into());
                            window.set_playback_playing(false);
                        }
                    }
                    _ => {}
                }
            }
        })
        .map_err(|error| format!("Could not start GStreamer message handler: {error}"))?;

        let play_pipeline = pipeline.clone();
        let play_portal = portal.clone();
        let play_store = store.clone();
        let play_profile = profile.clone();
        let play_active = active.clone();
        let play_generation = generation.clone();
        let play_user_agent = user_agent.clone();
        let play_rate = playback_rate.clone();
        let play_weak = weak.clone();
        let last_selection = Rc::new(RefCell::new(None::<(String, String)>));
        let last_selection_for_play = last_selection.clone();
        window.on_play_media(move |kind, id| {
            let kind = kind.to_string();
            let id = id.to_string();
            if !matches!(kind.as_str(), "live" | "movie" | "episode") {
                if let Some(window) = play_weak.upgrade() {
                    window
                        .set_playback_status("Choose a channel, movie, or episode to play.".into());
                }
                return;
            }
            let Some(profile) = play_profile.lock().ok().and_then(|value| *value) else {
                if let Some(window) = play_weak.upgrade() {
                    window.set_playback_status("Connect to a portal before playback.".into());
                }
                return;
            };
            *last_selection_for_play.borrow_mut() = Some((kind.clone(), id.clone()));
            let current_generation = play_generation.get().wrapping_add(1);
            play_generation.set(current_generation);
            finish_current(
                &play_pipeline,
                &play_store,
                &play_portal,
                &play_active,
                false,
            );
            stop_and_flush(&play_pipeline);
            if let Some(window) = play_weak.upgrade() {
                if kind == "live" {
                    if window.get_active_screen() != "Live TV" {
                        window.invoke_navigate("Live TV".into());
                    }
                    window.set_live_player_expanded(true);
                    window.set_playback_kind("live".into());
                    if window.get_selected_channel_id().as_str() != id.as_str() {
                        window.invoke_select_live_channel(id.clone().into());
                    }
                } else {
                    window.set_active_screen("Player".into());
                    window.set_playback_kind(kind.clone().into());
                    window.invoke_select_live_channel("".into());
                }
                window.set_video_frame(slint::Image::default());
                window.set_track_selector_open(false);
                window.set_playback_title("Opening stream…".into());
                window.set_playback_status("Resolving portal stream…".into());
                window.set_playback_playing(false);
            }

            let store = play_store.clone();
            let portal = play_portal.clone();
            let pipeline = play_pipeline.clone();
            let active = play_active.clone();
            let generation = play_generation.clone();
            let user_agent = play_user_agent.clone();
            let playback_rate = play_rate.clone();
            let weak = play_weak.clone();
            let _ = slint::spawn_local(async move {
                let lookup_kind = kind.clone();
                let lookup_id = id.clone();
                let lookup_result = store
                    .run(move |db| {
                        if lookup_kind == "episode" {
                            let [series, season, episode]: [String; 3] =
                                serde_json::from_str(&lookup_id)
                                    .map_err(|_| "Invalid episode identity".to_string())?;
                            let status = db
                                .series_status(profile, &series)
                                .map_err(|error| error.to_string())?;
                            let state = status
                                .episodes
                                .into_iter()
                                .find(|state| {
                                    state.episode.season == season && state.episode.id == episode
                                })
                                .ok_or_else(|| {
                                    "Episode is not in the cached series catalog".to_string()
                                })?;
                            let series_title = db
                                .entry(profile, "series", &series)
                                .ok()
                                .flatten()
                                .map(|entry| entry.item.title)
                                .unwrap_or_default();
                            let title = if series_title.is_empty() {
                                state.episode.title.clone()
                            } else {
                                format!("{series_title} · {}", state.episode.title)
                            };
                            Ok(Some(iptv_library::Entry {
                                item: iptv_library::Item {
                                    id: state.episode.watch_id,
                                    kind: "episode".into(),
                                    parent: Some(series),
                                    title,
                                    raw: "{}".into(),
                                    added: None,
                                },
                                favorite: state.favorite,
                                watched: state.watched,
                                position: state.position,
                            }))
                        } else {
                            db.entry(profile, &lookup_kind, &lookup_id)
                                .map_err(|error| error.to_string())
                        }
                    })
                    .await;
                if generation.get() != current_generation { return; }
                let entry = match lookup_result {
                    Ok(Some(entry)) => entry,
                    Ok(None) => {
                        if let Some(window) = weak.upgrade() {
                            window.set_playback_status(
                                "This title is not in the visible cached catalog.".into(),
                            );
                        }
                        return;
                    }
                    Err(error) => {
                        if let Some(window) = weak.upgrade() {
                            window.set_playback_status(
                                format!("Could not load title: {error}").into(),
                            );
                        }
                        return;
                    }
                };
                if generation.get() != current_generation {
                    return;
                }
                if let Some(window) = weak.upgrade() {
                    window.set_playback_title(entry.item.title.clone().into());
                }
                let episode = if entry.item.kind == "episode" {
                    let identity: [String; 3] = match serde_json::from_str(&entry.item.id) {
                        Ok(identity) => identity,
                        Err(_) => {
                            if let Some(window) = weak.upgrade() {
                                window.set_playback_status("Invalid episode identity.".into());
                            }
                            return;
                        }
                    };
                    Some(Episode {
                        movie: identity[0].clone(),
                        season: identity[1].clone(),
                        id: identity[2].clone(),
                        number: None,
                    })
                } else {
                    None
                };
                let selection = Selection {
                    entry: entry.clone(),
                    episode,
                };
                let (reply, result) = tokio::sync::oneshot::channel();
                if portal
                    .send(Command::Play(profile, selection, reply))
                    .is_err()
                {
                    if let Some(window) = weak.upgrade() {
                        window.set_playback_status("Portal worker is unavailable.".into());
                    }
                    return;
                }
                let (session, accept) = match result.await {
                    Ok(Ok(resolved)) => resolved,
                    Ok(Err(error)) => {
                        if generation.get() != current_generation {
                            return;
                        }
                        if let Some(window) = weak.upgrade() {
                            window.set_playback_status(
                                format!("Could not resolve stream: {error}").into(),
                            );
                        }
                        return;
                    }
                    Err(_) => {
                        if generation.get() != current_generation {
                            return;
                        }
                        if let Some(window) = weak.upgrade() {
                            window.set_playback_status("Stream request was cancelled.".into());
                        }
                        return;
                    }
                };
                if generation.get() != current_generation {
                    drop(accept);
                    return;
                }
                let history_profile = profile;
                let history_kind = entry.item.kind.clone();
                let history_id = entry.item.id.clone();
                let history_title = entry.item.title.clone();
                let history = store
                    .run(move |db| {
                        db.begin_session(
                            history_profile,
                            &history_kind,
                            &history_id,
                            &history_title,
                        )
                        .map_err(|error| error.to_string())
                    })
                    .await;
                let history_id = match history {
                    Ok(history_id) => history_id,
                    Err(error) => {
                        drop(accept);
                        if generation.get() != current_generation {
                            return;
                        }
                        if let Some(window) = weak.upgrade() {
                            window.set_playback_status(
                                format!("Could not start playback history: {error}").into(),
                            );
                        }
                        return;
                    }
                };
                if generation.get() != current_generation {
                    let _ = store.post(move |db| {
                        let _ = db.checkpoint_session(history_id, 0, 0, 0, false, true);
                    });
                    drop(accept);
                    return;
                }
                if accept.send(()).is_err() {
                    let _ = store.post(move |db| {
                        let _ = db.checkpoint_session(history_id, 0, 0, 0, false, true);
                    });
                    return;
                }
                let playback = session.playback();
                if let Ok(mut agent) = user_agent.lock() {
                    *agent = playback.media_user_agent.clone();
                }
                let preferences = iptv_core::playback::preferences(&store, profile)
                    .await
                    .unwrap_or_default();
                if generation.get() != current_generation {
                    let _ = store.post(move |db| {
                        let _ = db.checkpoint_session(history_id, 0, 0, 0, false, true);
                    });
                    let _ = portal.send(Command::Finish(session, None));
                    return;
                }
                stop_and_flush(&pipeline);
                pipeline.set_property("uri", playback.url.as_str());
                pipeline.set_property("volume", preferences.volume);
                pipeline.set_property("mute", preferences.muted);
                playback_rate.set(1.0);
                if let Err(error) = pipeline.set_state(gst::State::Playing) {
                    let failed_history = history_id;
                    let _ = store.post(move |db| {
                        let _ = db.checkpoint_session(failed_history, 0, 0, 0, false, true);
                    });
                    let _ = portal.send(Command::Finish(session, None));
                    if let Some(window) = weak.upgrade() {
                        window
                            .set_playback_status(format!("Could not start player: {error}").into());
                    }
                    return;
                }
                *active.borrow_mut() = Some(ActiveSession {
                    entry: entry.clone(),
                    resume_position: (!entry.watched && entry.item.kind != "live")
                        .then_some(entry.position.max(0) as u64),
                    portal_session: session,
                    history_id,
                    played: Duration::ZERO,
                    playing_since: Some(Instant::now()),
                });
                if let Some(window) = weak.upgrade() {
                    window.set_playback_title(entry.item.title.into());
                    window.set_playback_status("Opening video…".into());
                    window.set_playback_volume(preferences.volume as f32);
                    window.set_playback_muted(preferences.muted);
                    window.set_playback_rate(1.0);
                    window.set_playback_aspect(
                        match preferences.aspect {
                            iptv_core::playback::Aspect::Stretch => "stretch",
                            iptv_core::playback::Aspect::Fill => "fill",
                            iptv_core::playback::Aspect::Fit => "fit",
                        }
                        .into(),
                    );
                }
            });
        });

        let retry_selection = last_selection.clone();
        let retry_window = weak.clone();
        window.on_retry_playback(move || {
            let Some((kind, id)) = retry_selection.borrow().clone() else {
                return;
            };
            if let Some(window) = retry_window.upgrade() {
                window.invoke_play_media(kind.into(), id.into());
            }
        });

        let toggle_pipeline = pipeline.clone();
        let toggle_weak = weak.clone();
        let toggle_active = active.clone();
        window.on_toggle_playback(move || {
            if toggle_active.borrow().is_none() {
                if let Some(window) = toggle_weak.upgrade() {
                    window.invoke_retry_playback();
                }
                return;
            }
            let state = toggle_pipeline.state(gst::ClockTime::ZERO).1;
            let next = if state == gst::State::Playing {
                gst::State::Paused
            } else {
                gst::State::Playing
            };
            if let Err(error) = toggle_pipeline.set_state(next) {
                if let Some(window) = toggle_weak.upgrade() {
                    window.set_playback_status(
                        format!("Could not change playback state: {error}").into(),
                    );
                }
            }
        });

        let fullscreen = Rc::new(Cell::new(false));
        let fullscreen_state = fullscreen.clone();
        let fullscreen_window = weak.clone();
        window.on_toggle_fullscreen(move || {
            let enabled = !fullscreen_state.get();
            fullscreen_state.set(enabled);
            if let Some(window) = fullscreen_window.upgrade() {
                window.window().set_fullscreen(enabled);
                window.set_fullscreen_active(enabled);
            }
        });

        let stop_pipeline = pipeline.clone();
        let stop_store = store.clone();
        let stop_portal = portal.clone();
        let stop_active = active.clone();
        let stop_weak = weak.clone();
        let stop_generation = generation.clone();
        window.on_stop_playback(move || {
            stop_generation.set(stop_generation.get().wrapping_add(1));
            finish_current(
                &stop_pipeline,
                &stop_store,
                &stop_portal,
                &stop_active,
                false,
            );
            stop_and_flush(&stop_pipeline);
            if let Some(window) = stop_weak.upgrade() {
                window.set_playback_playing(false);
                window.set_video_frame(slint::Image::default());
                window.set_playback_status("Playback stopped.".into());
            }
        });

        let previous_active = active.clone();
        let previous_store = store.clone();
        let previous_profile = profile.clone();
        let previous_generation = generation.clone();
        let previous_window = weak.clone();
        window.on_previous_channel(move || {
            step_live_channel(
                previous_window.clone(),
                previous_active.clone(),
                previous_store.clone(),
                previous_profile.clone(),
                previous_generation.clone(),
                -1,
            );
        });

        let next_active = active.clone();
        let next_store = store.clone();
        let next_profile = profile.clone();
        let next_generation = generation.clone();
        let next_window = weak.clone();
        window.on_next_channel(move || {
            step_live_channel(
                next_window.clone(),
                next_active.clone(),
                next_store.clone(),
                next_profile.clone(),
                next_generation.clone(),
                1,
            );
        });

        let seek_pipeline = pipeline.clone();
        let seek_active = active.clone();
        let seek_weak = weak.clone();
        let seek_rate = playback_rate.clone();
        window.on_seek_playback(move |position| {
            if seek_active
                .borrow()
                .as_ref()
                .is_some_and(|session| session.entry.item.kind == "live")
            {
                if let Some(window) = seek_weak.upgrade() {
                    window.set_playback_status("Live streams cannot be seeked.".into());
                }
                return;
            }
            let mut query = gst::query::Seeking::new(gst::Format::Time);
            if !seek_pipeline.query(&mut query) || !query.result().0 {
                if let Some(window) = seek_weak.upgrade() {
                    window.set_playback_status("This stream is not seekable.".into());
                }
                return;
            }
            let seconds = position.max(0.0) as u64;
            if seek_pipeline
                .seek(
                    seek_rate.get(),
                    gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                    gst::SeekType::Set,
                    gst::ClockTime::from_seconds(seconds),
                    gst::SeekType::None,
                    gst::ClockTime::NONE,
                )
                .is_err()
            {
                if let Some(window) = seek_weak.upgrade() {
                    window.set_playback_status("The stream rejected the seek request.".into());
                }
            }
        });

        let skip_pipeline = pipeline.clone();
        let skip_active = active.clone();
        let skip_weak = weak.clone();
        let skip_rate = playback_rate.clone();
        window.on_skip_playback(move |delta| {
            if skip_active
                .borrow()
                .as_ref()
                .is_none_or(|session| session.entry.item.kind == "live")
            {
                return;
            }
            let position = skip_pipeline
                .query_position::<gst::ClockTime>()
                .map_or(0, |time| time.seconds());
            let duration = skip_pipeline
                .query_duration::<gst::ClockTime>()
                .map(|time| time.seconds());
            let target = iptv_core::playback::skip_target(position, duration, delta as i64);
            if skip_pipeline
                .seek(
                    skip_rate.get(),
                    gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                    gst::SeekType::Set,
                    gst::ClockTime::from_seconds(target),
                    gst::SeekType::None,
                    gst::ClockTime::NONE,
                )
                .is_err()
            {
                if let Some(window) = skip_weak.upgrade() {
                    window.set_playback_status("The stream rejected the skip request.".into());
                }
            }
        });

        let rate_pipeline = pipeline.clone();
        let rate_active = active.clone();
        let rate_state = playback_rate.clone();
        let rate_window = weak.clone();
        window.on_change_playback_rate(move |increase| {
            if rate_active
                .borrow()
                .as_ref()
                .is_none_or(|session| session.entry.item.kind == "live")
            {
                return;
            }
            let current = rate_state.get();
            let rates = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
            let next = if increase {
                rates
                    .iter()
                    .copied()
                    .find(|rate| *rate > current + 0.001)
                    .unwrap_or(current)
            } else {
                rates
                    .iter()
                    .copied()
                    .rev()
                    .find(|rate| *rate < current - 0.001)
                    .unwrap_or(current)
            };
            if next == current {
                return;
            }
            let position = rate_pipeline
                .query_position::<gst::ClockTime>()
                .map_or(0, |time| time.seconds());
            match iptv_core::playback::validate_rate(next).and_then(|rate| {
                rate_pipeline
                    .seek(
                        rate,
                        gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                        gst::SeekType::Set,
                        gst::ClockTime::from_seconds(position),
                        gst::SeekType::None,
                        gst::ClockTime::NONE,
                    )
                    .map(|_| rate)
                    .map_err(|_| "The stream rejected the speed change.".to_owned())
            }) {
                Ok(rate) => {
                    rate_state.set(rate);
                    if let Some(window) = rate_window.upgrade() {
                        window.set_playback_rate(rate as f32);
                    }
                }
                Err(error) => {
                    if let Some(window) = rate_window.upgrade() {
                        window.set_playback_status(error.into());
                    }
                }
            }
        });

        let aspect_store = store.clone();
        let aspect_profile = profile.clone();
        let aspect_window = weak.clone();
        window.on_set_playback_aspect(move |aspect| {
            let aspect = aspect.to_string();
            if !["fit", "stretch", "fill"].contains(&aspect.as_str()) {
                return;
            }
            if let Some(profile) = aspect_profile.lock().ok().and_then(|value| *value) {
                let saved = aspect.clone();
                let _ = aspect_store.post(move |db| {
                    let _ = db.set_preference(profile, "aspect", &saved);
                });
            }
            if let Some(window) = aspect_window.upgrade() {
                window.set_playback_aspect(aspect.into());
            }
        });

        let tracks_pipeline = pipeline.clone();
        let tracks_weak = weak.clone();
        window.on_show_playback_tracks(move |kind| {
            let kind = kind.to_string();
            if kind != "audio" && kind != "subtitle" {
                return;
            }
            let (count_property, tag_signal, selected_property) = if kind == "audio" {
                ("n-audio", "get-audio-tags", "current-audio")
            } else {
                ("n-text", "get-text-tags", "current-text")
            };
            let mut rows = Vec::new();
            if tracks_pipeline.find_property(count_property).is_some() {
                let selected = if kind == "subtitle" {
                    let flags = tracks_pipeline.property_value("flags");
                    gst::glib::FlagsClass::with_type(flags.type_())
                        .and_then(|class| class.is_set_by_nick(&flags, "text").then_some(()))
                        .and_then(|_| {
                            tracks_pipeline
                                .find_property(selected_property)
                                .map(|_| tracks_pipeline.property::<i32>(selected_property))
                        })
                } else if tracks_pipeline.find_property(selected_property).is_some() {
                    Some(tracks_pipeline.property::<i32>(selected_property))
                } else {
                    None
                };
                if kind == "subtitle" {
                    rows.push(crate::TrackRow {
                        index: -1,
                        label: "Off".into(),
                        selected: selected.is_none(),
                    });
                }
                for index in 0..tracks_pipeline.property::<i32>(count_property).max(0) {
                    let tags =
                        tracks_pipeline.emit_by_name::<Option<gst::TagList>>(tag_signal, &[&index]);
                    let label = tags
                        .as_ref()
                        .and_then(|tags| tags.get::<gst::tags::LanguageCode>())
                        .map(|language| language.get().to_owned())
                        .unwrap_or_else(|| format!("Track {}", index + 1));
                    rows.push(crate::TrackRow {
                        index,
                        label: label.into(),
                        selected: selected == Some(index),
                    });
                }
            }
            if let Some(window) = tracks_weak.upgrade() {
                window.set_track_selector_kind(kind.into());
                window.set_playback_tracks(rows.as_slice().into());
                window.set_track_selector_open(true);
            }
        });

        let select_pipeline = pipeline.clone();
        let select_weak = weak.clone();
        window.on_select_playback_track(move |kind, index| {
            let kind = kind.to_string();
            let result = if kind == "audio" {
                if index < 0 || select_pipeline.find_property("current-audio").is_none() {
                    Err("Audio track selection is unavailable.".to_owned())
                } else {
                    select_pipeline.set_property("current-audio", index);
                    Ok(())
                }
            } else if kind == "subtitle" {
                if select_pipeline.find_property("current-text").is_none()
                    || select_pipeline.find_property("flags").is_none()
                {
                    Err("Subtitle selection is unavailable.".to_owned())
                } else if index >= 0 && select_pipeline.property::<i32>("n-text") <= index {
                    Err("Subtitle track is no longer available.".to_owned())
                } else {
                    let flags = select_pipeline.property_value("flags");
                    match gst::glib::FlagsClass::with_type(flags.type_()) {
                        Some(class) => {
                            let updated = if index >= 0 {
                                class.set_by_nick(flags, "text")
                            } else {
                                class.unset_by_nick(flags, "text")
                            };
                            match updated {
                                Ok(updated) => {
                                    if index >= 0 {
                                        select_pipeline.set_property("current-text", index);
                                    }
                                    select_pipeline.set_property_from_value("flags", &updated);
                                    Ok(())
                                }
                                Err(_) => Err("Could not change subtitle visibility.".to_owned()),
                            }
                        }
                        None => Err("Subtitle selection is unavailable.".to_owned()),
                    }
                }
            } else {
                Err("Unknown playback track type.".to_owned())
            };
            if let Some(window) = select_weak.upgrade() {
                match result {
                    Ok(()) => {
                        window.set_track_selector_open(false);
                        window.set_playback_status(if kind == "subtitle" && index < 0 {
                            "Subtitles disabled.".into()
                        } else {
                            "Playback track changed.".into()
                        });
                    }
                    Err(error) => window.set_playback_status(error.into()),
                }
            }
        });

        let volume_pipeline = pipeline.clone();
        window.on_set_playback_volume(move |volume| {
            volume_pipeline.set_property("volume", f64::from(volume.clamp(0.0, 1.0)));
        });

        let volume_store = store.clone();
        let volume_profile = profile.clone();
        window.on_save_playback_volume(move |volume| {
            let volume = f64::from(volume.clamp(0.0, 1.0));
            if let Some(profile) = volume_profile.lock().ok().and_then(|value| *value) {
                let _ = volume_store.post(move |db| {
                    let _ = db.set_preference(profile, "volume", &volume.to_string());
                });
            }
        });

        let mute_pipeline = pipeline.clone();
        let mute_store = store.clone();
        let mute_profile = profile;
        let mute_weak = weak.clone();
        window.on_toggle_playback_mute(move || {
            let muted = !mute_pipeline.property::<bool>("mute");
            mute_pipeline.set_property("mute", muted);
            if let Some(profile) = mute_profile.lock().ok().and_then(|value| *value) {
                let _ = mute_store.post(move |db| {
                    let _ =
                        db.set_preference(profile, "muted", if muted { "true" } else { "false" });
                });
            }
            if let Some(window) = mute_weak.upgrade() {
                window.set_playback_muted(muted);
            }
        });

        let status_pipeline = pipeline.clone();
        let status_active = active.clone();
        let status_weak = weak.clone();
        let status_timer = slint::Timer::default();
        status_timer.start(TimerMode::Repeated, Duration::from_millis(500), move || {
            let Some(window) = status_weak.upgrade() else {
                return;
            };
            let session = status_active.borrow();
            let is_live = session
                .as_ref()
                .is_some_and(|session| session.entry.item.kind == "live");
            let position = status_pipeline
                .query_position::<gst::ClockTime>()
                .map_or(0.0, |time| time.seconds() as f32);
            let duration = status_pipeline
                .query_duration::<gst::ClockTime>()
                .map_or(0.0, |time| time.seconds() as f32);
            let mut query = gst::query::Seeking::new(gst::Format::Time);
            let seekable = !is_live
                && session.is_some()
                && status_pipeline.query(&mut query)
                && query.result().0;
            if !window.get_playback_scrubbing() {
                window.set_playback_position(position);
            }
            window.set_playback_duration(duration);
            window.set_playback_seekable(seekable);
            window.set_playback_volume(
                status_pipeline.property::<f64>("volume").clamp(0.0, 1.0) as f32
            );
            window.set_playback_muted(status_pipeline.property::<bool>("mute"));
        });

        let checkpoint_pipeline = pipeline.clone();
        let checkpoint_active = active.clone();
        let checkpoint_store = store.clone();
        let timer = slint::Timer::default();
        timer.start(TimerMode::Repeated, Duration::from_secs(10), move || {
            if let Some(active) = checkpoint_active.borrow_mut().as_mut() {
                checkpoint(active, &checkpoint_pipeline, &checkpoint_store, false, false);
            }
        });

        Ok(Self {
            pipeline,
            active,
            store,
            portal,
            _checkpoint_timer: timer,
            _status_timer: status_timer,
            generation,
            last_selection,
        })
    }

    pub fn shutdown(&self) {
        self.stop();
    }

    pub fn stop_for_profile_change(&self) {
        self.stop();
        self.last_selection.borrow_mut().take();
    }

    pub fn stop(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        finish_current(
            &self.pipeline,
            &self.store,
            &self.portal,
            &self.active,
            false,
        );
        stop_and_flush(&self.pipeline);
    }
}

fn stop_and_flush(pipeline: &gst::Pipeline) {
    let bus = pipeline.bus();
    if let Some(bus) = &bus {
        bus.set_flushing(true);
    }
    let _ = pipeline.set_state(gst::State::Null);
    if let Some(bus) = bus {
        bus.set_flushing(false);
    }
}

fn checkpoint(
    active: &mut ActiveSession,
    pipeline: &gst::Pipeline,
    store: &Store,
    finished: bool,
    ended: bool,
) -> Option<u64> {
    let position = pipeline
        .query_position::<gst::ClockTime>()
        .map(|time| time.seconds());
    let duration = pipeline
        .query_duration::<gst::ClockTime>()
        .map_or(0, |time| time.seconds());
    let played = active.played
        + active
            .playing_since
            .map_or(Duration::ZERO, |since| since.elapsed());
    let position = position.unwrap_or(active.entry.position.max(0) as u64);
    let history_id = active.history_id;
    let _ = store.post(move |db| {
        if let Err(error) = db.checkpoint_session(
            history_id,
            position as i64,
            duration as i64,
            played.as_secs() as i64,
            finished,
            ended,
        ) {
            eprintln!("Could not save playback history: {error}");
        }
    });
    Some(position)
}

fn finish_current(
    pipeline: &gst::Pipeline,
    store: &Store,
    portal: &PortalSender,
    active: &Rc<RefCell<Option<ActiveSession>>>,
    finished: bool,
) {
    let Some(mut session) = active.borrow_mut().take() else {
        return;
    };
    if let Some(started) = session.playing_since.take() {
        session.played += started.elapsed();
    }
    let position = checkpoint(&mut session, pipeline, store, finished, true);
    let portal_position = if finished || session.entry.item.kind == "live" {
        None
    } else {
        position
    };
    let _ = portal.send(Command::Finish(session.portal_session, portal_position));
}
