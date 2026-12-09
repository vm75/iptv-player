# Roadmap

## Current direction

A0–A4 are accepted. Android TV and browser are the production clients: one shared React/TypeScript interface, Rust server and API, with platform adapters for playback, input and credentials. The browser is the desktop client. Retain GTK and Python as runnable references; Slint and the old native desktop milestone sequence are retired.

Use the approved mockup as the visual baseline. Develop common features once in the shared UI and test both clients. Browser automation is the primary rapid feedback loop; real Android TV tests remain necessary for remote input and Media3 playback.

## Accepted milestones

- A0/A1 — baseline, contracts and Android TV feasibility ([record](A0-A1-VERIFICATION.md)).
- A2 — Rust server foundation and protocol parity ([record](A2-VERIFICATION.md)).
- A3 — Android TV core workflows ([record](A3-VERIFICATION.md)).
- A4 — browser foundation and shared production UI ([record](A4-VERIFICATION.md)).

## Remaining milestones

| Phase | Scope |
| --- | --- |
| A5.1 — In progress | [YouTube and SponsorBlock verification](A5.1-VERIFICATION.md): official OAuth/Data API, shared browse/search, official playback handoff, manual Watch Next and segment metadata; automated and physical device acceptance pending. [Split playback experiment](A5.1-SPLIT-PLAYBACK.md): Android-first optional native engine, official browser embed and opt-in resume. |
| A5.2 | Remaining personalization, watch and collections, catch-up, downloads/recordings and settings; password-based server login; investigate stream compatibility, artwork and concurrent playback. |
| A5.3 | Consolidate identified UI, navigation, focus, browser history and artwork issues; align both clients with the mockup. Defer broad UI polish until the issue inventory is established. |
| A5.4 | Local Library — last planned feature: server-local folders organized for Jellyfin, including multiple libraries and existing folder metadata/artwork; scan and play from both clients. No Jellyfin server dependency. |
| A5.5 — conditional | Only after browser playback investigation demonstrates an unresolved need, evaluate/implement a desktop wrapper reusing the same UI and server; no separate native UI. Otherwise skip. |
| A6 | Release qualification: both clients, real media, recovery, security, performance and stability. |

See the [implementation plan](ANDROID-TV-FIRST-IMPLEMENTATION.md#11-milestones-and-acceptance-gates) for gates and [known issues](KNOWN-ISSUES.md) for the deferred backlog. Historical acceptance records do not imply that every release check has passed.
