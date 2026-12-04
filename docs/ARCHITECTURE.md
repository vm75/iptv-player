# Architecture
Rust workspace: domain models; provider adapters; application core; SQLite storage; playback adapters; frontend apps. Start with iptv-providers; split crates when implementations exist. Frontends consume typed use cases/events, never HTTP details. Single process initially.
Provider adapters: Stalker generic and STBEmu MAG520 request profiles, eventually Xtream and M3U/XMLTV. Compose device identity and compatibility behavior instead of inheritance. Keep provider IDs scoped by account and kind; episodes may require parent IDs. Resolve playback on demand with required media headers, cookies and lifecycle context; never persist ephemeral URLs as identity.
Application services: catalog/sync, watch, profiles, collections/favorites, metadata, playback, downloads, subtitles. SQLite is the query source; refresh in bounded cancellable batches, preserve old data during partial failure, publish changes after committed transactions.
Playback events drive resume and completion, with periodic checkpoints and final flush. Suggested defaults: 10-second checkpoint, 30-second history minimum, 90% completion; configurable and not yet implemented. User overrides and new episodes must be handled explicitly.
Terminal: Ratatui/Crossterm and mpv IPC. Desktop: prototype libmpv rendering on target OS before selecting Slint or alternate toolkit. Android later: UniFFI/Kotlin/Compose and Media3. No desktop dependencies in shared provider/core.
Security: store credentials in platform secret storage; redact device IDs, tokens, URLs and capture fixtures; do not execute portal-provided shell commands; enforce origin boundaries for API authentication.

## M1 implementation
- `iptv-core` owns the portal command/event worker, playback selection and URL resolution, and serialized database worker. GTK consumes those same interfaces. The worker currently targets Stalker; provider-neutral adapters are incremental future work.
- `iptv-library` uses transactional SQLite user_version migrations (legacy unversioned schema to v1). Existing profile and watch rows remain intact.
- GTK/GStreamer remains the test renderer. The engine-neutral playback control interface is M4, not part of this extraction.
