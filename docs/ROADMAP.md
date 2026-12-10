# Roadmap

## Current direction

A0–A4, A5.1 and A5.2 are accepted. Android TV and browser are the production clients: one shared React/TypeScript interface, Rust server and API, with platform adapters for playback, input and credentials. The browser is the desktop client. Retain GTK and Python as runnable references; Slint and the old native desktop milestone sequence are retired.

Use the approved mockup as the visual baseline. Develop common features once in the shared UI and test both clients. Browser automation is the primary rapid feedback loop; real Android TV tests remain necessary for remote input and Media3 playback.

## Accepted milestones

- A0/A1 — baseline, contracts and Android TV feasibility ([record](A0-A1-VERIFICATION.md)).
- A2 — Rust server foundation and protocol parity ([record](A2-VERIFICATION.md)).
- A3 — Android TV core workflows ([record](A3-VERIFICATION.md)).
- A4 — browser foundation and shared production UI ([record](A4-VERIFICATION.md)).
- A5.1 — YouTube subscriptions, device authorization, external playback and profile watched flags ([record](A5.1-VERIFICATION.md)).

- A5.2 — remaining core features, profile-specific YouTube, password login, catch-up and transfers ([record](A5.2-VERIFICATION.md)).

## Remaining milestones

| Phase | Scope |
| --- | --- |
| A5.2a | Global parental PIN and session-scoped adult channel access; persistent Watch Next opt-out and latest watched action; unified profile favorites with portal union. [Verification](A5.2a-VERIFICATION.md). |
| A5.3 | Rebranding as Media Hub (`media-hub`), refresh fixes, full Stalker configuration, containerization (native Cargo and Docker/Podman including rootless), and playback hardening (browser compatibility, missing artwork and authorized concurrency). |
| A5.4 | Local Library — server-local folders organized for Jellyfin, including multiple libraries and existing folder metadata/artwork; scan and play from both clients. No Jellyfin server dependency. |
| A5.5 | UI and navigation fixes — mockup alignment, focus, browser history, dialogs and artwork layout across both clients. |
| A5.6 | Authenticated MCP server — independent implementation and acceptance. |
| A5.7 | Conditional desktop wrapper — only if playback hardening demonstrates an unresolved need; reuse the same UI and server. Otherwise skip. |
| A6 | Release qualification: both clients, real media, recovery, security, performance and stability. |

See the [implementation plan](ANDROID-TV-FIRST-IMPLEMENTATION.md#11-milestones-and-acceptance-gates) for gates and [known issues](KNOWN-ISSUES.md) for the deferred backlog. Historical acceptance records do not imply that every release check has passed.
