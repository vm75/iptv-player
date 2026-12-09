# Known issues and deferred work

A4 is accepted for progression on December 9, 2026. The owner reported most workflows validated and CI successful, with the following exceptions deferred. This is a living backlog for both production clients. Do not report an issue as fixed until its applicable verification passes.

| ID | Observation | Follow-up |
| --- | --- | --- |
| A4-K01 | Some channels fail in the browser but play on Android TV. | Investigate codec/container, HLS, relay and decoder behavior; record representative failures and supported browser/media combinations. Consider a desktop wrapper only if necessary after investigation. |
| A4-K02 | Android TV and browser screens do not always match the mockup. | Inventory discrepancies; defer comprehensive alignment until the issues are identified. |
| A4-K03 | Navigation needs fixing on most screens in both clients. | Inventory navigation/focus/Back and scroll restoration problems; correct shared behavior and platform-specific input as needed. |
| A4-K04 | Some movies and shows have missing thumbnails. For the cases checked, both the cached portal catalog and detail records lack artwork, so the clients have no image URL to fetch. | Assess fallback artwork for titles without a source. Investigate relay, cache, and rendering failures for titles with a supplied URL. |
| A4-K05 | Only one client can stream at a time. | A4 fixture confirms the server rejects a second grant during active playback; investigate server lease policy and authorized provider concurrency limits. Do not assume provider restriction or bypass it. |
| A4-K06 | Browser navigation history is empty. | Integrate application navigation with browser history and verify Back/Forward without breaking Android Back or focus restoration. |
| A4-K08 | The configured Stalker provider does not supply channel logos. Unambiguous iptv-org matches now provide cached fallback logos. | The authorized portal matched BBC News HD and CNN International. BBC ONE (UK-HD) used the text fallback. Check matching for provider country and quality suffixes. |
| A4-K09 | Server connection requires manually entered tokens; owner wants passwords. | Design password-based login with secure password storage, rate limiting, TLS and revocable sessions; avoid requiring users to copy bearer tokens. Internal session credentials may still be needed. |
| A4-K10 | The full Firefox production suite can time out waiting for the refreshed video list after opening YouTube. The handoff opens the expected tab. | Investigate the difference between the full run and the isolated handoff test. |
| A4-K11 | AMC HD video was intermittently black or partially obscured on the Chromecast in the inset and fullscreen. The playback clock advanced and the same channel played in Chromium. | Check Media3 surface composition and clipping across inset/fullscreen transitions on the device. |
| A4-K12 | Some portal program titles show entity fragments such as `#039;` and `amp;` in the Live TV guide. | Inspect the cached EPG title and normalize provider text before rendering. |
| A5.1-K01 | The four-action YouTube video dialog can clip the Back button in the browser. At 1440 px the dialog clipped the left edge and the center of the button did not receive clicks. Escape still closed the dialog. | Allow the footer actions to wrap and test the ordinary video dialog at browser and TV widths. |
| A5.1-K02 | Opening YouTube from the Android TV sidebar can focus the filter and open the on-screen keyboard over the feed. Back dismisses the keyboard. | Place initial focus on a browse control and keep the filter reachable by the remote. |
| A5.1-K03 | SmartTube F-Droid opens correctly on Chromecast, but the selected video remained unwatched in Stalker TV after returning. | Trace the Android handoff acknowledgement and watched update when SmartTube takes focus. |

See [A4 acceptance](A4-VERIFICATION.md#acceptance), [A3 remaining release checks](A3-VERIFICATION.md#remaining-release-verification), and [roadmap](ROADMAP.md). See the [A5.1 validation record](A5.1-VERIFICATION.md#deployment-validation--december-9-2026) for the YouTube checks.
