# M1 verification
Run from the repository root:

```sh
cargo test --locked
cargo test --locked --workspace
cargo run --locked -p iptv-desktop
```

The workspace test and desktop run require the GTK/GStreamer dependencies listed in DESKTOP.md. Back up the existing library.sqlite with the application closed before testing migration. Verify saved portal settings, auto-connect, category browsing/filtering, movie playback and resume, series season/episode navigation, favorites and watched state. Restart and check persistence. Test reconnect and stopping playback while a stream is opening. The new shared core tests cover disconnected requests and serialized database operations; library tests cover migration and existing watch data. The existing GTK layout is intentionally unchanged. Series persistence service is present but full catalog integration is M2.
