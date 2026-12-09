# IPTV Player

Stalker IPTV client with server-backed Android TV and browser clients, a shared Rust backend, a GTK/GStreamer desktop reference, and the original Python/Textual terminal client. The [Android TV-first plan](docs/ANDROID-TV-FIRST-IMPLEMENTATION.md) uses the [interactive mockup](mockup/README.md) as its UI baseline.

- Build and install the Android TV APK using the [Android TV guide](docs/ANDROID-TV.md).
- Run the Python reference with `uv run stalker-tui`.
- Run GTK with `cargo run --locked -p iptv-desktop` after installing the [desktop prerequisites](docs/DESKTOP.md).
- Run the Rust backend tests with `cargo test --locked -p iptv-core -p iptv-library -p iptv-providers`. With the desktop build dependencies installed, use `cargo test --locked --workspace` for the full Rust suite.

See the [requirements](docs/REQUIREMENTS.md), [current architecture](docs/ARCHITECTURE.md), [database](docs/DATABASE.md), [roadmap](docs/ROADMAP.md), and [protocol migration status](docs/PROTOCOL.md).

Build and serve the browser client using the [A4 verification guide](docs/A4-VERIFICATION.md#build-serve-and-test).
