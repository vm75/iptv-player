# Desktop-first milestone
Initial Linux desktop prototype: GTK4 and GStreamer playbin with gtk4paintablesink. This is a pragmatic alternative to the libmpv rendering spike, not a confirmed production backend. Keep terminal deferred. Run:
```
sudo apt install libgtk-4-dev libgstreamer1.0-dev gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav
gst-inspect-1.0 gtk4paintablesink
cargo run -p iptv-desktop
```
Install gtk4paintablesink separately if the distribution does not package it; verify the plugin before launching. Only use authorized portal credentials. Open **Portal settings** to save your portal URL, device credentials, and profile. The portal URL can be a base URL from the Python app, a client page such as `/stalker_portal/c/`, or a full `/server/load.php` URL. **Save** works offline and keeps the settings available when you reopen the app. The app tries to connect at startup using your saved settings. Use **Connect** to retry or apply edits. The app displays any connection error and stores settings in a user-only `portal.json` file alongside `library.sqlite` under `iptv-player` in the GLib user data directory.

Live TV, Movies, and Series open with no category selected. Choose a category to load its titles. **Refresh catalog** reloads the selected category or, when no category is selected, the category names. **Everything (cached)** shows previously loaded titles in visible categories. Open **Manage categories…** in the current section to hide or show categories for your profile.

To capture input, dropdown, and category save diagnostics, close the running app and start it with `IPTV_DESKTOP_DEBUG=1 cargo run -p iptv-desktop 2>&1 | tee /tmp/iptv-desktop.log`. The trace records event types, widget types, and category counts.

The section, category, and sort menus open below the toolbar inside the main window. This avoids the [Wayland popup stacking issue in WSLg](https://github.com/microsoft/wslg/issues/1299) while letting GTK choose its normal display backend.

Current scope also includes title filtering, sorting, local favorite/watch toggles, movie details, live/movie playback, periodic checkpoints, and stop/pause. Missing: series navigation, next episode, complete lifecycle, collections UI, thumbnail rendering, EPG UI, downloads, robust cancellation and profile switching, media request headers, packaging and rendering verification. Do not treat as feature parity.
