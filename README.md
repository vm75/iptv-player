# IPTV Player — Rust redesign
The main branch starts the UI-independent Rust IPTV engine. The original Python application remains intact on the stalker-tui branch and is retained in this checkout as a reference during migration.
See [requirements](docs/REQUIREMENTS.md), [architecture](docs/ARCHITECTURE.md), [database](docs/DATABASE.md), [roadmap](docs/ROADMAP.md), and [protocol migration status](docs/PROTOCOL.md).
Initial Rust provider transport is not a finished or parity-tested player. Run `cargo test --workspace` with a current stable Rust toolchain. Existing Python application: `uv run stalker-tui`.

For the Slint desktop frontend on Linux or native Windows x64, see [desktop build instructions](docs/DESKTOP.md). On Windows use `cargo run --locked -p iptv-desktop-slint` rather than building the GTK workspace member.
