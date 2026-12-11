use gtk::{gdk, glib, prelude::*};
use std::{fmt, sync::OnceLock, time::Instant};

fn started() -> Option<Instant> {
    static START: OnceLock<Option<Instant>> = OnceLock::new();
    *START.get_or_init(|| {
        (std::env::var("MEDIA_HUB_DESKTOP_DEBUG").as_deref() == Ok("1")).then(Instant::now)
    })
}

pub fn log(message: fmt::Arguments<'_>) {
    if let Some(start) = started() {
        eprintln!(
            "[media-hub-desktop +{:.3}s] {message}",
            start.elapsed().as_secs_f64()
        );
    }
}

pub fn window_input(label: &'static str, window: &impl IsA<gtk::Widget>) {
    if started().is_none() {
        return;
    }
    let controller = gtk::EventControllerLegacy::new();
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    controller.connect_event(move |controller, event| {
        match event.event_type() {
            gdk::EventType::ButtonPress | gdk::EventType::ButtonRelease => {
                let target = event
                    .position()
                    .and_then(|(x, y)| controller.widget()?.pick(x, y, gtk::PickFlags::DEFAULT));
                log(format_args!(
                    "{label}: {:?} target={}",
                    event.event_type(),
                    target
                        .as_ref()
                        .map_or("none", |widget| widget.type_().name())
                ));
            }
            gdk::EventType::KeyPress => log(format_args!("{label}: KeyPress")),
            _ => {}
        }
        glib::Propagation::Proceed
    });
    window.add_controller(controller);
    window.connect_map(move |_| log(format_args!("{label}: mapped")));
    window.connect_unmap(move |_| log(format_args!("{label}: unmapped")));
}
