# Desktop-first milestone
Initial Linux desktop prototype: GTK4 and GStreamer playbin with gtk4paintablesink. This is a pragmatic alternative to the libmpv rendering spike, not a confirmed production backend. Keep terminal deferred. Run:
```
sudo apt install libgtk-4-dev libgstreamer1.0-dev gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav
gst-inspect-1.0 gtk4paintablesink
cargo run -p iptv-desktop
```
Install gtk4paintablesink separately if the distribution does not package it; verify the plugin before launching. Only use authorized portal credentials; endpoint must be explicit load.php. The prototype uses SQLite under the GLib user data directory; credentials are entered at runtime, not persisted. Catalog sync is worker-threaded. Current scope: connect, catalog, Everything, title filter, sort, local favorite/watch toggle, movie details, live/movie playback, basic periodic checkpoint, stop/pause. Missing: series navigation, next episode, complete lifecycle, category management, collections UI, thumbnail rendering, EPG UI, downloads, robust cancellation and profile switching, media request headers, packaging and rendering verification. Do not treat as feature parity.
