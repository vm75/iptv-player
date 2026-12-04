# M7 — Production Slint desktop UI implementation plan

Status: implementation in progress; the Slint shell, shared portal settings, saved-portal startup connection, cached offline browsing, category management, Home artwork and episode resume, cached series episode view, selected-title artwork preview, initial player controls and first EGL/GStreamer playback path are underway, but production acceptance is not met. See [M7 verification](M7-VERIFICATION.md).
Target: Linux desktop first (including native Wayland and X11). Android TV and terminal are later deliverables. Slint is the selected desktop framework, not a mandatory framework for every future frontend.

This plan supersedes the former M7 mockup / M8 framework-spike / M9 desktop sequence. Implement directly in the production workspace, not a standalone mockup or throwaway demo. M1–M6 are reported implemented; preserve their behavior and rerun the existing verification suite. Existing documentation does not record all earlier manual sign-offs, so do not retroactively change verification evidence.

## Consolidated delivery milestones

The five delivery milestones below group the detailed engineering phases in section 6. The detailed acceptance requirements remain unchanged.

| Delivery milestone | Scope |
| --- | --- |
| M7.1 | UI foundation, profile and account transitions, cached startup and shell layout; implementation present, local verification pending |
| M7.2 | Catalog, discovery and watch management |
| M7.3 | Playback and player integration |
| M7.4 | Management, settings and UI polish |
| M7.5 | Comprehensive verification and user acceptance |

The original twelve phase numbers in section 6 refer to engineering phases, not the consolidated delivery milestones. GTK remains available through M7.5 acceptance.

## 1. Repository baseline and decisions

Inspected main branch: workspace members are `crates/iptv-providers`, `crates/iptv-library`, `crates/iptv-core`, and `apps/desktop` (package `iptv-desktop`). Default members already exclude the GTK desktop. Keep these names unless a concrete dependency boundary requires a new crate.

| Existing implementation | M7 treatment |
| --- | --- |
| `iptv-providers` Stalker transport and identity profiles | Reuse; no protocol rewrite |
| `iptv-library` SQLite catalog, profiles, watch state, collections, preferences and transfers | Reuse schema and query semantics; migrations only when justified |
| `iptv-core::Store`, `Command`, `Event`, `worker_with_store`, `sync_catalog` | Wrap with typed application use cases; preserve existing worker, cancellation and transactional semantics |
| `iptv-core::playback` | Extend existing PlaybackEngine, status, preferences and errors only where necessary; do not create competing API |
| `iptv-core::artwork`, `epg`, `transfers` | Reuse caches, EPG and transfer manager |
| `apps/desktop/src/player.rs` | Extract GTK-independent session orchestration and GStreamer pipeline; replace gtk4paintablesink presentation |
| GTK catalog, personal, series, portal_settings, playback_controls, transfers and main | Audit and port behavior, not widgets; retain reference frontend temporarily |
| `library.sqlite`, `portal.json`, keyring references, downloads and artwork | Preserve paths, account/profile identity and compatibility; no reset. Slint retains inactive saved portals as separate credential files; the active `portal.json` remains the GTK-compatible source of truth. |
| Python `stalker-tui` branch/client | Keep as reference; do not replace until parity and authorized portal checks pass |

Resolve a design terminology ambiguity: local profiles currently share a portal account/catalog and have distinct history, local favorites, exclusions, collections and preferences. Preserve that model; account/portal switching is separate. The sidebar profile selector lists local profiles and identifies their portal/account. Account-level portal favorites and downloads remain shared within an account; do not silently make them profile-specific. Any change to the profile/account data model is separate scope.

Design decisions: dark neutral surfaces, restrained violet accent, persistent collapsible sidebar with top profile selector, minimal Home showing only Continue Watching, original server artwork without forced landscape crops or external metadata/artwork services. All approved screen layouts are the visual baseline, not pixel-exact specifications. Exact dimensions and spacing below are proposed implementation defaults. M5 transfers and M3 collections/portal favorites are required despite not being prominent in approved storyboards.

## 2. Architecture and dependency rules

```text
Slint desktop (Rust controller + .slint views)
  | typed commands / queries / events; frontend mapping
  v
iptv-core (application facade, playback orchestration, presentation data)
  |                       |
  v                       v
iptv-library            iptv-providers
  SQLite                  Stalker
  ^
  | playback progress / transfer metadata
  |
playback engine contract (iptv-core)
  ^
  | implemented by
iptv-playback-gstreamer (new, only if extraction warrants)
  |
  +-- desktop Slint video adapter (renderer-specific)

Future Ratatui --> same Rust facade + separate player surface/engine
Future Android TV --> same Rust facade, platform bridge if necessary
                    + Android playback adapter (engine chosen later)
```

- Core, provider and library must never import Slint, GTK, Ratatui, GStreamer rendering types, JNI or window handles. The GStreamer adapter must not depend on Slint/GTK. Rendering and application control are separate; do not pass frames through the shared command/event API.
- No generic cross-toolkit widget abstraction, REST server, duplicate SQLite store, duplicate portal worker or alternate persistence format. Use existing Tokio runtime/channel patterns. Slint model types, images, callbacks and UI event loop stay in the frontend.
- Extract reusable business rules currently embedded in GTK handlers into core; retain presentation-only navigation, filter text, focus, scroll position, pane sizes and dialog state in frontend.
- Shared operations take explicit profile/account and stable typed content identity (kind plus parent season/show IDs for episodes). Avoid row index identities, raw provider JSON in the view, ephemeral stream URLs as IDs, and unscoped caches.
- Introduce a small facade around existing Store/PortalSender, transfers and playback coordinator; return typed DTOs for catalog pages, coverage, categories, details, watch progress, guide, profiles and capabilities. Prefer existing domain structs when sufficient. Expose request-scoped results and committed change events, with structured safe error categories. Do not rewrite Command/Event wholesale.
- UI callbacks enqueue intent and return immediately; workers handle I/O, database queries and image decoding. Post owned results to Slint via invoke_from_event_loop or Weak::upgrade_in_event_loop; create/mutate ModelRc on UI thread. Use weak component handles, bounded work queues, cancellation and account/profile/view/session generations to discard stale completions. Coalesce high-frequency player/transfer events.
- Shared paths/config/secret-store interfaces should not assume GLib or desktop filesystem layout; desktop adapter preserves existing XDG paths and permissions. Future Android supplies its own data directory and secret storage.
- Profile switch flushes prior progress under original profile, stops/cancels playback and view jobs, updates active profile, and reloads scoped views. Same-account switch reuses catalog and connection. Account switch reconnects; stale results cannot alter the new account; account-owned queue stays correctly scoped.
- Core tests run with default workspace members on a machine without GTK/Slint/GStreamer development packages. Inspect cargo tree for forbidden dependencies. Optional Android ARM64 compile check of shared crates early (NDK setup documented); no Android GUI or bridge required for M7.

## 3. Proposed file layout and migration strategy

Keep existing GTK application runnable during migration. Initially create `apps/desktop-slint` (package `iptv-desktop-slint`) and add it to workspace members, not default-members. Use shared production data and services; never run two frontends against the same active recording/download worker or migrate the same live DB concurrently. Use temporary data directories in tests. Once M7 acceptance passes, make Slint the canonical `iptv-desktop` package, retire GTK or move it out of normal workspace builds as a clearly documented legacy reference. Preserve git history, Python reference and regression tests; port applicable GTK tests first.

```text
crates/iptv-core/src/
  application/          # facade, DTOs, view queries, profile/session orchestration
  playback.rs           # existing contract; compatible extensions
  artwork.rs, epg.rs, transfers.rs, store.rs
crates/iptv-playback-gstreamer/  # proposed engine adapter
  src/{lib,pipeline,source,bus,session}.rs
apps/desktop-slint/
  Cargo.toml
  build.rs              # slint-build compilation
  src/
    main.rs             # composition root, runtime, paths, shutdown
    controller/         # action dispatch, response mapping, per-feature controllers
    models/             # DTO -> Slint rows; paged/virtual models
    navigation.rs
    settings.rs         # desktop window/layout settings and platform adapters
    video/              # texture/CPU adapter, resource lifetime and fallback
    tests/
  ui/
    app.slint
    theme/{tokens,typography}.slint
    components/        # sidebar, buttons, cards, lists, panes, status, dialogs
    screens/           # home, live, movies, movie-details, series, series-details,
                       # player, search, favorites, history, collections, transfers,
                       # categories, profiles, portals, settings
  assets/              # licensed icons/fonts only; no fake poster catalog
docs/
  M7-IMPLEMENTATION.md
  M7-VERIFICATION.md   # create during implementation
```

Names are proposed, not existing paths. Split crates only when necessary. Choose a stable Slint release compatible with workspace Rust MSRV, pin matching slint/slint-build versions and lockfile; explicitly select a Linux windowing/renderer combination that supports the chosen video import path. Document Debian and Arch prerequisites, required GStreamer plugins and optional acceleration plugins, FFmpeg/FFprobe, Secret Service and fallback. Keep the existing desktop command working until cutover. Review Slint license for intended distribution (GPLv3, royalty-free desktop with required attribution, or commercial as applicable), record chosen terms and required notices before release. Android TV eligibility under royalty-free terms is not assumed. Review GStreamer plugins, FFmpeg build and icon/font licenses separately.

References (verify APIs against pinned versions):
- Slint Rust API: https://docs.slint.dev/latest/docs/rust/slint/
- Slint model/thread guidance: https://docs.slint.dev/latest/docs/rust/slint/struct.ModelRc
- Slint video example: https://github.com/slint-ui/slint/tree/master/examples/gstreamer-player
- Slint OpenGL texture example: https://github.com/slint-ui/slint/tree/master/examples/opengl_texture
- Slint licensing: https://slint.dev/pricing
- GStreamer OpenGL: https://gstreamer.freedesktop.org/documentation/additional/design/opengl.html
- Existing [requirements](REQUIREMENTS.md), [architecture](ARCHITECTURE.md), [desktop verification](DESKTOP.md), [M6 evidence](M6-VERIFICATION.md).

## 4. Playback architecture (critical early gate)

Existing GTK Player owns playbin, gtk::Picture/Label, GLib timers/bus watches, session ownership, pending resolve, retry, watch checkpoints and preferences. Extract orchestration from widget callbacks, not merely replace the sink. Inventory current public methods, media headers/user agent, session acceptance/Finish handshake, source and offline URI handling, actual played-time accounting, seek/track restoration, preferences, cancellation, retry and auto-next behavior. Preserve units (existing PlaybackEngine uses seconds) and thresholds (10 s checkpoints, 30 s history minimum, 90% watched); use typed durations or explicit units in new DTOs.

Pipeline: preserve playbin and existing network/decoder behavior initially. Replace gtk4paintablesink with a renderer-independent output target supplied at composition root. Prefer GPU-backed GStreamer GL frames / EGL interop with a Slint renderer that supports borrowed textures and rendering notifier; evaluate official example against actual pinned crate versions. This is a candidate, not a claim of zero-copy or universal driver compatibility. Retain each GstSample/texture until GPU rendering finishes, synchronize producer/consumer correctly, use bounded latest-frame mailbox, handle stride/format/color space, pixel aspect, orientation and display aspect; release textures on renderer teardown or context loss. Ensure subtitles are composited correctly and controls paint over the video. No UI thread blocking on pipeline state changes, decode or GPU waits; do not transfer frames via UI events per sample.

Fallback: bounded CPU appsink path with correctly mapped frame stride, owned pixel buffer, frame dropping and explicit renderer capability diagnostics. Measure it; do not silently label CPU rendering as GPU zero-copy. Support common 720p/1080p streams; only claim 4K/HDR or accelerated paths actually measured. Use existing GStreamer decoder selection and track controls. If GPU path fails and CPU path misses target quality, pause rollout at gate and review renderer/engine alternatives with user; no automatic switch to another player or framework.

Use one playback owner per active session. Live preview and fullscreen reuse the session/surface rather than starting a second stream; navigate away according to existing stop/retain behavior, explicitly documented. Cancel pending playback on profile switch/stop, finish accepted portal links exactly once including failures, ignore old bus callbacks via generation IDs, prevent duplicated audio/auto-next. Network/source failures retain one eligible automatic fresh-link retry, then manual retry. Offline saved file uses local path, not a portal link. Shutdown order: stop requesting new work, cancel/finish current session, flush watch state, finalize recordings and transfer state, drain portal cleanup within existing bounded timeout, then destroy UI/runtime.

## 5. Design system and screen contracts

Proposed desktop baseline: 1200x760 minimum reference layout (support smaller windows with adaptive panes), dark near-black background, charcoal surfaces, violet active/focus color, neutral muted text, 4/8 px spacing scale, consistent 6–10 px corner radius. Use accessible contrast and scalable fonts; no decorative banners, gradients or unnecessary animations. Keep artwork original proportions with contain fit; poster slots may use a consistent reserved size without cropping, with neutral placeholder when absent. Use server image URLs via ArtworkCache; bound decoded image memory and prefetch visible rows only. No third-party artwork lookup.

Sidebar: Home, Live TV, Movies, TV Series, Search, Favorites, Watch History, Collections, Downloads/Recordings, Categories/Profiles/Portals/Settings as appropriate (management can be grouped). Profile selector always visible at top including collapsed mode with tooltip/accessible label; active profile/account and connection state; add/manage actions. Persist collapsed state, window layout and last profile using appropriate settings. Maintain consistent back navigation, keyboard focus, Tab/arrow navigation, Enter activation, Escape dismissal/fullscreen exit, context menus and accessible labels. Avoid keyboard shortcuts intercepting text editing.

| Screen | Production behavior and acceptance |
| --- | --- |
| Home | Only Continue Watching; recency-ordered eligible movies/episodes/next episode from shared watch logic; server art, title, episode label, progress/resume; movie-only Mark watched action removes completed movies from Continue Watching; empty state, no hero/recently added/recommendations. |
| Live TV | Resizable independently scrolling categories/channels/player+EPG panes; Everything and Favorites, counts, local instant filter, sort, logo, favorite action; current/next and available upcoming EPG, stale/loading/empty states; click tunes, fullscreen, previous/next respecting exclusions. |
| Movies | Category pane plus virtual/paged poster grid (optional compact list); Everything, Favorites, quick filter, sort provider/name asc/desc/recently added, favorites first; favorite/watched indicators and context actions; refresh/coverage state. |
| Movie details | Server image, available synopsis/year/cast/director and other actual metadata, play/resume/restart, favorite, collection and download actions; manual movie completion is available only from Continue Watching; no invented metadata. |
| TV Series | Same catalog components and scope rules as Movies; show watched/caught-up/progress; open details without starting playback. |
| Series details | Server artwork and metadata, seasons/episodes with watched/favorite/progress, next unwatched/resume, mark/unmark episode/season/series and mark-through, refresh hierarchy, download episode/season/series; new episodes remove caught-up status. |
| Video player | Embedded/fullscreen, play/pause, stop, seek/skip where seekable, volume/mute, speed, aspect, track/audio/subtitle selection, next/previous, retry and loading/error/status; live channel/episode sidebar; no unsupported seek on live. |
| Global search | Separate from current view filter; across visible Live/Movies/Series, grouped results and incomplete coverage indication, opens item details or tunes; canceled old requests cannot replace results. |
| Favorites | Profile-local favorites by kind with distinct portal favorites actions/status; favorites pinned in applicable sorted views; no mutation of portal favorites when changing local favorites. |
| Watch history | Recently watched and separately recently tuned; resume and next episode actions; preserve short-session and completion semantics. |
| Collections | Create/rename/delete/reorder, add/remove members and play/browse; local profile scope; no portal mutation. |
| Downloads/recordings | Persistent queue/progress, cancel/retry, stop/save live recording, offline playback, remove confirmation; account scope; preserve existing file naming, concurrent download + recording and restart behavior. |
| Category management | Per-profile/per-kind hide/restore, counts and filter; changes affect Everything/search/derived views without deleting data/history; immediate refresh. |
| Profile management | Create, rename, switch, delete inactive with existing confirmation; duplicate only if safe semantics specified (do not copy credentials/history implicitly). |
| Portal management | Add/edit/select account as supported by existing storage, validate/save offline/connect/retry, preserve generic/MAG520 and keyring handling; if multiple saved portals require new persistence, design compatible migration first. |
| Settings | Profile playback preferences (language, autoplay, volume, mute, aspect), catalog sort; application theme/layout and diagnostics; redact credentials; no unsupported controls. |

Catalog rules across views: virtual Everything per kind, dedup by scoped IDs, exclusions apply consistently (including derived views), favorites first with deterministic secondary sort, distinguish provider added time from local first seen, partial sync indication. Quick filter updates as edited using cached/local data only; debounce expensive queries and apply latest generation. Global search may request explicitly initiated refresh but never per keystroke portal calls. Use paging/virtualized row models, including poster rows rather than thousands of instantiated Image components. Preserve focused item ID and scroll anchor on model updates where possible.

## 6. Execution milestones and acceptance gates

Complete in order; each phase is a production increment with tests, reviewable commits, a brief verification report and known limitations. Do not mark a phase complete on compilation alone.

### M7.1 — Design and framework baseline (approved)
- Record Slint selection, desktop-first scope, approved screens and later TV/TUI independence (this document).
- Use the [approved mockup index](design/mockups/README.md) and its four original design images once imported; the individual Home and Live TV mocks take precedence over storyboard panels. The index identifies the imported binary files. Textual contracts remain authoritative for behavior; do not fabricate assets.
- Exit: user-approved direction and Slint selection; documentation committed.

### M7.2 — Audit and shared application API
- [ ] Map every GTK action/module to existing core/library calls and parity test; inventory M6 results and outstanding manual verifications.
- [ ] Capture baseline test results and representative latency/memory/playback metrics using actual hardware; record environment and versions.
- [ ] Extract reusable GTK-dependent business logic, configuration/secret access, lifecycle and typed details/query models into framework-independent layers; preserve storage and protocol behavior.
- [ ] Test request cancellation, stale events, account/profile isolation, transactional updates, sync partial failures and local-only filtering.
- Exit: default-member builds/tests without GUI dependencies; GTK reference still works; facade integration tests cover all major operations; no destructive migration.

### M7.3 — Production Slint shell and video foundation (blocking technical gate)
- [ ] Add real Slint production package, matching build dependencies, event loop/controller, theme, navigation, connection bootstrap and diagnostics.
- [ ] Extract GStreamer engine and session controller; implement Slint video adapter with bounded queue and explicit fallback.
- [ ] Wire real profile/account, live channel and VOD selection using existing provider; show embedded surface and fullscreen overlay, tracks/subtitles, seek/resume, cleanup, offline file.
- [ ] Run on actual X11 and Wayland sessions; document native versus XWayland path, GPU/decoder/renderer, resolution/FPS, CPU/GPU/RSS/dropped frames and fallback behavior. Test resize, fullscreen and rapid switching.
- Exit: real end-to-end playback, correct overlays, no duplicate audio/session leaks, no regression versus GTK reference on same hardware. If blocked, resolve before expanding UI; do not accept simulated playback or external-only player as final desktop UI.

### M7.4 — Sidebar, Home, profiles and portal bootstrap
- [ ] Implement reusable navigation, profile selector, connection states, persisted preferences and real Continue Watching.
- [ ] Implement profile CRUD and portal settings/save/connect/retry, migration-safe paths, account/profile switching invalidation.
- Exit: switching profiles updates all scoped models without cross-profile leaks, restarts retain profile and resume data, Home has only approved content, no fake artwork.

### M7.5 — Catalog components and Live TV
- [ ] Build shared category list, filter/sort toolbar, virtual list/grid, status and favorite controls.
- [ ] Wire Live TV, Everything sync, cached browsing, EPG and player pane; independently resizable/scrolling panels; keyboard and mouse operations.
- Exit: cached/offline state, exclusions, favorites pinning and coverage correct; live playback/channel switching/guide work on authorized portal; no API call per filter edit.

### M7.6 — Movies and movie details
- [ ] Reuse catalog components, load visible server artwork asynchronously, real details query and all actions including download.
- Exit: large catalog smooth, selection stable, resume/restart, Continue Watching-only manual movie completion, favorite and metadata correct, partial/offline states work.

### M7.7 — Series and episodes
- [ ] Implement seasons/episode model, progress, next-episode logic, hierarchy refresh and mark-through/batch watched actions.
- [ ] Implement download scopes; preserve behavior when episodes discovered later or partial refresh fails.
- Exit: correct known hierarchy, resume across seasons, caught-up invalidation, batch and individual actions, no unintended playback when selecting series.

### M7.8 — Complete player UX
- [ ] Finish shared controls, overlay auto-hide/focus, channel/episode navigation, tracks, subtitles, rate/aspect, reconnect and error actions.
- [ ] Ensure full M4 parity including preferences, auto-next, actual playing interval tracking, profile switch and close cleanup.
- Exit: pass every M4 manual verification item with Slint; compare playback metrics against baseline, record device limits.

### M7.9 — Search, personal library and collections
- [ ] Global search, favorites (local vs portal), watch history/recently tuned, collections CRUD/reorder and content actions.
- Exit: cross-screen changes appear promptly; excluded data hidden, not deleted; profile and portal semantics unchanged.

### M7.10 — Transfers, category management and settings
- [ ] Port M5 downloads/recording/offline UX and remaining category/portal/profile/settings/diagnostics actions.
- [ ] Verify transfer queue persistence, account separation, recovery/retry and finalize-on-close; no deletion without confirmation.
- Exit: M3/M5 behavior parity and all management flows, including missing-dependency guidance, work without GTK.

### M7.11 — Performance, visual/accessibility polish and packaging
- [ ] Compare all screens to approved design contracts; fix inconsistent typography, spacing, artwork sizing, keyboard/focus and resize behavior.
- [ ] Measure representative large catalogs, scrolling/filter, artwork memory, startup, stream switching and prolonged playback; tune based on data.
- [ ] Document Debian/Arch setup, release build, runtime plugin discovery, licenses/notices, migration/rollback and diagnostic instructions.
- Exit: acceptance targets below met or exceptions explicitly approved; no GTK runtime dependency in Slint build.

### M7.12 — Regression, user acceptance and cutover
- [ ] Port/retain existing authorized portal and offline GTK tests so production Slint suite exercises equivalent paths.
- [ ] Run full M1–M6 plus M7 suite; manual verification on actual desktop. Include every screen and feature, not just mockup fidelity.
- [ ] Test clean install and upgrade from copied existing DB/settings/downloads; verify no loss of state; retain old frontend until acceptance.
- [ ] Record evidence and open issues in M7-VERIFICATION.md; request user verification, only then switch canonical iptv-desktop package/docs and retire GTK from normal build.
- Exit: user-approved production desktop, parity or better than previous desktop and reference functionality, no unapproved regressions, reproducible build and rollback documented.

## 7. Test and performance strategy

Existing commands to run from workspace root (see M6-VERIFICATION.md for prerequisites):
```sh
cargo test --locked
cargo test --locked --workspace
uv run --no-sync python -m unittest discover -s tests -q
cargo test --locked -p iptv-core transfers::tests::captures_http_movie_hls_episode_and_live_recording -- --ignored --exact
cargo test --locked -p iptv-desktop transfers::tests::plays_saved_episode_from_downloads_with_portal_disconnected -- --ignored --exact
cargo test --locked -p iptv-desktop portal_smoke::authorized_portal -- --ignored --exact --nocapture
```
During coexistence these desktop commands target the GTK reference; add equivalent Slint tests under iptv-desktop-slint and update commands at cutover. Use existing fixture and authorized environment variables; never commit credentials, signed URLs, raw portal responses or personal data. Use synthetic data only for automated tests, never as production screen data.

New tests:
- Core facade: profile/account generation, id collision, paging/filter/sort with favorite tie-break, exclusions, committed change events, errors, partial refresh and cancellation; application API usable without UI.
- Persistence: copied legacy DB, data migration/rollback, secret-store fallback, resume/collections/download paths and profile preference preservation.
- Playback contract: fake engine deterministic tests for accepted/abandoned link cleanup, retry budget, stale EOS, auto-next, watch thresholds, local files, cancellation and shutdown. GStreamer fixture test for actual media, rendered sample and lifecycle; Slint video tests where display/GPU available.
- UI controller: intent mapping, loading/error/empty states, stale responses, focus restoration; test real models using fixtures; compile .slint components and run display-backed integration tests where possible.
- Manual: repeat full M4/M5 and M6 authorized portal checklist (generic and MAG520 modes when provisioned). Real server logos/posters and missing/bad images, partial guide, network interruption, quick switches, offline playback, 1x/HiDPI, window resize, fullscreen, keyboard only. Test X11 and Wayland; do not claim Windows/macOS support without validation.
- Security: no new credential exposure, preserve private directory/file modes, no auth leakage to artwork hosts, sanitize logs, reject unsafe paths/schemes and never execute provider shell strings.

Proposed measurable targets; calibrate against recorded M6 baseline and reference hardware rather than treating untested targets as results:
| Metric | Target / measurement |
| --- | --- |
| Quick filter | p95 local result update <=150 ms for 50k cached items after input debounce; zero portal requests per edit |
| UI responsiveness | no blocking database/network work on UI thread; scroll target 60 FPS on reference display, measure frame times and jank |
| Catalog/thumbnail memory | virtual rows; fixed decoded-image cache budget (start 128 MiB), no unbounded growth when browsing 50k items |
| Video | sustain representative 1080p30/60 where source/device supports, measure 4K separately; no worse than baseline materially; report dropped frames/CPU/GPU/RSS, not only decode capability |
| Frame queue | bounded to latest 1–3 frames depending on renderer synchronization; stale generation ignored |
| Channel switching | measure p50/p95 for at least 20 switches on same stream set; no material regression from GTK baseline |
| Stability | 2 h mixed live/VOD playback plus repeated 50 switches, fullscreen/resize and profile changes; no increasing retained sessions/frames, crashes or duplicate audio |
| Shutdown | existing bounded portal cleanup (~5 s) and committed final watch/recording state; document any failures |

Record hardware, OS, display backend, stream/container/codec characteristics, resolution, package versions, tests passed/failed/skipped and redacted logs. Set concrete hardware-specific thresholds after baseline measurement, review exceptions with user. Performance targets are not currently verified.

## 8. Risks and mitigations

| Risk | Mitigation / gate |
| --- | --- |
| Slint GPU texture integration or Wayland issues | M7.3 early production gate; pin backend, measure CPU fallback, review alternatives if targets fail |
| GTK lifecycle logic lost during extraction | Baseline behavior map, deterministic engine/session tests, retain GTK until parity |
| Unbounded UI updates or large grids | virtual/paged models, bounded cache/queues, coalescing and latest-generation results |
| Profile/account leaks | typed scoped IDs, cancellation/generation checks, shared profile/account semantics and tests |
| Missing M5/collections functionality | explicitly included screens and parity gate |
| Existing data/credentials/recordings lost | reuse paths and schema, backup and copied-data migration tests; no dual active workers |
| License ambiguity | desktop license decision and notices before release; verify Android TV separately before distribution |
| Future Android incompatibility | no GUI/renderer dependencies in core; configurable paths/secret storage; early core cross-compile if NDK available |
| Framework replacement cost | preserve typed application API and design contracts; visual widgets/rendering adapters are replaceable, not portable by magic |

## 9. Out of scope and follow-on milestones

- M8: Android TV design and implementation (remote focus, 10-foot UI, device/launcher/lifecycle, codecs and stream tests). Reevaluate Slint Android/TV support and license; reuse shared core and useful Slint components if viable. Alternative native UI/Media3 remains possible. Do not require desktop GStreamer or Slint to build Android core.
- M9: terminal frontend (Ratatui/Crossterm candidate; separate player output or mpv IPC as documented). No thumbnail/video widget requirement, shared watch state/commands and capability-aware controls.
- No phone app, web app, external metadata/subtitle service, new provider protocol, or cross-device synchronization in M7 unless separately approved. Existing subtitle tracks remain supported.
- No standalone mockup, generated poster dataset, new UI framework evaluation as a separate phase, or full rewrite of existing M1–M6.

## 10. Definition of done

M7 is done only after all phase exits pass or user explicitly approves documented exceptions; all approved screens and M1–M6 functionality are available in the real Slint desktop; tests and authorized portal verification are recorded; startup/settings/storage upgrade and rollback are demonstrated; shared crates compile without GUI dependencies; playback is reliable on target Linux environment; build/install/license docs are updated; and user accepts the desktop implementation. A future frontend should replace widgets, platform glue and video surface only, not require rewriting protocol, persistence, catalog or watch-state behavior.
