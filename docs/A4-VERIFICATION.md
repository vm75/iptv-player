# A4 — Browser Client Foundation

A4 adds a browser client for the server-backed Android TV workflows accepted in [A3](A3-VERIFICATION.md). The GTK and Python clients remain reference implementations. The browser and Android TV use the same React screens, Rust API and playback lease lifecycle.

## Build, serve and test

From the repository root:

```sh
npm --prefix apps/web-ui ci
npm --prefix apps/web-ui run build:browser
cargo build --release --locked -p iptv-server
```

Set `web_ui` in the private server JSON to the absolute path of `apps/web-ui/dist-browser`, or to a path relative to that JSON file. Start the server using the [existing deployment instructions](A2-VERIFICATION.md#configuration-and-operation). Open its HTTPS origin in a browser and use an administrator-provisioned client token. For local testing, browsers also permit a loopback HTTP origin. A reverse proxy must preserve the public Host and support WebSocket Upgrade on `/api/v1/browser/events`.

The browser connects to the origin that served the app. Grant credentials stay in session storage for the tab and survive a reload. Closing the tab normally ends the browser session. Grant metadata and selected profiles persist within those constraints. The browser uses a bearer header for REST and sends the grant in the first frame of the same-origin WebSocket. The server checks the selected profile on both transports. Android TV retains its native credential storage and bridge.

Re-run the production-browser verification against the built server and synthetic portal:

```sh
cargo build --locked -p iptv-server
npm --prefix apps/web-ui run build:browser
npm --prefix apps/web-ui exec playwright -- install chromium firefox
npm --prefix apps/web-ui run test:browser
IPTV_BROWSER_TEST_FORMAT=webm npm --prefix apps/web-ui run test:browser -- --browser=firefox
```

The test fixture requires Python 3 and FFmpeg with libx264 and libvpx. The [browser workflow](../.github/workflows/browser.yml) runs Chromium with H.264 MP4 and Firefox with VP8 WebM. The local Firefox runtime advertised no H.264 support, so it uses the WebM fixture. Run [Android TV verification](A3-VERIFICATION.md) separately for Media3 and the physical remote.

## Browser playback and input

- The browser uses its native video decoder. A stream needs a browser-supported container, codec and reachable URL. HLS and raw MPEG-TS availability depend on the browser. The browser cannot apply the provider's custom User-Agent or media headers. Test the authorized provider before relying on browser playback.
- HTTPS pages require HTTPS media. Allowing unencrypted media is available for local HTTP testing. Browser artwork requires HTTPS. The server serves the app and manages leases while streams go directly from the browser to the authorized source.
- Embedded live video starts muted so the browser can autoplay it. Select a channel to expand it within the app and use the player controls to unmute. If the browser blocks autoplay, press Play. Audio and subtitle selection depends on track information the browser exposes. A tab crash or close can leave cleanup to the server's idle lease expiry.
- Tab, Enter and mouse clicks operate the standard controls. Arrow keys use the shared focus behavior. Escape closes overlays or returns to the preceding screen. A narrow layout opens navigation from the header. Android TV continues to use native surfaces and its remote-specific focus and input behavior.

## Shared UI specification

Use the [interactive mockup](../mockup/README.md) and its current captures as the visual baseline.

- Use the shared sidebar, headings, panels, spacing, type scale, and focus indicators. Shelf rows scroll independently. On narrow browser widths, open the sidebar from the header.
- Keep view and sort controls together in the browse header. Category dialogs list available categories directly. Grid favorite hearts show state. Expose the favorite action from the card with a remote hold, long press, or browser context menu. List and detail controls remain directly actionable.
- Keep transport controls outside the Live TV inset. Expanding a channel keeps its playback session, and Back restores the channel row. Player capability controls reflect the active platform and stream.
- The backend defines catalog ordering, portal-wide favorites and profile-specific watch state. Shared screens own layout, navigation and focus. Platform adapters handle credential storage, player capabilities and device input. Exercise common workflow changes in both clients.

## Acceptance

Automated verification covers the server-served entry, grant validation, events, profiles, real browser playback and lease release against synthetic media, catalog interaction and a narrow viewport.

Local verification passed four production-browser tests each in Chromium and Firefox, 28 shared UI and Android bridge tests, nine standalone mockup tests, nine shared preview parity tests, 58 Rust tests, 31 Python tests, and both synthetic A2 server modes. APK assembly passed locally. The Rust suite skipped its opt-in transfer test.

- [ ] Open the deployed HTTPS browser application and verify grant entry, reload, profile selection, and same-origin WebSocket resync.
- [ ] Verify representative live, movie and episode streams on the supported browsers against an authorized portal. Confirm artwork, seek, tracks where available, resume, and lease cleanup. Record specific incompatible sources and browsers.
- [ ] Compare browser and Android TV screens with the mockup at the intended widths. Check mouse, keyboard, narrow navigation and the physical remote.
- [ ] Confirm A3 release checks carried forward in the [A3 record](A3-VERIFICATION.md) for Android TV.
