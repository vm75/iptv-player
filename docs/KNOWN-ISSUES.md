# Known issues and deferred work

A4 is accepted for progression on December 9, 2026. The owner reported most workflows validated and CI successful, with the following exceptions deferred. This is a living backlog for both production clients. Do not report an issue as fixed until its applicable verification passes.

| ID | Observation | Follow-up |
| --- | --- | --- |
| A4-K01 | Some channels fail in the browser but play on Android TV. | A5.7 hardening: investigate codec/container, HLS, relay and decoder behavior; record representative failures and supported browser/media combinations. Consider a desktop wrapper only if necessary after investigation. |
| A4-K02 | Android TV and browser screens do not always match the mockup. | A5.3 UI fixes: inventory discrepancies and align with the mockup. |
| A4-K03 | Navigation needs fixing on most screens in both clients. | A5.3 UI fixes: inventory navigation/focus/Back and scroll restoration problems; correct shared behavior and platform-specific input as needed. |
| A4-K04 | Some movies and shows have missing thumbnails. For the cases checked, both the cached portal catalog and detail records lack artwork, so the clients have no image URL to fetch. | A5.7 hardening: assess fallback artwork for titles without a source. Investigate relay, cache, and rendering failures for titles with a supplied URL. |
| A4-K05 | Only one client can stream at a time. | A5.7 hardening: A4 fixture confirms the server rejects a second grant during active playback; investigate server lease policy and authorized provider concurrency limits. Do not assume provider restriction or bypass it. |
| A4-K06 | Browser navigation history was empty. | A5.2a integrates browser Back/Forward with route and focus restoration; acceptance pending browser regression and manual verification. |
| A4-K08 | The configured Stalker provider does not supply channel logos. Unambiguous iptv-org matches now provide cached fallback logos. | The authorized portal matched BBC News HD and CNN International. BBC ONE (UK-HD) used the text fallback. Check matching for provider country and quality suffixes. |
| A4-K09 | Server connection requires manually entered tokens; owner wants passwords. | Design password-based login with secure password storage, rate limiting, TLS and revocable sessions; avoid requiring users to copy bearer tokens. Internal session credentials may still be needed. |
| A4-K11 | AMC HD video was intermittently black or partially obscured on the Chromecast in the inset and fullscreen. The playback clock advanced and the same channel played in Chromium. | Check Media3 surface composition and clipping across inset/fullscreen transitions on the device. |
| A4-K12 | Some portal program titles show entity fragments such as `#039;` and `amp;` in the Live TV guide. | Inspect the cached EPG title and normalize provider text before rendering. |
| A4-K13 | Browser playback setup was reported at 537 ms for a successful lease. | Use the [server performance trace](ANDROID-TV.md#server-backed-browsing-and-playback) to measure portal lock wait, provider link resolution, and SQLite work on the affected deployment. |
| A5.1-K01 | The four-action YouTube video dialog can clip the Back button in the browser. At 1440 px the dialog clipped the left edge and the center of the button did not receive clicks. Escape still closed the dialog. | Allow the footer actions to wrap and test the ordinary video dialog at browser and TV widths. |
| A5.1-K02 | Opening YouTube from the Android TV sidebar can focus the filter and open the on-screen keyboard over the feed. Back dismisses the keyboard. | Place initial focus on a browse control and keep the filter reachable by the remote. |
| A5.1-K03 | SmartTube F-Droid opens correctly on Chromecast, but the selected video remained unwatched in Stalker TV after returning. | Trace the Android handoff acknowledgement and watched update when SmartTube takes focus. |

The [shared UI regression suite](../apps/web-ui/tests/a3-server.spec.ts) has four failures reproduced before and after the catch-up download change. The fixture cannot locate the movie Resume and Series watched controls, matches two channel favorite buttons, and receives live video bounds before the expected fullscreen command. Reconcile the fixture expectations with the current controls and verify the native fullscreen command order.

The [TV fixture’s Back test](../apps/web-ui/tests/tv.spec.ts) times out waiting for the Movies filter. The timeout leaves keyboard dismissal and catalog focus restoration unverified by that test.

The [mockup visual comparison](../mockup/tests/visual.spec.ts) captures the Catch-up guide but times out later while opening the season download dialog. It looks for the exact label “Download season” and the mockup includes the season number in that control’s label.

See [A4 acceptance](A4-VERIFICATION.md#acceptance), [A3 remaining release checks](A3-VERIFICATION.md#remaining-release-verification), and [roadmap](ROADMAP.md). See the [A5.1 validation record](A5.1-VERIFICATION.md#deployment-validation--december-9-2026) for the YouTube checks.
