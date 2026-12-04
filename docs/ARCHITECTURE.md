# Architecture
Rust workspace: domain models; provider adapters; application core; SQLite storage; playback adapters; frontend apps. Start with iptv-providers; split crates when implementations exist. Frontends consume typed use cases/events, never HTTP details. Single process initially.
Provider adapters: Stalker generic and STBEmu MAG520 request profiles, eventually Xtream and M3U/XMLTV. Compose device identity and compatibility behavior instead of inheritance. Keep provider IDs scoped by account and kind; episodes may require parent IDs. Resolve playback on demand with required media headers, cookies and lifecycle context; never persist ephemeral URLs as identity.
Application services: catalog/sync, watch, profiles, collections/favorites, metadata, playback, downloads, subtitles. SQLite is the query source; refresh in bounded cancellable batches, preserve old data during partial failure, publish changes after committed transactions.
Playback events drive resume and completion, with periodic checkpoints and final flush. M3 implements a 10-second checkpoint, 30-second history minimum, and 90% completion. These thresholds are currently fixed. User overrides and new episodes must be handled explicitly.
Desktop (M7): production Slint UI with the existing GStreamer engine behind a renderer-independent playback contract; validate embedded rendering early in the production application. See [M7 implementation plan](M7-IMPLEMENTATION.md). Android TV (M8): select UI and media adapter after target-device validation; Slint reuse is a candidate, not a requirement. Terminal (M9): Ratatui/Crossterm and independent playback output (mpv IPC remains a candidate). No desktop dependencies in shared provider/core.
Security: store credentials in platform secret storage; redact device IDs, tokens, URLs and capture fixtures; do not execute portal-provided shell commands; enforce origin boundaries for API authentication.

## M1 implementation
- `iptv-core` owns the portal command/event worker, playback selection and URL resolution, and serialized database worker. GTK consumes those same interfaces. The worker currently targets Stalker; provider-neutral adapters are incremental future work.
- `iptv-library` uses transactional SQLite user_version migrations (legacy unversioned schema to v1). Existing profile and watch rows remain intact.
- GTK/GStreamer renders video in the desktop prototype.

## M3 implementation
- SQLite schema v3 adds watch sessions, profile preferences, ordered collections and account-scoped portal favorites. Watch state is retained from legacy databases; M2 episode caches are backfilled into the hierarchy.
- Playback records actual playing intervals; checkpoints and final flushes serialize through the database worker. Short sessions can retain resume progress without appearing in Recent. Live sessions are separate from VOD history.
- Personalized queries and series completion are shared library services. Profile category exclusions are applied without deleting underlying state. A complete nonempty series is caught up only when all known episodes are watched. Full refresh invalidates coverage until traversal succeeds.
- The temporary GTK panels exercise these APIs; the shared provider worker handles portal favorites and series discovery. Profile switching reuses the portal account and catalog.

## M4 implementation

- `iptv-core` defines playback controls, track selection, status and failures independently of GTK and GStreamer. The desktop implements the interface with GStreamer `playbin` and `gtk4paintablesink`.
- The portal worker resolves stream links and releases links dropped before the desktop accepts them. The player checkpoints progress on teardown and requests a fresh link once after a recoverable stream failure. Window close gives queued portal cleanup up to five seconds to finish.
- The shared library owns adjacent channel and episode lookup, profile playback preferences and the account-scoped short EPG cache.

## M7.1 Slint application foundation

- The Slint composition root owns the runtime and shared store/portal worker. `session_controller.rs` owns profile/account operations and UI event mapping, `session_view.rs` clears scoped presentation models, `profile_scope.rs` invalidates stale results, and `layout_preferences.rs` owns desktop window persistence. Core and library remain independent of Slint and GTK.
- A saved portal account uses the existing endpoint-and-MAC account key. Inactive portal credentials use the same private-file/keyring mechanism as the selected GTK-compatible `portal.json`; the archive is not a second catalog or database. The optional stable profile ID is checked against the selected account before use. Profile names remain compatible with legacy settings.
- Same-account switches retain the portal and account-owned catalog/download queue. Account changes disconnect the worker and reauthenticate; profile-scoped view data, playback retry identity and queued video samples are invalidated. Cached catalog and watch state are not deleted when credentials are removed.
