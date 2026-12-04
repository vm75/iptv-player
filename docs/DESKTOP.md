# Desktop-first milestone
The Linux desktop prototype uses GTK 4.8 or later and GStreamer `playbin` with `gtk4paintablesink`.

```
sudo apt install libgtk-4-dev libgstreamer1.0-dev gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav
gst-inspect-1.0 gtk4paintablesink
cargo run -p iptv-desktop
```
Install gtk4paintablesink separately if the distribution does not package it; verify the plugin before launching. Only use authorized portal credentials. Open **Portal settings** to save your portal URL, device credentials, and profile. The portal URL can be a base URL from the Python app, a client page such as `/stalker_portal/c/`, or a full `/server/load.php` URL. **Save** works offline and keeps the settings available when you reopen the app. The app tries to connect at startup using your saved settings. Use **Connect** to retry or apply edits. The app displays any connection error and stores settings in a user-only `portal.json` file alongside `library.sqlite` under `iptv-player` in the GLib user data directory.

Live TV, Movies, and Series open with no category selected. Choose a category to load its titles. **Refresh catalog** reloads the selected category or, when no category is selected, the category names. **Everything** synchronizes visible categories and displays cached titles while synchronization proceeds. Refreshing Everything forces a refresh. Open **Manage categories…** in the current section to hide or show categories for your profile.

To play an episode, select the show and click **Play / Browse series**. Select a season and click Open / Play (or double-click); select an episode and do the same. Use **Back to seasons** to switch seasons. The player saves progress for movies and individual episodes.

To capture input, dropdown, and category save diagnostics, close the running app and start it with `IPTV_DESKTOP_DEBUG=1 cargo run -p iptv-desktop 2>&1 | tee /tmp/iptv-desktop.log`. The trace records event types, widget types, and category counts.

The section, category, and sort menus open below the toolbar inside the main window. This avoids the [Wayland popup stacking issue in WSLg](https://github.com/microsoft/wslg/issues/1299) while letting GTK choose its normal display backend.

The desktop also supports title filtering, sorting, local favorite and watched toggles, movie details, and playback controls. The roadmap covers the remaining desktop work.

## M3 personalization test controls
- Profiles: create, rename, switch and delete an inactive profile (type its exact name to confirm). Profile choice is saved to portal settings; catalog sort is persisted per profile.
- Personal library: recently watched, continue watching, continue series, recently tuned, local favorites and cached portal favorites. Choose a row and Play / Continue. Refresh reloads the selected view. Favorite and watched actions apply to selected titles; add selected items to a named collection.
- Collections: create, rename, delete, add the selected catalog title, remove a member, reorder and play/browse members. Collections are local to the active profile.
- Sync portal favorites and Toggle portal favorite affect the account-level Stalker live favorites only; the ordinary Favorite action is local.
- In the series browser, select an episode or season to mark/unmark it. Mark through applies across known seasons. Mark series and Unmark series refresh the hierarchy before updating known episodes. Favorite episode and Refresh progress operate on the active series; Continue series refreshes and plays the earliest unwatched episode, resuming it when applicable.
- History is populated after 30 seconds of actual playback or on completion. Short VOD sessions can still resume. The watched threshold is 90% and checkpoints run every 10 seconds.

## M4 playback verification

Run `cargo test --locked --workspace`, then launch the desktop with an authorized portal account and check these cases.

1. Play a seekable movie. Pause and resume, drag the seek control, use both skip buttons and change speed. Check the status for position, duration and available decoder information. Stop and reopen the movie to check resume.
2. Open a stream with multiple audio and subtitle tracks. Check the selected tracks, change audio, enable a subtitle and turn subtitles off. Seek and verify that the manual selection stays active. Save preferred language codes in **Languages** and reopen the stream to verify they apply.
3. Tune from the live TV sidebar, then use **Previous** and **Next** with an excluded category between visible channels. Open **Program guide**, check Now and Next and force a refresh. With a cached guide and an unavailable portal, verify that the guide identifies the cached result.
4. Play an episode. Verify that the sidebar opens its season and selects the episode. Check adjacent episode navigation across seasons and finish an episode with **Auto next episode** enabled. Repeat with the preference disabled and select **Next** manually after playback ends.
5. Enter fullscreen and use Escape to restore the sidebar and catalog controls. Change volume, mute and aspect, switch profiles and return to confirm that playback settings are independent and persist across a restart.
6. Interrupt a running stream. Check for a single automatic reconnect after an eligible stream error, then use **Retry** after a terminal failure. Stop while opening or change profiles while an episode is ending and confirm that the old stream does not start afterward.
