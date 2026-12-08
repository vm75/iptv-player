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
cargo build --locked -p iptv-server
cargo run --locked -p iptv-server -- "$HOME/.config/iptv-server/server.json"
```

For Rust/Python regression, differential and synthetic portal checks see
[A2 verification](A2-VERIFICATION.md#verification).
The Android TV Actions workflow produces the `android-tv-debug` artifact
containing the APK and SHA-256 checksum. Use the artifact from the verified
implementation commit, not a cancelled or older run.

The Rust server binds loopback. Expose it to the Chromecast using a trusted
HTTPS reverse proxy that forwards Authorization and supports WebSocket Upgrade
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
- [ ] Add a second scoped grant; switch via the sidebar or Settings and verify
  portal/profile, favorites and watch history do not leak between grants.
- [ ] On an empty database open each of Live TV, Movies and TV Series.
  Refresh categories, select an authorized category, then Refresh category.
  Verify real titles and empty/loading/error states. Test filtering, Load more
  and global Search against indexed real titles.
- [ ] Select a channel: check Media3 video/audio, program guide, rapid channel
  changes, fullscreen and Back. Test D-pad, long lists, focus and scroll.
- [ ] Open a movie's real details and toggle its local favorite and watched
  state. Play, pause, seek and stop. Restart app and server; confirm resume.
- [ ] Open a series, Refresh episodes, choose a season and episode. Play and
  stop, then resume from history/Continue Watching. Check episode identity
  and the profile's server-side watch state.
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

For portals that only return HTTP media, the grant's explicit unencrypted
direct-media option permits playback; server API traffic still requires HTTPS.
This exposes media traffic to the network and should only be enabled where
necessary. Provider-side URL revocation remains an A2 documented exception.

## Verification record

- Browser fixture tests remain separate from server-backed TV tests.
- The A3 Playwright tests exercise the native message contract using synthetic
  responses and player state, not real Android decoding.
- [A2 server regression on intermediate A3 commit](https://github.com/vm75/iptv-player/actions/runs/48185609512): passed.
- Final-commit CI, APK and physical Chromecast acceptance: not yet recorded.
- A3 uses a separate server-backed React screen composition built from the
  existing UI components and CSS. Exact visual/remote parity requires device
  confirmation.
- No A4 implementation or desktop migration is included.
