//! Slint-only layout state. Logical dimensions survive display scale changes.
use slint::ComponentHandle;
use std::{cell::RefCell, fs, io, path::Path, rc::Rc};
use crate::AppWindow;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    pub sidebar_collapsed: bool,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub position: Option<(i32, i32)>,
}

impl Default for Layout {
    fn default() -> Self {
        Self { sidebar_collapsed: false, width: 1180, height: 760, maximized: false, position: None }
    }
}

pub(crate) fn load(path: &Path) -> Layout {
    let value = fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    let Some(value) = value else { return Layout::default(); };
    let default = Layout::default();
    let dimension = |name: &str, fallback| value.get(name).and_then(|v| v.as_u64())
        .filter(|&v| (320..=7680).contains(&v)).map(|v| v as u32).unwrap_or(fallback);
    Layout {
        sidebar_collapsed: value.get("sidebar_collapsed").and_then(|v| v.as_bool()).unwrap_or(false),
        width: dimension("width", default.width),
        height: dimension("height", default.height),
        maximized: value.get("maximized").and_then(|v| v.as_bool()).unwrap_or(false),
        position: value.get("position").and_then(|value| {
            let x = i32::try_from(value.get(0)?.as_i64()?).ok()?;
            let y = i32::try_from(value.get(1)?.as_i64()?).ok()?;
            ((-32768..=32768).contains(&x) && (-32768..=32768).contains(&y)).then_some((x, y))
        }),
    }
}

pub(crate) fn save(path: &Path, layout: &Layout) -> io::Result<()> {
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let data = serde_json::to_vec(&serde_json::json!({
            "sidebar_collapsed": layout.sidebar_collapsed,
            "width": layout.width, "height": layout.height, "maximized": layout.maximized,
            "position": layout.position,
        })).map_err(io::Error::other)?;
        fs::write(&temporary, data)?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() { let _ = fs::remove_file(&temporary); }
    result
}

fn can_restore_position() -> bool {
    // Wayland deliberately leaves placement to the compositor.
    cfg!(target_os = "windows")
        || (std::env::var_os("DISPLAY").is_some()
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
            && std::env::var("XDG_SESSION_TYPE").map_or(true, |session| session == "x11"))
}

fn capture(window: &AppWindow, layout: &mut Layout) {
    layout.sidebar_collapsed = window.get_sidebar_collapsed();
    let native = window.window();
    if native.is_fullscreen() || native.is_minimized() { return; }
    layout.maximized = native.is_maximized();
    if layout.maximized { return; }
    let size = native.size();
    let scale = native.scale_factor().max(0.1);
    let width = (size.width as f32 / scale).round() as u32;
    let height = (size.height as f32 / scale).round() as u32;
    if width >= 320 && height >= 320 {
        layout.width = width;
        layout.height = height;
    }
    if can_restore_position() {
        let position = native.position();
        layout.position = Some((position.x, position.y));
    }
}

pub(crate) fn install(window: &AppWindow, path: &Path) -> slint::Timer {
    let initial = load(path);
    window.set_sidebar_collapsed(initial.sidebar_collapsed);
    window.window().set_size(slint::LogicalSize::new(initial.width as f32, initial.height as f32));
    if can_restore_position() {
        if let Some((x, y)) = initial.position {
            window.window().set_position(slint::PhysicalPosition::new(x, y));
        }
    }
    window.window().set_maximized(initial.maximized);
    let state = Rc::new(RefCell::new(initial));
    let timer = slint::Timer::default();
    let weak = window.as_weak();
    let tracked = state.clone();
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(250), move || {
        if let Some(window) = weak.upgrade() { capture(&window, &mut tracked.borrow_mut()); }
    });
    let weak = window.as_weak();
    let path = path.to_owned();
    window.window().on_close_requested(move || {
        if let Some(window) = weak.upgrade() {
            if window.get_profile_busy() {
                let message = "Finish the current profile or portal change before closing.";
                window.set_status(message.into());
                if window.get_portal_editor_open() {
                    window.set_portal_error(message.into());
                }
                return slint::CloseRequestResponse::KeepWindowShown;
            }
            let mut layout = state.borrow_mut();
            capture(&window, &mut layout);
            if let Err(error) = save(&path, &layout) {
                eprintln!("Could not save Slint layout preferences: {error}");
            }
        }
        slint::CloseRequestResponse::HideWindow
    });
    timer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_default_legacy_and_round_trip() {
        let directory = std::env::temp_dir().join(format!("iptv-slint-layout-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("slint-layout.json");
        let _ = fs::remove_file(&path);
        assert_eq!(load(&path), Layout::default());
        fs::write(&path, b"{\"sidebar_collapsed\":true}").unwrap();
        assert_eq!(load(&path), Layout { sidebar_collapsed: true, ..Default::default() });
        let changed = Layout { width: 1440, height: 900, maximized: true, sidebar_collapsed: true, position: Some((48, 72)) };
        save(&path, &changed).unwrap();
        assert_eq!(load(&path), changed);
        fs::write(&path, b"{\"width\":0,\"height\":999999}").unwrap();
        assert_eq!(load(&path), Layout::default());
        fs::write(&path, b"invalid").unwrap();
        assert_eq!(load(&path), Layout::default());
        fs::remove_dir_all(directory).unwrap();
    }
}
