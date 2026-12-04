use crate::{Command, PortalSender, Store};
use gst::prelude::*;
use gtk::glib;
use iptv_providers::stalker::Playback;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

pub use iptv_core::{Episode, Selection};

struct Session {
    profile: i64,
    selection: Selection,
    link: Playback,
    started: Instant,
    history_id: std::sync::Arc<std::sync::atomic::AtomicI64>,
    played: Duration,
    playing_since: Option<Instant>,
    retried: bool,
    resume: Option<gst::ClockTime>,
}

pub struct Player {
    pipeline: RefCell<Option<gst::Element>>,
    picture: gtk::Picture,
    info: gtk::Label,
    portal: PortalSender,
    store: Store,
    active: RefCell<Option<Session>>,
    pending: RefCell<Option<glib::JoinHandle<()>>>,
    paused: Cell<bool>,
    buffering: Cell<bool>,
    bus: RefCell<Option<gst::bus::BusWatchGuard>>,
    timer: RefCell<Option<glib::SourceId>>,
}

impl Player {
    pub fn new(
        picture: &gtk::Picture,
        info: &gtk::Label,
        portal: PortalSender,
        store: Store,
    ) -> Option<Rc<Self>> {
        let factory = playback_factory();
        if gst::ElementFactory::find(factory).is_none() {
            info.set_text("GStreamer playback plugin is missing.");
            return None;
        }
        if gst::ElementFactory::find("gtk4paintablesink").is_none() {
            info.set_text("Install the GStreamer gtk4paintablesink plugin.");
            return None;
        }

        let player = Rc::new(Self {
            pipeline: RefCell::default(),
            picture: picture.clone(),
            info: info.clone(),
            portal,
            store,
            active: RefCell::default(),
            pending: RefCell::default(),
            paused: Cell::default(),
            buffering: Cell::default(),
            bus: RefCell::default(),
            timer: RefCell::default(),
        });
        let weak = Rc::downgrade(&player);
        player.timer.replace(Some(glib::timeout_add_local(
            Duration::from_secs(10),
            move || {
                if let Some(player) = weak.upgrade() {
                    player.checkpoint(false, false);
                }
                glib::ControlFlow::Continue
            },
        )));
        Some(player)
    }

    pub fn play(self: &Rc<Self>, profile: i64, selection: Selection) {
        self.stop();
        self.resolve(profile, selection, false);
    }

    fn resolve(self: &Rc<Self>, profile: i64, mut selection: Selection, retried: bool) {
        let title = &selection.entry.item.title;
        if retried {
            self.info.set_text(&format!("Reconnecting to {title}…"));
        } else {
            self.info.set_text(&format!("Opening {title}…"));
        }
        let weak = Rc::downgrade(self);
        let store = self.store.clone();
        let portal = self.portal.clone();
        let task = glib::MainContext::default().spawn_local(async move {
            if !selection.is_live() {
                let id = selection.entry.item.id.clone();
                let kind=selection.entry.item.kind.clone();
                if let Ok(Some((position, watched))) = store
                    .run(move |db| db.watch_state(profile, &kind, &id))
                    .await
                {
                    selection.entry.position = position;
                    selection.entry.watched = watched;
                }
            }

            let (reply, response) = oneshot::channel();
            let result = if portal.send(Command::Play(selection.clone(), reply)).is_ok() {
                response
                    .await
                    .unwrap_or_else(|_| Err("The portal worker is unavailable.".into()))
            } else {
                Err("The portal worker is unavailable.".into())
            };
            let Some(player) = weak.upgrade() else {
                if let Ok(link) = result {
                    let _ = portal.send(Command::Finish(link, None));
                }
                return;
            };
            player.pending.take();
            match result {
                Ok(link) => player.start(profile, selection, link, retried),
                Err(error) => player.info.set_text(&format!(
                    "Could not open {}: {error}",
                    selection.entry.item.title
                )),
            }
        });
        self.pending.replace(Some(task));
    }

    fn create_pipeline(self: &Rc<Self>) -> Result<gst::Element, String> {
        let pipeline = gst::ElementFactory::make(playback_factory()).build()
            .map_err(|_| "Could not create GStreamer player.")?;
        let sink = gst::ElementFactory::make("gtk4paintablesink").build()
            .map_err(|_| "Could not create video sink.")?;
        pipeline.set_property("video-sink", &sink);
        if let Some(audio) = wslg_audio_fallback() {
            pipeline.set_property("audio-sink", &audio);
        }
        pipeline.downcast_ref::<gst::Bin>().ok_or("Invalid playback element")?
            .connect_deep_element_added(|_, _, element| configure_http(element));
        let weak = Rc::downgrade(self);
        let guard = pipeline.bus().ok_or("Missing playback bus")?
            .add_watch_local(move |_, message| {
                if let Some(player) = weak.upgrade() {
                    player.on_message(message);
                }
                glib::ControlFlow::Continue
            }).map_err(|_| "Could not watch playback bus")?;
        self.bus.replace(Some(guard));
        self.picture.set_paintable(Some(&sink.property::<gtk::gdk::Paintable>("paintable")));
        Ok(pipeline)
    }

    fn start(self: &Rc<Self>, profile: i64, selection: Selection, link: Playback, retried: bool) {
        self.buffering.set(false);
        self.paused.set(false);
        let pipeline = match self.create_pipeline() {
            Ok(pipeline) => pipeline,
            Err(error) => {
                self.info.set_text(&error);
                let _ = self.portal.send(Command::Finish(link, None));
                return;
            }
        };
        pipeline.set_property("uri", link.url.as_str());
        self.pipeline.replace(Some(pipeline.clone()));
        let entry = &selection.entry;
        let resume = (!selection.is_live() && entry.position > 0 && !entry.watched)
            .then(|| gst::ClockTime::from_seconds(entry.position as u64));
        self.info.set_text(&entry.item.title);
        let history_id=std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        // Allocate a session lazily on the GTK thread via the serialized DB worker.
        let history=history_id.clone();
        let store=self.store.clone();
        let (kind,id,title)=(entry.item.kind.clone(),entry.item.id.clone(),entry.item.title.clone());
        let _=store.post(move |db| {
            if let Ok(id)=db.begin_session(profile,&kind,&id,&title){history.store(id,std::sync::atomic::Ordering::Relaxed);}
        });
        self.active.replace(Some(Session {
            profile,
            selection,
            link,
            started: Instant::now(),
            history_id,
            played: Duration::ZERO,
            playing_since: None,
            retried,
            resume,
        }));
        if pipeline.set_state(gst::State::Playing).is_err() {
            self.failed("GStreamer could not start the stream.");
        }
    }

    pub fn toggle_pause(&self) {
        if self.active.borrow().is_none() {
            return;
        }
        self.paused.set(!self.paused.get());
        self.update_state();
    }

    fn update_state(&self) {
        let state = if self.paused.get() || self.buffering.get() {
            gst::State::Paused
        } else {
            gst::State::Playing
        };
        if let Some(pipeline) = self.pipeline.borrow().as_ref() {
            let _ = pipeline.set_state(state);
        }
    }

    fn on_message(self: &Rc<Self>, message: &gst::Message) {
        let Some(is_live) = self
            .active
            .borrow()
            .as_ref()
            .map(|session| session.selection.is_live())
        else {
            return;
        };
        let Some(pipeline) = self.pipeline.borrow().clone() else { return; };
        match message.view() {
            gst::MessageView::StateChanged(change) if message.src() == Some(pipeline.upcast_ref()) => {
                if let Some(session)=self.active.borrow_mut().as_mut(){
                    let now=Instant::now();
                    if let Some(start)=session.playing_since.take(){session.played+=now.duration_since(start);}
                    if change.current()==gst::State::Playing{session.playing_since=Some(now);}
                }
            }
            gst::MessageView::Buffering(buffering) => {
                if buffering.buffering_stats().0 == gst::BufferingMode::Live {
                    return;
                }
                let buffering = buffering.percent() < 100;
                if self.buffering.replace(buffering) != buffering {
                    self.update_state();
                }
            }
            gst::MessageView::AsyncDone(_) if message.src() == Some(pipeline.upcast_ref()) => {
                let resume = self
                    .active
                    .borrow_mut()
                    .as_mut()
                    .and_then(|session| session.resume.take());
                if let Some(position) = resume {
                    let _ = pipeline
                        .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, position);
                }
            }
            gst::MessageView::Eos(_) if is_live => {
                self.failed("The live stream ended.");
            }
            gst::MessageView::Eos(_) => {
                self.end(true);
                self.info.set_text("Playback finished.");
            }
            gst::MessageView::Error(error) => {
                // GStreamer error strings can include the signed media URL.
                let error = error.error();
                let reason = if let Some(kind) = error.kind::<gst::ResourceError>() {
                    format!("Stream resource error ({kind:?}).")
                } else if let Some(kind) = error.kind::<gst::StreamError>() {
                    format!("Stream error ({kind:?}).")
                } else if let Some(kind) = error.kind::<gst::CoreError>() {
                    format!("Player error ({kind:?}).")
                } else {
                    "GStreamer could not play the stream.".into()
                };
                self.failed(&reason);
            }
            _ => {}
        }
    }

    fn failed(self: &Rc<Self>, reason: &str) {
        let retry = self
            .active
            .borrow()
            .as_ref()
            .filter(|session| {
                session.selection.is_live()
                    && !session.retried
                    && session.started.elapsed() < Duration::from_secs(15)
            })
            .map(|session| (session.profile, session.selection.clone()));
        self.end(false);
        if let Some((profile, selection)) = retry {
            self.resolve(profile, selection, true);
        } else {
            self.info.set_text(reason);
        }
    }

    fn checkpoint(&self, finished: bool, end: bool) -> Option<u64> {
        let active=self.active.borrow();
        let session=active.as_ref()?;
        let pipeline=self.pipeline.borrow().clone()?;
        let position=pipeline.query_position::<gst::ClockTime>().map(|t|t.seconds());
        let duration=pipeline.query_duration::<gst::ClockTime>().map_or(0,|t|t.seconds());
        let played=session.played+session.playing_since.map_or(Duration::ZERO,|t|t.elapsed());
        {
            let history=session.history_id.clone();
            // Preserve a saved position if a resumed stream fails before seeking.
            let position=if session.resume.is_some(){session.selection.entry.position.max(0) as u64}else{position.unwrap_or(session.selection.entry.position.max(0) as u64)};
            let _=self.store.post(move |db|{
                let history_id=history.load(std::sync::atomic::Ordering::Relaxed);
                if history_id==0{return;}
                if let Err(error)=db.checkpoint_session(history_id,position as i64,duration as i64,played.as_secs() as i64,finished,end){
                    eprintln!("Could not save playback history: {error}");
                }
            });
        }
        position
    }

    fn end(&self, finished: bool) {
        let position = self.checkpoint(finished, true);
        // Retire the bus before teardown: no old buffering/EOS messages may
        // change the state of a subsequent playback pipeline.
        self.bus.take();
        if let Some(pipeline) = self.pipeline.take() {
            if let Some(bus) = pipeline.bus() { bus.set_flushing(true); }
            let _ = pipeline.set_state(gst::State::Null);
        }
        self.picture.set_paintable(None::<&gtk::gdk::Paintable>);
        self.buffering.set(false);
        if let Some(session) = self.active.take() {
            let _ = self.portal.send(Command::Finish(session.link, position));
        }
    }

    pub fn stop(&self) {
        let pending = self.pending.take();
        if pending.is_some() || self.active.borrow().is_some() {
            self.info.set_text("Playback stopped.");
        }
        if let Some(task) = pending {
            task.abort();
        }
        self.paused.set(false);
        self.end(false);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
    }
}

// Legacy playbin avoids the playbin3 stream-selection path implicated by
// native playsink reconfiguration crashes. Keep an opt-in for comparison.
fn playback_factory() -> &'static str {
    if std::env::var("IPTV_PLAYBIN").as_deref() == Ok("playbin3") {
        "playbin3"
    } else {
        "playbin"
    }
}

fn configure_http(element: &gst::Element) {
    if !element
        .factory()
        .is_some_and(|factory| factory.name() == "souphttpsrc")
    {
        return;
    }
    element.set_property("user-agent", "Lavf53.32.100");
    // Typefinding and VOD seeks need byte offsets in the uncompressed stream.
    let headers = gst::Structure::builder("headers")
        .field("Accept-Encoding", "identity")
        .build();
    element.set_property("extra-headers", headers);
}

fn wslg_audio_fallback() -> Option<gst::Element> {
    const SOCKET: &str = "/mnt/wslg/PulseServer";
    if !std::path::Path::new(SOCKET).exists() {
        return None;
    }

    let sink = gst::ElementFactory::make("pulsesink").build().ok()?;
    // WSLg can provide a local audio socket even when PULSE_SERVER points to
    // an unavailable TCP endpoint. Keep normal sink selection if it works.
    let available = sink.set_state(gst::State::Ready).is_ok();
    let _ = sink.set_state(gst::State::Null);
    if available {
        return None;
    }

    sink.set_property("server", format!("unix:{SOCKET}"));
    let available = sink.set_state(gst::State::Ready).is_ok();
    let _ = sink.set_state(gst::State::Null);
    available.then_some(sink)
}
