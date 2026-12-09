# Known issues and deferred work

A4 is accepted for progression on December 9, 2026. The owner reported most workflows validated and CI successful, with the following exceptions deferred. This is a living backlog for both production clients. Do not report an issue as fixed until its applicable verification passes.

| ID | Observation | Follow-up |
| --- | --- | --- |
| A4-K01 | Some channels fail in the browser but play on Android TV. | Investigate codec/container, HLS, relay and decoder behavior; record representative failures and supported browser/media combinations. Consider a desktop wrapper only if necessary after investigation. |
| A4-K02 | Android TV and browser screens do not always match the mockup. | Inventory discrepancies; defer comprehensive alignment until the issues are identified. |
| A4-K03 | Navigation needs fixing on most screens in both clients. | Inventory navigation/focus/Back and scroll restoration problems; correct shared behavior and platform-specific input as needed. |
| A4-K04 | Some movies and shows have missing thumbnails. | Determine whether the source lacks artwork or relay/cache/rendering fails; fix and test fallbacks. |
| A4-K05 | Only one client can stream at a time. | A4 fixture confirms the server rejects a second grant during active playback; investigate server lease policy and authorized provider concurrency limits. Do not assume provider restriction or bypass it. |
| A4-K06 | Browser navigation history is empty. | Integrate application navigation with browser history and verify Back/Forward without breaking Android Back or focus restoration. |
| A4-K07 | Channel-art text overflows Recently Opened Channels cards. | Constrain/wrap/ellipsize fallback text and verify long titles. |
| A4-K08 | The configured Stalker provider does not supply channel logos. | Investigate authorized alternative logo sources, matching, caching and fallback artwork. |
| A4-K09 | Server connection requires manually entered tokens; owner wants passwords. | Design password-based login with secure password storage, rate limiting, TLS and revocable sessions; avoid requiring users to copy bearer tokens. Internal session credentials may still be needed. |

See [A4 acceptance](A4-VERIFICATION.md#acceptance), [A3 remaining release checks](A3-VERIFICATION.md#remaining-release-verification), and [roadmap](ROADMAP.md). YouTube/SponsorBlock is next; these issues do not block starting that phase.
