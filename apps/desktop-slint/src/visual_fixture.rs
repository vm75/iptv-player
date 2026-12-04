//! Deterministic presentation data for screenshot review. Never connects to a portal.
use crate::{catalog_grid_rows, AppWindow, CategoryItem, EpgRow, HomeRow, MediaRow};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

fn artwork(width: u32, height: u32, seed: usize) -> Image {
    let colors = [(182, 84, 40), (35, 104, 162), (131, 48, 111), (38, 133, 118), (77, 68, 157)];
    let (r, g, b) = colors[seed % colors.len()];
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let x = (i as u32 % width) as f32 / width as f32;
        let y = (i as u32 / width) as f32 / height as f32;
        let light = 0.30 + 0.70 * (1.0 - y) * (0.55 + 0.45 * x);
        *pixel = Rgba8Pixel { r: (r as f32 * light) as u8, g: (g as f32 * light) as u8, b: (b as f32 * light) as u8, a: 255 };
    }
    Image::from_rgba8(pixels)
}

pub(crate) fn run() -> Result<(), slint::PlatformError> {
    let mut args = std::env::args().skip(2);
    let screen = match args.next().as_deref() {
        Some("live") => "Live TV",
        Some("movies") => "Movies",
        Some("series") => "TV Series",
        Some("empty") | Some("home") | None => "Home",
        Some(other) => return Err(slint::PlatformError::Other(format!("Unknown visual fixture: {other}"))),
    };
    let dimension = |value: Option<String>, fallback: f32| value.and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 360.0 && *v <= 3840.0).unwrap_or(fallback);
    let width = dimension(args.next(), 1280.0);
    let height = dimension(args.next(), 720.0);
    let empty = std::env::args().nth(2).as_deref() == Some("empty");
    let window = AppWindow::new()?;
    window.window().set_size(slint::LogicalSize::new(width, height));
    window.set_active_screen(screen.into());
    window.set_active_profile_name("Personal".into());
    window.set_active_profile_id("fixture-profile".into());
    window.set_account_label("Visual fixture".into());
    window.set_connection_label("Online".into());
    window.set_status("Synthetic preview — no portal connection".into());

    if screen == "Home" && !empty {
        let titles = ["Northern Lights", "Desert Journey", "The Long Weekend", "Deep Space", "City Stories", "After the Storm"];
        let items: Vec<HomeRow> = titles.iter().enumerate().map(|(i, title)| {
            let movie = i % 2 == 1;
            HomeRow {
                id: format!("fixture-{i}").into(), title: (*title).into(),
                kind: if movie { "movie" } else { "episode" }.into(),
                subtitle: if movie { "(2024)" } else { "S2 E4" }.into(),
                progress: [0.66, 0.53, 0.48, 0.71, 0.35, 0.22][i],
                progress_known: true,
                artwork_kind: if movie { "movie" } else { "series" }.into(),
                artwork_id: format!("fixture-art-{i}").into(),
                artwork: if i == 5 { Image::default() } else if i == 4 { artwork(320, 180, i) } else { artwork(160, 240, i) },
            }
        }).collect();
        window.set_home_items(items.as_slice().into());
    } else if screen != "Home" {
        let live = screen == "Live TV";
        let kind = if live { "live" } else if screen == "Movies" { "movie" } else { "series" };
        let names = ["News", "Sports", "Movies", "Entertainment", "Documentary", "Kids", "Music", "Regional"];
        let categories: Vec<CategoryItem> = names.iter().enumerate().map(|(i, title)| CategoryItem {
            id: format!("category-{i}").into(), title: (*title).into(), hidden: false,
        }).collect();
        window.set_live_categories(categories.as_slice().into());
        let rows: Vec<MediaRow> = (0..24).map(|i| MediaRow {
            id: format!("item-{i}").into(), kind: kind.into(),
            title: if live { format!("{} Channel {}", names[i % names.len()], i + 1) } else { format!("{} — {}", names[i % names.len()], i + 1) }.into(),
            favorite: i % 4 == 0, watched: !live && i % 7 == 0,
            artwork: if i == 3 { Image::default() } else if live { artwork(48, 48, i) } else { artwork(160, 240, i) },
        }).collect();
        window.set_live_items(rows.as_slice().into());
        window.set_catalog_grid(catalog_grid_rows(&rows, window.get_catalog_columns().max(1) as usize).as_slice().into());
        let weak = window.as_weak();
        window.on_reflow_catalog(move || {
            if let Some(window) = weak.upgrade() {
                window.set_catalog_grid(catalog_grid_rows(&rows, window.get_catalog_columns().max(1) as usize).as_slice().into());
            }
        });
        if live {
            window.set_selected_channel_id("item-4".into());
            window.set_playback_kind("live".into());
            window.set_playback_title("Documentary Channel 5".into());
            window.set_playback_playing(true);
            window.set_video_frame(artwork(640, 360, 3));
            window.set_epg_state("Guide available".into());
            window.set_epg_current_title("Across the mountains".into());
            window.set_epg_progress(0.66);
            window.set_epg_progress_label("14:00 – 16:00".into());
            window.set_epg_next_title("Coastal journeys".into());
            let guide: Vec<EpgRow> = ["Coastal journeys", "The evening report", "Science today", "Night skies"].iter().enumerate().map(|(i, title)| EpgRow {
                time: format!("{}:00", 16 + i).into(), title: (*title).into(), description: "".into(),
            }).collect();
            window.set_epg_programs(guide.as_slice().into());
            let weak = window.as_weak();
            window.on_toggle_playback(move || {
                if let Some(window) = weak.upgrade() { window.set_playback_playing(!window.get_playback_playing()); }
            });
        }
    }
    window.run()
}
