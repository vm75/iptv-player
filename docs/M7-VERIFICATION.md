# Historical M7 verification

Status: implementation in progress; production acceptance has not been reached.

This record describes the retired Slint desktop prototype at commit `a6ccf8a30839f9f0ea004d748f552eb847dd7e1a`. Commands and pending acceptance checks below document that milestone. For current work, see the [Android TV-first plan](ANDROID-TV-FIRST-IMPLEMENTATION.md) and [GTK reference](DESKTOP.md).

## Implemented before retirement

- Added `apps/desktop-slint` with a Slint shell and workspace membership.
- Added a shared `iptv_core::portal_settings::PortalSettings` type with plain JSON loading, Secret Service keyring-reference lookup, private atomic file writes, keyring-backed saving, and provider `Config` conversion.
- Added a Slint portal settings editor for portal URL, MAC, profile, serial and device IDs; saving retains hidden advanced settings from the existing record.
- Refined the Slint shell with grouped navigation, a restrained purple active indicator, clearer action emphasis, and consistent surface spacing. Portal settings now centers within the current window, scrolls its fields while keeping actions visible, and can be dismissed with its close button, Cancel, or a click outside the dialog.
- On WSL, Slint startup defaults `LIBGL_ALWAYS_SOFTWARE=1` before renderer initialization unless the user explicitly sets the variable. Native Linux leaves the renderer environment unchanged.
- The Slint navigation sidebar scrolls independently. Startup attempts to connect when the existing portal settings file is present, matching GTK startup behavior.
- Home can also load the profile's cached Resume and Continue Series rows without a live connection; profile checks discard stale offline Home updates.
- Slint account IDs now use the same endpoint-and-MAC key as GTK and the existing database. A failed connection keeps the selected account/profile scope so cached categories and titles remain browsable offline. Category navigation and selection show cached data first, skip refresh for already-synced categories, and refresh/merge when connected. Global search updates from the local database while typing and ignores stale query results.
- Reused the GTK-style `iptv_core::artwork::ArtworkCache` for selected-title previews and asynchronous Home row artwork, with its 256 MiB disk budget, 8 MiB per-image cap and negative-cache behavior. Requests and decode run off the UI thread; decoded images are limited to 480×480 while preserving aspect ratio and displayed with contain fit. Home artwork updates incrementally and ignores stale profile results.
- Movies and TV Series now use a virtualized three-column poster grid with server artwork. Visible poster delegates request images lazily; lookup, download and decode run off the UI thread. The in-memory catalog image set is capped at 40 entries while the shared disk cache remains in effect. Stale category generations and profile/account results are ignored. Category and filter changes reset the grid to the top, while row updates preserve its scroll offset.
- Slint startup opens the existing `library.sqlite` path, preserves the existing `portal.json` path, and creates a private Unix data directory.
- The Connect action resolves a profile through the existing library API and sends `Command::Connect` to the shared core worker.
- On connection, the UI requests Live TV categories; category selection requests channel rows and commits the response to the existing library. Movies and TV Series navigation also requests provider categories and selects the corresponding content kind for category queries. Catalog panes now expose Everything and profile-scoped Favorites; those scopes query cached visible data first and synchronize unsynced categories when online. Quick filtering is local and case insensitive over the loaded catalog rows. Category management registers provider categories in the library and can hide or restore them per profile.
- Global Search queries the active profile's cached library locally while text is edited; latest-query checks prevent stale results, and no portal calls happen per keystroke. Results are grouped by Live TV, Movies and TV Series with local type filters and a visible-category sync coverage indicator. Results retain stable IDs and support favorite, watched, download/record and collection actions.
- TV Series rows now open a real episode view backed by cached `SeriesStatus`; when online it first requests `Command::SyncSeries` and then displays refreshed results. The view includes an All seasons filter and per-season selection. Episodes expose play, favorite, watched, mark-through and download actions, while the view supports next unwatched, series and season watch-state changes, whole-series and season downloads, artwork preview and explicit refresh. Episode details and richer hierarchy presentation remain incomplete.
- Movie details now label saved-position playback as Resume / Play and provide Restart, which clears the profile-scoped saved watch state before playback. Movie and series detail views can add to the currently open collection.
- Live TV now keeps channel playback embedded beside the category and channel panes and offers previous/next channel actions against the profile's cached channel order.
- Selecting a Live TV channel loads EPG through `Command::Epg`; the pane shows now/next titles, current-program progress, and upcoming schedule rows. Guide status distinguishes loading, current, stale/refresh-failed, and unavailable. Offline requests return cached guides with stale status; the schedule refresh action is explicit and the progress indicator advances while the guide is open.
- Settings exposes a profile-scoped auto-next preference; at episode EOS the player queries the shared library for the next unwatched episode and starts it when the preference is enabled. A stop or newer playback request invalidates an in-flight auto-next result.
- The video player and embedded Live TV view can toggle the Slint window's fullscreen state.
- Escape closes the topmost Slint modal, or exits fullscreen when no modal is open. The key is captured only for those active states; otherwise normal widget/text-input key handling continues.
- Player views expose Retry, which reissues the last valid channel/movie/episode selection through the normal shared playback path.
- Slint playback controls now include −10/+30 second seek, playback rate steps from 0.5× to 2×, Fit/Stretch/Fill aspect selection, and audio/subtitle track selectors with subtitle-off support. Seek and skip retain the selected rate; aspect choice is stored as a profile preference. Interactive validation is still pending.
- Home loads profile-scoped Resume and Continue Series results from the shared watch-state service, sorts by recency, and shows cached server artwork, episode context, resume progress and a Resume action. Episode rows resolve through the shared core episode selection; the Slint player restores saved VOD/episode positions after GStreamer reports the stream ready. Artwork details remain available from a selected-title preview.
- Favorites refreshes the active portal's live and VOD favorites alongside local profile bookmarks. Watch History combines recent VOD/episode history and the separately tracked live history.
- Profiles lists, creates, renames and deletes inactive profiles within the selected portal account. Since consolidated M7.1, profile switching reuses the portal connection; the selected stable ID and compatibility name are saved for startup.
- Collections lists the active profile's collections, opens a collection by stable ID, supports creating one, adding catalog items to the open collection, removing members, and reordering through the shared library API; creation rejects blank names and is profile-scoped.
- Downloads/Recordings opens the existing persistent transfer manager once, scopes queue listing/actions to the connected account, enqueues movie downloads/live recordings from catalog rows and episode/series downloads from series details, supports stop/retry and confirmation before removal, and shuts the manager down before the portal worker.
- Catalog rows carry stable IDs and profile-local favorite/watched state; the favorite and watched actions persist changes through the library and update visible indicators.
- Added the Slint 1.19.1 renderer setup and GStreamer 0.25 GL/EGL sink. The GPU path imports decoded GL textures through Slint's borrowed OpenGL texture API with a one-sample mailbox and coalesced redraws. If the GStreamer GL sink is missing or Slint/GStreamer context interop fails, the adapter uses a CPU path: `videoconvert`/`videoscale`, letterboxed 1280×720 RGBA frames, a one-frame dropping appsink and a coalesced pixel-buffer mailbox. Frame size and stride are bounded and tested. Runtime rendering and fallback activation are not yet verified.
- Added basic Live TV and movie playback from catalog, search and personal rows. Stream resolution and session acceptance use the shared core worker; the player records timed watch checkpoints and handles pause, stop, seekable VOD seeking, per-profile volume/mute, EOS and errors. Live streams cannot seek. Profile switch, reconnect and shutdown stop playback.
- Window shutdown requests worker shutdown and flushes the library store.

The pre-consolidation Slint package passed its build check and focused tests. The recorded full workspace test run predates recent Slint UI and consolidated M7.1 changes. The UI launch smoke check failed because this environment cannot open its configured X server. Neither video path nor playback has been run interactively or validated with a live portal session.

## Historical checks before consolidated M7.1

| Check | Result |
| --- | --- |
| `rustfmt --edition 2021 --config skip_children=true apps/desktop-slint/src/main.rs apps/desktop-slint/src/player.rs apps/desktop-slint/src/video_surface.rs crates/iptv-core/src/portal_settings.rs` | Passed. |
| `git diff --check` | Passed. |
| Latest `cargo check --locked --offline --workspace` | Passed after implementing the virtualized three-column movie/series poster grid. |
| `cargo build --locked --offline -p iptv-desktop-slint` | Passed. |
| `cargo test --locked --offline --workspace` | Passed with local TCP permission before the poster-grid unit test was added: 17 core + 1 ignored, 2 GTK + 2 ignored, 3 Slint, 16 library, 5 provider unit and 6 provider protocol tests. |
| `cargo fmt --all -- --check` | Failed because many pre-existing Rust files across GTK, core, library and providers are not formatted. No workspace-wide formatting was applied to avoid unrelated churn. |
| `cargo check --locked --offline -p iptv-desktop-slint` | Passed during the final workspace check. |
| Latest `cargo test --locked --offline -p iptv-desktop-slint` | Passed: renderer policy, local catalog filtering, three-column grid grouping, bounded artwork decode, grouped search results, coverage labels and CPU frame bounds (8 total). |
| `cargo test --locked --offline -p iptv-core -p iptv-library` | Passed: 16 core and 16 library tests; 1 FFmpeg-dependent core test ignored. |
| `cargo test --locked --offline -p iptv-providers --lib` | Passed: 5 provider unit tests. |
| Latest `cargo clippy --locked --offline --workspace --all-targets` | Passed with warnings in core, library and GTK; no warnings in `iptv-desktop-slint`. |
| `gst-inspect-1.0 glsinkbin` | Passed; installed GStreamer OpenGL plugin provides `glsinkbin`. |
| `gst-inspect-1.0 videoscale` and `gst-inspect-1.0 videoconvert` | Passed; CPU fallback elements are installed. |
| `gst-launch-1.0 -q videotestsrc num-buffers=1 ! videoconvert ! videoscale add-borders=true ! video/x-raw,format=RGBA,width=1280,height=720,pixel-aspect-ratio=1/1 ! fakesink` | Passed; the bounded scale/conversion caps negotiated and produced a test frame. |
| `target/debug/iptv-desktop-slint` with an isolated `XDG_DATA_HOME` | Could not launch: winit could not connect to the configured X server. |

The user confirmed that `LIBGL_ALWAYS_SOFTWARE=1 cargo run --locked -p iptv-desktop-slint` launches under WSLg. Startup now applies that default automatically when it detects WSL; the responsive dialog and shell polish compile, but have not been visually verified in this environment.

## M7.1 consolidated implementation — local validation pending

- Account/profile transitions clear the visible models and cached frontend rows and invalidate outstanding UI result generations.
- Same-account profile switching preserves the existing portal connection or offline state, persists the selected name and reloads Continue Watching immediately.
- Startup resolves the saved local profile and requests its cached Home before portal authentication completes. Home uses one artwork-aware loader for online and offline navigation.
- Connection requests are serialized in the UI, and saved portal changes initiate an account transition. The sidebar identifies the portal host and connectivity state.
- Offline Everything/Favorites does not attempt remote synchronization. Online synchronization checks scope and category generation before issuing further requests, and a shared core test covers cancellation after one committed category. An already in-flight provider request may finish.
- Navigation no longer lets delayed collections, favorites/history or offline category results force a previous screen back into view.
- Added a reusable sidebar with inline profile switching, a compact mode, persisted collapse preference, and a single scrollable navigation area including management links. Profile CRUD is serialized against profile/account switching. The collapsed state is saved on normal exit in a Slint-only layout file.
- Account management now preserves previously selected accounts in independent saved credential files while keeping the selected account in the GTK-compatible `portal.json`. Add, select, edit active, and confirmed removal work through shared core services. Removing an account retains its cached catalog, profile state and downloads.
- Moved portal/profile callbacks and scoped view reset into dedicated modules. Credential reads/saves for opening, adding/selecting/removing a portal, switching profiles, and connection startup run off the UI thread. Profile mutations are serialized.
- Window logical size, maximized state, and sidebar state are restored; fullscreen/minimized dimensions do not replace the normal window size. X11 window position is also saved/restored when the X11 environment is detected; placement remains compositor-managed on Wayland.
- Profile switches clear retry selection, fullscreen, playback models and end the prior watch session using its original session identity. The selected profile ID is persisted alongside its compatibility name on selection and before active rename, so a failed post-rename settings write cannot create a new empty profile on Slint restart.
- Saved account archives require the keyring if the source credential used it; no silent plaintext downgrade when switching accounts. Legacy settings without a profile ID are still accepted.
- Local profile switching and CRUD are available as soon as the cached profile resolves, while portal authentication is pending. Connection completions are account-scoped and cannot be discarded by a same-account profile change.
- CPU/GPU frame mailboxes reject samples from superseded profile scopes. Cached category refresh does not clear a user's already-selected items.
- Added generation, saved-account switch/failure, cross-account stable-profile restoration, cancellation and layout preference regression tests. Build, tests, approved mockup image inspection, display testing and live portal verification were not possible in the editing environment; do not count this increment as M7.1 acceptance. GTK is unchanged.

### Responsive shell follow-up

The user's local screenshot showed oversized/clipped Live TV content and stretched sidebar/category rows at a high display scale. The shell now bounds the sidebar and main viewport separately, uses fixed navigation row heights and elided labels, selects Fluent dark widgets, and switches Live TV between browsing and player/guide panes on narrow logical windows. Wide windows keep the three-pane arrangement. Playback and catalog behavior are unchanged. Recheck at the actual WSLg display scale; no local rendering was available when this fix was authored.

### M7.1 visual foundation

The approved individual Home and Live TV PNGs were inspected. Slint remains the frontend; no renderer or framework replacement is required to express these layouts. Production components now share a dark theme and custom keyboard/pointer-accessible controls. Navigation uses original line icons, a bottom connection badge, an icon rail on narrow logical windows, and a full-width-label profile popover that works in both compact and expanded modes. The user can temporarily expand the rail even on narrow windows. Existing VOD/series control strips scroll when their actions cannot fit. The catalog uses the existing three-poster grouping at wide sizes and a virtualized single-card list on narrower windows, without changing catalog actions. Home renders only real Continue Watching items as an adaptive portrait-artwork grid; progress is obtained from saved playback duration and omitted if unknown. Live TV uses compact category and channel rows, selection states and a separate player/guide pane, with a narrow-window browse/player toggle.

The target is the reference composition, not reproduction of illustrative mockup artwork or fabricated category counts. Existing playback and account data remain authoritative. The source changes are not a rendered acceptance result.

Test logical window sizes 640×360, 800×450, 1024×600, 1280×720, 1600×900 and 1920×1080, including normal/150%/200% display scale where available. Check sidebar scrolling, focus/Enter activation, profile selection, Home grid wrapping, artwork aspect ratio, resume progress, channel selection, favorite/record actions, and player/guide visibility. Test using actual authorized catalog data, plus an empty profile. Verify the Home and Live screenshots against the approved reference files. For diagnosing WSLg scaling only, an explicit `SLINT_SCALE_FACTOR=1` run can be compared with the native scale; do not force global 1× scaling in production.

### Local M7.1 verification (required before acceptance)

Run the backend and workspace checks; no new Cargo dependencies or lockfile changes are required.

```sh
cargo check --locked --workspace
cargo test --locked --workspace
cargo run --locked -p iptv-desktop-slint
```

Use a copied data directory or backup for destructive profile/credential tests. Never run GTK and Slint simultaneously against the same production transfer queue.

- [ ] Existing `portal.json` (plain JSON or keyring marker), database, profile selection and Continue Watching load without migration or data loss.
- [ ] Profile switching, including while authentication is pending, neither reconnects the account nor shows previous-profile artwork, cached rows, video, retry identity, history, favorites, collections or exclusions.
- [ ] Profile creation rejects blank/duplicate names; rename retains history and active ID across restart; deletion confirms and rejects the active profile.
- [ ] Add and switch two authorized portal accounts; edit credentials; switch back to each saved profile; remove inactive and active saved accounts with confirmation; local cache and downloads remain intact.
- [ ] On connection failure, continue browsing cached categories, search and Home; selecting offline Everything/Favorites does not issue a sync.
- [ ] During an online catalog sync, switch profiles and accounts; subsequent obsolete requests stop and stale completions never update the new scope.
- [ ] Resize, maximize, collapse sidebar, close and relaunch; normal size and sidebar restore, X11 position restores when supported, Wayland placement is compositor-controlled.
- [ ] Close during normal playback and during a pending network connection. Final watch checkpoint is committed under the original session; portal cleanup is bounded; no old profile retry selection remains.
- [ ] Launch the existing GTK package separately with the active settings and data. GTK does not manage Slint's inactive saved-account archive.

Status: consolidated M7.1 implementation is present in production code. These checks are pending local execution, not reported as passed.

## Outstanding acceptance work

- Run backend and workspace checks after future implementation changes.
- Run the application and validate startup, profile isolation, connection, category browsing, shutdown and persistence.
- Exercise Home resume and next-episode playback against a portal account, including saved-position restoration and episode metadata resolution.
- Verify consolidated M7.1 account/profile CRUD, migration, stable active-profile restoration, cancellation on profile change and category exclusion behavior across browsing/search. See the checklist below.
- Add episode details and visually validate the movie/series poster grid at small and large window sizes.
- Validate the EPG cache/freshness states, progress timing and schedule presentation against an authorized portal.
- Manually verify global search grouping, type filters and coverage indicators against complete and partially synced catalogs.
- Finish M5 UI parity for offline playback. Exercise season and series downloads, recording recovery and persistent transfer queue actions against real downloads.
- Validate lazy catalog artwork loading and eviction while scrolling large catalogs; Home, poster grid and selected-title preview now show cached server artwork.
- Complete player parity: embedded subtitles. Manually verify CPU fallback activation, Escape dismissal/fullscreen behavior, track selection, live/VOD, speed/aspect controls, auto-next playback and rendered frames on X11 and Wayland.
- Expose remaining language, sorting, window and diagnostics preferences; verify keyboard/focus behavior, large catalogs, offline operation, existing databases and keyring entries.
- Complete the dependency/license review, Debian and Arch setup documentation, and manual verification checklist from the M7 implementation plan at the commit cited above.
- Keep GTK available until parity and user verification are complete; no cutover has occurred.

## Portal configuration parity (M7.1)

The Slint portal editor must expose all user-editable fields in the shared
`PortalSettings` model. Local `profile_id` is managed by the profile selector,
not entered as a credential.

| Group | Settings |
| --- | --- |
| General | Portal URL, MAC, profile, serial, device ID, device ID 2 |
| Device emulation | MAG520 / STBEmu, signature, prehash, HW version 2, ADID |
| Protocol and compatibility | Timezone, portal user agent, HW version, image version, portal version, media user agent |

Manual acceptance (use a test account and non-production fixture values):

- Open Portal settings; expand Advanced settings. Verify all fields are visible,
  scrolling works in a small window, and device credentials are masked.
- Save and reconnect a portal using MAG520 and non-default overrides. Reopen
  settings and verify every entered value is retained.
- Edit only the profile name, then reopen and check all other settings remain.
- Disable MAG520, save, reopen and re-enable it; provisioning fields remain.
- Clear a nonempty optional override and verify the provider default is restored.
- Add a new portal; advanced credentials and overrides start blank. Cancel;
  reopen the current portal and confirm its stored settings are intact.
- Switch between saved portals, restart the app and check each account has its
  own saved values. Check the active portal is still readable by GTK.
- Submit an invalid URL or MAC and verify the existing validation error is
  shown without replacing the saved portal.

Run `cargo test --locked -p iptv-desktop-slint` and
`cargo test --locked -p iptv-core` before marking this gate verified.


## M7.1 continuous-resize acceptance (responsive refactor)

The production shell now uses horizontal layout negotiation for the sidebar and
content, with proportional, bounded pane sizing and reusable draggable dividers.
Drag the expanded sidebar divider, category divider, or the wide Live TV player
divider; double-click a divider to return its ratio to the default. Ratios are
session-local; existing saved window size and collapsed-sidebar preferences are
unchanged. The remaining flexible pane receives the available space. The Live TV
video area is bounded by window height as well as width. Home poster columns
reflow, and movie/series reflow retains the prior viewport offset rather than
resetting it to the top (the exact first visible title may change with columns).

The visual CI script now opens each production fixture once, resizes the same
native window from 1280×720 to larger and smaller sizes and back, checks captured
window dimensions, and uploads screenshots and startup logs. This is an
automated smoke test, not visual approval or a live portal test.

Required before M7.1 sign-off:

- [ ] Drag window edges continuously in both dimensions, maximize and restore;
  panes and grids must resize in the existing window without relaunch or clipping.
- [ ] Drag each divider and double-click to reset; shrink and grow after moving
  dividers. The icon rail remains usable at narrow sizes.
- [ ] Resize from 1920×1080 down to 640×360 and back with Home, Live TV, Movies
  and TV Series open; use 100%, 150% and 200% native scaling where supported.
- [ ] Check catalog scroll, selected item and keyboard focus during reflow; check
  Live TV playback continuity and the compact browse/player toggle.
- [ ] Verify dialogs and action controls remain reachable at the minimum size.
- [ ] Review rendered screenshots against approved mocks and repeat the same
  resize checks under WSLg and native Windows. Compare responsiveness with GTK.

Status: source changes committed, CI and interactive acceptance pending. Do not
mark M7.1 accepted solely on the basis of a successful build or screenshot run.
