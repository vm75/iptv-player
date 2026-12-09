# A3 — Android TV core vertical slice

Base: `36a6684` (A0, A1 and A2 accepted). Branch: `a3-android-tv-core`.

**Status: implementation under verification; not accepted.** Do not merge or begin A4 until the automated checks and owner device acceptance are recorded.

## Build and setup

Use the prerequisites and ADB instructions in [Android TV](ANDROID-TV.md).
From the A3 branch:

```sh
npm --prefix apps/web-ui ci
npm --prefix apps/web-ui test
apps/android-tv/gradlew -p apps/android-tv :app:assembleDebug :app:lintDebug
cargo build --release --locked -p iptv-server
cargo run --release --locked -p iptv-server -- "$HOME/.config/iptv-server/server.json"
```

For Rust/Python regression, differential and synthetic portal checks see
[A2 verification](A2-VERIFICATION.md#verification).
The Android TV Actions workflow produces the `android-tv-debug` artifact
containing the APK and SHA-256 checksum. Use the artifact from the verified
implementation commit, not a cancelled or older run.

For Chromecast acceptance, configure the Rust server to bind to loopback.
Expose it through a trusted HTTPS reverse proxy that forwards Authorization and supports WebSocket Upgrade
on /api/v1/events; use a DNS name and certificate trusted by Android. Do not
expose the plain HTTP API to the LAN or disable certificate validation. The
proxy must not log bearer tokens or signed media URLs. Direct media requests
go from the TV to the authorized provider, not through the API proxy.
Provision a unique client token in the private server configuration per
account/profile; use a disposable profile and authorized media. Never put
credentials or signed URLs in screenshots, logs, or source control.

```sh
adb connect TV_IP:5555
adb devices -l
adb -s TV_IP:5555 install -r apps/android-tv/app/build/outputs/apk/debug/app-debug.apk
adb -s TV_IP:5555 shell am start -n org.stalker.tv/.TvActivity
```

Use the device's actual ADB port; a signing-key mismatch requires a matching
build or uninstall (which clears saved grants).

## Chromecast acceptance

Record source commit, APK SHA-256, device model, Android/WebView version,
display configuration, portal type and observed results. Do not record secrets.

- [ ] Fresh install: add HTTPS server URL, descriptive grant label and
  provisioned token. Verify account/profile identity and restart persistence.
  Invalid token, untrusted TLS and unreachable server must fail clearly.
- [ ] Add two profiles using Settings → Profile Management within one saved grant.
  Switch via the sidebar or Settings, verify selection survives restart, and verify
  separate Home, history, resume, watched state and category visibility. Favorites
  are shared for that portal. Verify another portal never sees those favorites,
  and another grant cannot select a profile it does not own.
- [ ] Connect on an empty database. Verify the server fills Live TV, Movies
  and TV Series in the background and the app remains usable. Verify real
  titles, manual refresh and empty/loading/error states. Test filtering, Load more
  and global Search against indexed real titles. Hide and restore a category
  with Edit categories and check another profile keeps its own visibility.
- [ ] Verify posters and logos where the portal provides them. Check the inset
  plays without transport controls and follows channel focus. Select a channel
  for fullscreen and press Back to return to the same preview and focused row
  without reopening playback. Check rapid tuning and the program guide.
- [ ] Open a movie's real details and toggle its local favorite and watched
  state. Check grid focus advances title-to-title, long-press opens favorite actions,
  and the passive heart fills and changes color on the card and details.
  Verify visible video, pause, seek and stop. From Forward 10 seconds, press
  Right twice to reach Mute and Settings. Press Up to seek and Down to return
  to Settings. Restart app and server and confirm resume.
- [ ] Open a previously unvisited series and verify seasons and episodes load automatically.
  Reopen it and verify the cached hierarchy appears without another provider fetch.
  Test explicit Refresh episodes, choose a season and episode. Verify
  visible video, stop, then resume from history/Continue Watching. Check episode identity
  and the profile's server-side watch state.
- [ ] Select a sidebar item with the D-pad and verify focus moves into the
  section. On Home, hold center on a movie in Continue Watching and an episode
  in Watch Next. Mark each watched and check that the next eligible episode
  appears without changing another profile.
- [ ] Play and pause for longer than the lease timeout while connected; verify
  checkpoints maintain ownership. Switch/exit and verify the lease closes
  and another authorized client can open one. Hard-kill and confirm idle expiry.
- [ ] Disconnect Wi-Fi and reconnect; confirm offline indication, WebSocket
  reconnect/resync and server-backed state updates. Test playback Retry,
  sleep/wake, background/foreground, audio tracks and subtitles.
- [ ] Compare the server-backed screens with the approved mockup and A1
  captures. Confirm remote activation, keyboard dismissal, exact Back focus,
  scrolling and embedded/fullscreen surfaces; carry forward outstanding A1
  performance, device and stability checks.
- [ ] Verify that deferred YouTube, downloads and Local Library are not
  represented as successful simulated operations.

For portals that return HTTP media or artwork, the grant's explicit unencrypted
provider media and artwork option in Settings → Portal Management permits it.
Server API traffic still requires HTTPS.
This exposes media traffic to the network and should only be enabled where
necessary. Provider-side URL revocation remains an A2 documented exception.

## Performance re-verification

With existing portal favorites, open Movies → Favorites and TV Series → Favorites. Verify portal titles appear on the first open, repeated opens use the cache, the two categories share one VOD refresh, and Refresh favorites reflects changes made on the portal. Confirm the server remains responsive and other accounts cannot see these favorites.

Use the release server and latest APK. Record cold versus warm Home and page-load times, time to first frame for live, movie and episode, and server CPU while idle and during catalog sync. Navigate back to Home and through categories repeatedly; verify cached reads avoid provider traffic, and favorite/watch changes still invalidate the affected pages. Confirm the category editor has no search field. Capture sanitized `slow API:` lines when a page or playback stalls; do not capture bearer tokens or media URLs. The current cache and query changes have not been benchmarked against the owner's portal or accepted on the physical TV.

## Verification record

- Browser fixture tests remain separate from server-backed TV tests.
- The A3 Playwright tests exercise the native message contract using synthetic
  responses and player state, not real Android decoding.
- A local check of the provisioned MAG520 portal resolved a movie lease, read a
  partial MP4 response over HTTP with the content user agent and byte-range
  headers, and closed the lease. A cached poster returned JPEG over HTTP.
- On the local library, Watch History returned in 52 ms after the history
  query update, compared with about 4.5 seconds before the update. The server
  committed catalog snapshots in the background while cached reads continued.
- On the connected Chromecast, a movie and an episode from Watch Next
  produced advancing 1080p buffers on the visible video layer.
  One live channel labeled 4K produced advancing buffers in fullscreen and
  in the inset. Its decoded buffer was 1920×1088. The bundled 4K HEVC
  fixture also produced advancing buffers in both layouts.
  Injected D-pad events moved from Forward 10 seconds
  to Mute, Settings, and the seek bar, then back to Settings.
- [A2 server regression on intermediate A3 commit](https://github.com/vm75/iptv-player/actions/runs/48185609512): passed.
- Final-commit CI, APK and physical Chromecast acceptance: not yet recorded.
- A3 uses a separate server-backed React screen composition built from the
  existing UI components and CSS. Exact visual/remote parity requires device
  confirmation.
- No A4 implementation or desktop migration is included.

### Catalog ordering

- [ ] In Live TV, Movies and TV Series, test All, a regular category and Favorites using A–Z and Z–A. Test Last update in Movies and TV Series; in Live TV test channel number ascending and descending, with unnumbered channels last within each group. Confirm Sort and Pin favorites appear in the top toolbar alongside Refresh and List view. With favorites pinned, verify both groups follow the selected sort; uncheck Pin favorites and verify favorite badges remain while all titles sort together. Load additional pages and check for duplicates or ordering jumps. Check remote navigation and Back focus. Confirm no catalog latency or CPU regression. Last update tracks changes observed by the server, with added/first-seen fallback.
