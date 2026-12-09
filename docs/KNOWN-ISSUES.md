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

## A5.1 follow-up inventory

| ID | Observation | Follow-up |
| --- | --- | --- |
| A5.1-K01 | Official handoff leaves the app; return focus and native remote behavior require a physical TV check. | Verify app installation/intent resolution, Back and focus restoration; record mismatches for A5.3. |
| A5.1-K02 | TV OAuth uses an external browser or a manually entered short-lived authorization URL on a phone. | Verify usability on real hardware; consider a secure local QR renderer if needed. Do not use embedded Google sign-in. |
| A5.1-K03 | Official playback does not report progress; automated skip, undo, native TV-code pairing, watched/unwatched filtering and inferred next videos are unavailable. | See capability gates in [A5.1 verification](A5.1-VERIFICATION.md); do not simulate functionality or enable prohibited playback modifications. |
| A5.1-K04 | Channel and video lists use bounded pages and do not reproduce all mockup counters/favorites or exact player screen. | Review visual and navigation discrepancies for A5.3; account and playback capabilities must remain truthful. |

See [A4 acceptance](A4-VERIFICATION.md#acceptance), [A3 remaining release checks](A3-VERIFICATION.md#remaining-release-verification), and [roadmap](ROADMAP.md). YouTube/SponsorBlock is next; these issues do not block starting that phase.
