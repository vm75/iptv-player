# Android TV-first implementation plan

**Status:** A0, A1 and A2 accepted; A3 implementation under verification. See [A0/A1](A0-A1-VERIFICATION.md), [A2](A2-VERIFICATION.md) and [A3](A3-VERIFICATION.md) for evidence and exceptions.

**Scope:** Rust server, shared production UI, Android TV first, desktop second.  
**Precedence:** This plan defines the target sequencing in the [roadmap](ROADMAP.md). The [architecture overview](ARCHITECTURE.md) describes the current reference clients and backend. Existing requirements and verified behaviors remain in force unless explicitly changed.

## 1. Objectives and constraints

- Reproduce the approved interactive [mockup](../mockup/README.md) accurately; prioritize appearance, remote navigation, animation, scrolling and playback interaction over framework purity.
- Deliver a usable Android TV client on the actual Chromecast with Google TV before building the new desktop client.
- Use one server for catalog, profile data, provider sessions, local library and acquisition. Clients own presentation, device interaction and media decoding.
- Prefer rapid incremental delivery and reuse the working Rust backend rather than rewriting it.
- Preserve the Python Stalker/STBEmu implementation and its request-level behavior. Protocol regressions are release blockers.
- Keep the Python terminal and GTK reference clients buildable through their documented commands and preserve their entry points during migration.
- Preserve the four approved Settings sections: Portal Management, Profile Management, Local Library and YouTube. Do not introduce additional top-level settings or navigation screens without design approval.
- Use authorized portal credentials and authorized media access only.

## 2. Technology decisions

| Layer | Choice | Rationale / validation |
| --- | --- | --- |
| Shared UI | React, TypeScript, Vite, existing CSS and Lucide icons | Reuse actual mockup components, design tokens and tests. |
| Android TV shell | Kotlin, Android WebView, AndroidX | Small native host for remote input, video surfaces, device lifecycle and secure storage. |
| Android playback | AndroidX Media3 / ExoPlayer | Native decoding, HLS, supported progressive and TS inputs, track selection and native surface rendering. |
| Desktop shell | Tauri 2 | Reuse the same UI on Linux and Windows; qualify native WebView behavior on both. |
| Desktop playback | Existing GStreamer playback code behind a new adapter | First choice for reuse; evaluate libmpv only if native integration fails the acceptance gate. |
| Server | Rust, Tokio, Axum | Modular monolith, versioned HTTP JSON API and WebSocket notifications. |
| Storage | Existing SQLite library and filesystem cache | Reuse existing migrations, queries and download metadata. |
| Tests | Rust tests, Python reference tests, Playwright, Android instrumentation, desktop integration tests | Protocol, state, visuals, navigation and real playback coverage. |

The React/WebView choice is conditional on the Android device proof of concept. If native video composition or remote responsiveness cannot meet the gate, first isolate the problem in the host integration; evaluate Compose for TV as a fallback only with explicit approval because it requires reimplementing visual components. Do not develop two production UIs in parallel.

Do not assume WebView HTML video can decode every IPTV stream, or that Tauri can directly embed a GStreamer surface on every windowing backend. Both are validation items.

## 3. Target topology

```mermaid
flowchart TD
    TV["Android TV: React UI + Kotlin + Media3"]
    PC["Desktop: React UI + Tauri + native player"]
    API["Rust server: REST v1 + WebSocket"]
    CORE["Application services"]
    DB["SQLite + artwork/cache"]
    PR["Stalker provider adapters"]
    LIB["Local media + transfers"]
    YT["YouTube metadata + SponsorBlock"]
    TV <-->|"Authenticated API / events"| API
    PC <-->|"Authenticated API / events"| API
    API --> CORE
    CORE --> DB
    CORE --> PR
    CORE --> LIB
    CORE --> YT
    PR --> PORTAL["Authorized IPTV portal"]
    LIB --> DISK["Server filesystem"]
    YT --> EXT["External services"]
    TV -.->|"Authorized stream or server media endpoint"| MEDIA["Media sources"]
    PC -.->|"Authorized stream or server media endpoint"| MEDIA
```

Deploy one server initially, on a Linux host or other supported host with access to the media library. Android and desktop connect over the LAN or a secured remote connection. The server does not decode video or transcode by default. Support direct media playback where provider policy, network reachability and session semantics allow; otherwise use a controlled server media endpoint. Do not assume streams resolved from the server work from a different client IP. Measure provider-specific behavior and avoid unapproved concurrent streams.

## 4. Repository structure and migration

```text
crates/
  iptv-providers/      # existing provider protocol implementation
  iptv-library/        # existing SQLite/storage
  iptv-core/           # existing domain and application use cases
  iptv-server/         # NEW: composition root, HTTP/WS, config
apps/
  web-ui/              # NEW: production React UI, derived from mockup
  android-tv/          # NEW: Kotlin host and Media3 integration
  desktop-tauri/       # NEW: after Android TV acceptance
  desktop/             # existing GTK reference, retain
mockup/                # approved visual/interaction baseline, retain
src/stalker_tui/       # Python terminal/protocol reference, retain
tests/                 # existing Python tests, retain
docs/                  # architecture, decisions, verification and plan
```

Retain the existing Rust backend and GTK workspace packages. Add iptv-server without imposing GTK, Android or other client libraries on its build. Build it with a package-specific command. Do not change legacy application entry points or overwrite their databases. Tag or record the baseline commit, dependency lockfiles and reference test results before migration. Use a copied database for migration testing; document backup/restore and schema compatibility. Legacy programs must not concurrently mutate the production server database.

Freeze the approved mockup revision (currently 4c02eb116d380f369c757367d0bfac19ed171a29) and its latest approved renders. Copy reusable UI into apps/web-ui initially; replace simulated state and actions behind interfaces rather than redesigning screens. Keep mockup fixtures usable by both visual tests and development API stubs. Do not compare redesigned Settings screens against obsolete Figma screenshots; approve and pin current reference images.

## 5. Server modular design

Add modules within existing crates before creating additional crates. UI and transport concerns must not leak into core or provider code.

| Module | Responsibilities |
| --- | --- |
| api / auth | Versioned routes, client identity, access permissions, validation, error envelopes, event subscriptions. |
| portals | Saved portal accounts, credentials, provider selection, connection health, session lifecycle, per-account concurrency. |
| providers | Existing Generic MAG250 and STBEmu MAG520 adapters; provider capabilities and request compatibility. |
| catalog / epg | Background refresh, pagination, Everything, category exclusions, sorting, search, hierarchy, program guide, artwork. |
| profiles / collections | Active profile per client, local favorites, account-scoped portal favorites, category preferences and collections. |
| watch | Resume, history, live tuning history, watched status, next episode and progress checkpoints. |
| playback | Resolve media, issue session IDs, authorize media access, retry/release links, enforce provider session limits. |
| transfers | Persistent downloads/recordings, progress, cancellation, retries, authorized FFmpeg inputs and output management. |
| local_library | Configured server roots, scan jobs, metadata and artwork, incremental indexing and authorized file playback. |
| youtube | Google account authorization, subscriptions, browsing, permitted playback integration and phone queue coordination. |
| sponsorblock | Segment fetching, normalization, cache, per-profile preferences and capability-gated delivery. |
| storage / jobs | SQLite migrations and transactions, bounded background work, cancellation, cache policy and health. |

Reuse the existing portal worker and serialized database worker initially. Refactor a worker only when a concrete server integration requires it. Scope state by account, profile and client; do not copy the old desktop notion of one globally selected portal/profile into a multi-client server. Account switches must invalidate old in-flight results. Keep provider identity scoped by account and media type, including parent IDs where necessary.

Use explicit service interfaces, typed commands/events, dependency injection for transport and clock, and test doubles for provider, media and database boundaries. Publish events only after durable changes commit. Preserve cached data on partial refresh failure, surface coverage and freshness, and bound all concurrent refresh/transfer jobs.

### API contract (initial proposal)

Version routes under /api/v1. Publish an OpenAPI contract, generate TypeScript types and use shared fixtures. Endpoint names below are proposed and may be adjusted before the contract is frozen.

| Route group | Operations |
| --- | --- |
| /health, /capabilities | Readiness, supported sources, player and server features. |
| /portals, /portals/{id}/connection | CRUD, connect/test, status and refresh. Never return stored secrets. |
| /profiles, /profiles/{id}/preferences | CRUD, profile selection, preferences and category exclusions. |
| /catalog, /categories, /search | Paged browse, Everything, filters, search, ordering and coverage. |
| /items/{id}, /items/{id}/seasons, /items/{id}/episodes, /epg | Details, hierarchy, guide and catch-up availability. |
| /home, /history, /favorites, /collections | Scoped shelves, watch state and personalization mutations. |
| /playback/sessions | Create, get, checkpoint, heartbeat, refresh and stop sessions. |
| /transfers | Queue, list, cancel, retry, stop recording and remove saved files. |
| /local-library/sources, /local-library/scans | Add/remove roots, start/cancel scans, report scan state. |
| /youtube/account, /youtube/subscriptions, /youtube/queues | Authorized account connection, sync, browse and device queue. |
| /sponsorblock/segments | Authorized capability-gated segment lookup by video identity. |
| /events | WebSocket for committed changes, job progress and invalidation. |

Use opaque IDs, explicit account/profile scope, pagination, consistent timestamps and structured errors (code, message, retryability). Idempotency keys for playback creation, queued transfers and retried mutations. Treat WebSocket messages as invalidations with revisions; recover after a disconnect by refetching snapshots. Use client-generated request generations/abort signals to suppress stale responses. No request on each D-pad move or local quick-filter keystroke.

## 6. Protocol preservation (release blocker)

Read [PROTOCOL.md](PROTOCOL.md) and [M6-VERIFICATION.md](M6-VERIFICATION.md) first. Keep src/stalker_tui/lib/stalker.py and stbemu.py as authoritative reference implementations. The existing Rust adapter is not a reason to invent a simplified Stalker variant.

1. Record existing Python and Rust test results and enumerate any known differences.
2. Preserve the existing Rust provider and build a differential fixture harness: run Python and Rust against identical synthetic portal responses; compare request sequence, methods, paths, ordered query serialization where significant, headers, cookies, body fields, retry and cleanup.
3. Cover generic handshake/404 fallback, MAG520 shell/JS discovery, device identifiers, token replacement, authentication refresh, watchdog and live snapshot initialization.
4. Cover categories, ordered lists, pagination/completeness, deduplication, metadata, EPG, series seasons/episodes/files, favorites verification, catch-up behavior where supported, stream resolution, content user agent and exact release behavior.
5. Test connection changes: overlapping requests, profile switching, simultaneous clients, reconnects, cancelled playback creation, expired links and server restart. Do not invent a multi-session mode unsupported by the provider.
6. Keep API tokens/cookies on the server. Pass only media-required headers to clients when direct playback is appropriate; never forward portal API authorization to an unrelated media origin.
7. Run the existing M6 commands and a server-level authorized portal smoke test using both available provisioned device modes. Record results without credentials, signed URLs or device identifiers. Compare actual playback, EPG, catalog, favorites and release behavior against the Python reference.

Do not change reference protocol behavior merely to make Rust tests pass. If Rust differs, fix Rust or document and obtain acceptance of an intentional compatibility change. A Python sidecar is a contingency only if a necessary operation cannot yet be ported faithfully; do not introduce one by default.

## 7. Shared UI and interaction

Retain the component structure in mockup/src: shell/session, reusable UI and navigation, library, playback, settings and YouTube. Split local presentation state from server state. Prefer straightforward React state/context plus a small query/cache layer; avoid framework churn. Use a typed platform adapter for native functions and a separate data adapter for server APIs.

- Reuse fonts, icons, colors, spacing, layouts, dialogs, shelves and focus styling. Preserve desktop responsive behavior and adapt the TV layout to legibility at viewing distance without losing the approved appearance.
- Build explicit focus zones (sidebar, header, shelves, list/grid, player overlay, modal); maintain stable item IDs and deterministic direction selection. Restore focus and scroll offset when returning from a screen or closing a modal. Handle virtualization without losing the focused item.
- Map DPAD_UP/DOWN/LEFT/RIGHT, DPAD_CENTER/ENTER and BACK; handle repeats, long press and key-up without double activation. Use a single input owner; do not dispatch both Android and synthetic DOM events for one key. Respect text inputs and the system keyboard. Back dismisses transient UI, then navigates to the preceding screen.
- Keep focus, scrolling, animation and key feedback local. Use incremental loading, cancellation, image caching, bounded thumbnail sizes and a virtualized catalog where needed. Avoid re-rendering the whole application on progress ticks.
- Maintain keyboard/mouse accessibility for desktop; no hover-only essential controls. Maintain shared components with platform-specific input behavior behind adapters.
- Settings has exactly the four approved sections. Category management stays reachable from its relevant browse screen; do not silently reintroduce removed generic settings.

## 8. Media playback contract

Define one TypeScript PlayerAdapter and native message schema. Commands: load, play, pause, stop, seekTo, seekBy, setRate, setVolume, setMute, selectAudioTrack, selectSubtitleTrack, setAspect, setVideoBounds, setFullscreen, dispose. Commands and events carry session ID/generation; stale events are ignored. Events: ready, playing, paused, buffering, position, duration, seekable range, tracks, ended, error and released. Report capabilities so unsupported controls are disabled (live streams may be unseekable).

Server returns a short-lived media descriptor (session ID, source kind, authorized URL, required media headers, expiry, resume position, capabilities). Keep ephemeral URLs out of persistent media identity and logs. Resolve on demand; refresh once after eligible transient failure, then offer a manual retry. Release every issued provider link, including cancelled sessions; use leases/heartbeat and bounded cleanup after disconnect. Save progress from actual player events (retain existing 10-second checkpoint, 30-second history threshold and 90% completion initially); final flush on stop and recover last checkpoint after crashes. Avoid counting buffering as viewing. Preserve profile-scoped history and automatic next episode behavior.

### Android

Kotlin owns Media3 Player, lifecycle and Android audio focus. Start with a native SurfaceView for efficient video output; evaluate TextureView only if necessary for layering and after checking 4K, HDR and performance. The WebView renders the UI and controls; native host places the video surface into the designated viewport and handles fullscreen changes. Test embedded playback, overlay transparency, z-order, clipping, resizing, subtitles, remote focus transitions and video lifecycle on actual Chromecast hardware. Use physical/logical pixel conversion carefully on devices with a lower-resolution UI layer.

Prefer packaged local UI assets, a trusted origin, a narrow typed WebView bridge, navigation allowlists, no arbitrary remote JavaScript bridge access and no broad file access. Keep native player surfaces out of the focus chain when React controls own navigation. Handle Activity pause/resume, network change, sleep/wake, HDMI/audio changes, Android back and app exit. Do not intercept OS Home or volume handling unnecessarily.

### Desktop

Reuse GStreamer playback abstraction and qualify platform-native video output with Tauri's WebView on Windows and Linux (X11 and Wayland). Prototype embedded rendering and fullscreen, resizing, controls and multiple DPI levels before committing. Prefer native/GPU-backed rendering; avoid per-frame image transfer through JavaScript. If integration fails, evaluate libmpv or a separate native playback window as a diagnostic/fallback, not as accepted visual parity without approval. Keep native bindings narrow and Tauri capabilities least-privilege.

### Local media / network delivery

Serve authorized files with HTTP Range support, correct MIME, stable IDs and seek behavior; never expose arbitrary filesystem paths or directory traversal. Support existing downloads and recordings without duplicating files. Scan only configured roots; handle offline mounts, symlinks, rename/deletion, incremental scans and cancellation. Removing a root removes it from the index, not the files themselves. Require explicit confirmation for physical deletion. Prefer direct play and remux only when needed; transcoding is deferred until a demonstrated requirement.

## 9. YouTube and SponsorBlock

The mockup simulates one Google account per server, subscriptions, home integration and per-TV phone pairing. The production service must implement only supported/authorized mechanisms; the simulated workflow does not establish that a public YouTube receiver or TV-code API exists.

- Evaluate permitted YouTube Data API authorization (browser-based OAuth with appropriate client type, minimum scopes, encrypted token storage, revocation and quota-aware sync). Separate account authorization from IPTV profile state.
- Validate subscriptions, video metadata, search where authorized, and playback via an official supported player on both platforms. Preserve required player controls, branding, ads and restrictions. Never use a generic stream resolver to extract protected YouTube media or circumvent access controls. If a video cannot play in the embedded player, provide an appropriate official playback handoff and report capability limitations.
- Investigate supported phone pairing/casting APIs separately. Do not claim compatibility with YouTube's own Link with TV code unless verified and permitted. A first-party app queue paired with an expiring code is a possible distinct fallback, not a substitute falsely labeled as YouTube pairing.
- Maintain app-local watch progress and Home integration only where permitted and observable; official playback handoff may not expose progress. Respect YouTube API data-retention and deletion rules.
- SponsorBlock is a separate capability, not an ad blocker. Fetch authorized segment metadata by video ID, cache with a TTL, normalize/merge overlapping selected segments and validate times against duration. Prefer privacy-preserving lookup where supported. Handle no results, API outages and invalid data without interrupting playback.
- Design shared segment preferences, timeline display, skip/undo behavior and a local timing controller for playback surfaces where this is permitted. On a supported seekable player, act once on entry to a selected segment, avoid seek loops, account for manual seeks, rate, resume and overlapping segments; allow undo without immediately re-skipping. No server round trip during playback. Never skip YouTube-served advertising.
- **Gate:** YouTube's API policies restrict altering standard player behavior. Do not enable automated SponsorBlock skipping or add overlays to the official player unless the integration is confirmed permissible. Default to disabled when unsupported; do not treat native Media3/GStreamer as proof of authorized YouTube playback. Document the supported capability matrix separately for Android and desktop. Use synthetic/owned media to test segment logic independently of YouTube.

References: [YouTube developer policies](https://developers.google.com/youtube/terms/developer-policies), [policy guidance](https://developers.google.com/youtube/terms/developer-policies-guide), [IFrame player parameters](https://developers.google.com/youtube/player_parameters), [SponsorBlock API](https://github.com/ajayyy/SponsorBlock/wiki/API-Docs).

## 10. Security, deployment and observability

- Separate server and client configuration; server owns portal and Google credentials, clients store scoped access tokens in platform secure storage. Protect secret files with restrictive permissions; use a secret store when available. Redact credentials, MAC/device identifiers, media URLs and tokens in logs.
- Require explicit client pairing/authentication even on the LAN; use encrypted transport for remote connections, restrict listening addresses and configure TLS/reverse proxy as appropriate. Avoid open LAN media proxies. Apply CORS, origin validation, WebSocket authentication and request limits.
- Constrain media proxy URLs and provider redirects to authorized origins; guard against SSRF and DNS rebinding. Handle user-configured local portal addresses through explicit administrator-approved boundaries. Run FFmpeg with validated argument arrays, not shell commands. Enforce source-root boundaries.
- Provide a server config example, persistent data directories, backup/restore, migration procedures, a service or container deployment option, health/readiness endpoints and structured logs. Keep media files on mounted volumes and secrets out of images. Test a fresh install and restart.
- Measure catalog sync duration, queue depth, API latency, active playback leases, failures and memory usage without logging sensitive values. Client diagnostics should expose buffering, decoder, dropped frames and focus/input timing without identifiers.

## 11. Milestones and acceptance gates

Implement in the following order. Each milestone should be a small independently testable PR or series of PRs. No fixed dates until hardware and integration feasibility are known.

### A0 — Baseline and contracts
- [x] Record reference commit, mockup visual/workflow suite, Python and Rust test baseline.
- [x] Record architecture decisions, module boundaries, API draft, migration/backups and legacy preservation strategy.
- [x] Establish mock API fixtures and platform/player adapter types.
- **Exit:** reviewed design and test baseline; no loss of existing functionality.

### A1 — Android TV feasibility (first executable client)

**Accepted for A2 progression with exceptions:** the owner approved proceeding after the physical Chromecast smoke test and successful automated checks. Unchecked items below remain outstanding validation, not passed tests. See the [acceptance decision](A0-A1-VERIFICATION.md#a1-acceptance-decision-december-8-2026).

See the [device checklist](ANDROID-TV.md#chromecast-acceptance-checklist) and the [YouTube and SponsorBlock qualification](A0-A1-VERIFICATION.md#youtube-and-sponsorblock).

- [x] Package the existing mock UI in a Kotlin TV Activity; TV launcher entry and proper remote navigation.
- [ ] Exercise Home shelves, catalog, modal, settings, text entry, back and focus restore with the physical Chromecast remote.
- [ ] Integrate Media3 using representative authorized/test HLS, MPEG-TS and local media; validate embedded and fullscreen surfaces and custom controls.
- [ ] Test playback with multi-audio/subtitle, buffering/reconnect and relevant device codecs/resolutions.
- [ ] Investigate official YouTube playback and SponsorBlock policy/capability separately; test generic segment logic on owned media.
- **Exit:** user accepts real-device visuals, input, scroll and playback. If gate fails, document measured issue and evaluate the smallest alternative before proceeding.

### A2 — Rust server foundation and parity

**Accepted:** see [A2 verification](A2-VERIFICATION.md) for the standalone server, fixture checks, authorized MAG520 smoke and remaining exceptions.
- [x] Add iptv-server, configuration, startup/shutdown, authenticated API, WebSocket, SQLite migration and health.
- [x] Expose existing account/profile/catalog/watch services; preserve scoped identity, snapshots and existing DB data.
- [x] Port desktop-owned credential/session orchestration into server without GUI dependencies.
- [x] Implement differential protocol fixtures and server-level M6 parity tests.
- **Exit:** standalone server works with fixture portal and an authorized real portal; protocol parity passes.

### A3 — Android TV core vertical slice

Implementation is on `a3-android-tv-core`; acceptance remains open. See [A3 verification](A3-VERIFICATION.md).
- [ ] Connect UI to real API. Portal/profile selection, Home, Live TV, Movies, Series, details, EPG and search.
- [ ] Play authorized live/movie/episode with Media3 via session API; resume, seek, stop/release, reconnect, favorite and watch updates.
- [ ] Add persisted client connection, loading/empty/error/offline states and WebSocket reconnect/resync.
- **Exit:** from fresh setup to playback and restart/resume on Chromecast without mock data; user accepts remote and visual behavior.

### A4 — Complete Android TV features
- [ ] Everything, exclusions, sorting, local and portal favorites, watch history, collections, watched hierarchy, continue watching, watch next.
- [ ] Catch-up where provider supports it; downloads and recordings with persistent jobs, progress, cancel/retry and offline-source playback from the server.
- [ ] Implement Local Library sources/scans/index and media playback.
- [ ] Implement the four approved Settings sections.
- [ ] Add validated YouTube features and explicitly report unsupported pairing/playback/SponsorBlock capabilities.
- **Exit:** all applicable mockup workflows pass against real APIs; no simulated actions presented as working.

### A5 — Android TV release qualification
- [ ] Real-device soak, disconnect/reconnect, simultaneous profiles/clients, cancellation, restart, sleep/wake, storage migration and security checks.
- [ ] Production APK build/signing, installation instructions and reproducible server deployment.
- [ ] User acceptance of visuals, interaction and playback; document limitations.
- **Exit:** Android TV accepted before desktop implementation begins.

### D1 — Desktop integration and qualification
- [ ] Create Tauri shell using same web-ui; implement desktop player adapter and qualify native video path on Linux/Windows.
- [ ] Desktop keyboard/mouse navigation, focus restoration, resizing, fullscreen and DPI; reuse server APIs without duplicating business logic.
- [ ] Verify all Android-delivered workflows where applicable; repeat media and YouTube/SponsorBlock capability tests on each desktop platform.
- [ ] Package installers and document deployment, runtime dependencies and limitations.
- **Exit:** visual/interaction parity and successful native desktop playback, user acceptance; legacy clients retained.

## 12. Test strategy and quality targets

Targets below are proposed engineering budgets, not measured results. Adjust only after reviewing real-device traces and user feedback.

| Area | Acceptance |
| --- | --- |
| UI fidelity | Playwright compares every approved screen/dialog with frozen current references; capture actual TV and desktop views and manually review fonts, focus, layout, overlays and scaling. |
| Remote responsiveness | Target p95 key-to-focus paint under 100 ms on target Chromecast; no lost/double presses, focus traps or unexpected jumps during long repeat sequences. |
| Scrolling | Aim for display-refresh-rate interaction with no sustained visible stutter; verify populated catalog/shelves and bounded memory. |
| Playback | Hardware decoding where device/codec supports it; test 1080p and supported 4K inputs, startup, seek, buffering, tracks, subtitle rendering, aspect, fullscreen and audio sync. |
| Protocol | All existing Python/Rust regression suites plus new differential fixtures and authorized smoke tests; no unapproved request differences. |
| API/storage | Contract tests, permissions, isolation, migration, idempotency, cancellation, stale events, restart and partial failures. |
| Transfers/library | Restart queue, scan unavailable roots, range/seek playback, cancellation, removal without accidental deletion. |
| Reliability | Extended real-device session and channel switching with stable memory, no orphaned playback leases and no unreleased provider links. |

CI: keep the current Rust checks and existing Python regression suite; add server-only build/test and generated contract checks; shared UI type-check/build and Playwright tests; Android build/lint/instrumentation; desktop matrix only when D1 starts. Emulator and synthetic media are suitable for CI, not a substitute for Chromecast and native desktop playback acceptance. Never put real portal credentials or production data in CI.

## 13. Immediate next tasks

1. Establish baseline and freeze the approved mockup and protocol tests.
2. Implement A1 using fixture data; do not wait for the full server to validate interaction.
3. Document the measured A1 results and approve the frontend/platform choice.
4. Implement the Rust server/API and real Android TV vertical slice.
5. Keep desktop work deferred until Android TV acceptance.

Keep [architecture](ARCHITECTURE.md), [roadmap](ROADMAP.md), [requirements](REQUIREMENTS.md) and the [README](../README.md) in sync as implementation proceeds. Retain historical milestone verification records.

### Platform references

- [Media3 on Android TV](https://developer.android.com/media/media3/ui/androidtv)
- [Media3 surface selection](https://developer.android.com/media/media3/ui/surface)
- [Android WebView security](https://developer.android.com/privacy-and-security/risks/insecure-webview-native-bridges)
- [Tauri 2 documentation](https://v2.tauri.app/)
- [Axum documentation](https://docs.rs/axum/)
