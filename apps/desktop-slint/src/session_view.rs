//! Reset every profile-scoped presentation model at the transition boundary.
use super::{set_catalog_rows, set_search_rows, AppWindow};
use slint::ComponentHandle;

pub(super) fn reset(window: &AppWindow) {
    window.set_active_screen("Home".into());
    window.set_profile_selector_open(false);
    window.set_live_player_expanded(false);
    window.set_active_category_id("".into());
    window.set_portal_editor_open(false);
    super::session_controller::show_settings(
        window,
        iptv_core::portal_settings::PortalSettings::default(),
        true,
    );
    window.set_saved_portals([].as_slice().into());
    window.set_live_categories([].as_slice().into());
    set_catalog_rows(window, Vec::new());
    set_search_rows(window, &[]);
    window.set_home_items([].as_slice().into());
    window.set_personal_items([].as_slice().into());
    window.set_collections([].as_slice().into());
    window.set_collection_title("".into());
    window.set_collection_name("".into());
    window.set_series_episodes([].as_slice().into());
    window.set_series_seasons([].as_slice().into());
    window.set_series_id("".into());
    window.set_series_title("".into());
    window.set_selected_season("All".into());
    window.set_selected_season_title("All seasons".into());
    window.set_next_episode_id("".into());
    window.set_profiles([].as_slice().into());
    window.set_profile_name("".into());
    window.set_transfers([].as_slice().into());
    window.set_selected_channel_id("".into());
    window.set_epg_state("Select a channel to load its guide.".into());
    window.set_epg_current_title("".into());
    window.set_epg_next_title("".into());
    window.set_epg_progress_label("".into());
    window.set_epg_progress(0.0);
    window.set_epg_progress_step(0.0);
    window.set_epg_programs([].as_slice().into());
    window.set_details_open(false);
    window.set_details_id("".into());
    window.set_details_kind("".into());
    window.set_details_title("".into());
    window.set_details_text("".into());
    window.set_track_selector_open(false);
    window.set_delete_profile_confirm_open(false);
    window.set_remove_transfer_confirm_open(false);
    window.set_search_query("".into());
    window.set_search_filter("All".into());
    window.set_search_coverage("Search the cached catalog.".into());
    window.set_catalog_filter("".into());
    window.set_catalog_sort_index(0);
    window.set_catalog_scroll_y(0.0);
    window.set_autoplay_next(false);
    window.set_artwork_preview(slint::Image::default());
    window.set_artwork_preview_title("".into());
    window.set_playback_title("".into());
    window.set_playback_kind("".into());
    window.set_playback_status("".into());
    window.set_playback_playing(false);
    window.set_playback_position(0.0);
    window.set_playback_duration(0.0);
    window.set_playback_seekable(false);
    window.set_playback_scrubbing(false);
    window.set_playback_tracks([].as_slice().into());
    window.set_playback_aspect("fit".into());
    window.set_playback_rate(1.0);
    window.set_video_frame(slint::Image::default());
    if window.get_fullscreen_active() {
        window.window().set_fullscreen(false);
        window.set_fullscreen_active(false);
    }
}
