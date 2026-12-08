# Roadmap

## Reference milestones

M1 — Backend foundation: shared core, typed commands/events, database migrations, regression tests. Validated by user.

M2 — Catalog and series: Everything synchronization, exclusions, search, sorting, persisted seasons/episodes, metadata and artwork cache. Validated by user.

M3 — Personalization: history, resume, next episode, watched hierarchies, profiles, favorites, collections. Implementation committed; awaiting milestone verification.

M4 — Playback: engine abstraction, controls, tracks, EPG and lifecycle. Implementation ready for [desktop portal verification](DESKTOP.md#m4-playback-verification).

M5 — Downloads and recording: persistent queues, VOD/episodes, live recording and offline playback. [Verified](DESKTOP.md#m5-downloads-and-recording).

M6 — Backend acceptance: Python parity or better, security, regression and authorized portal tests. [Verified](M6-VERIFICATION.md).

The [M7 verification record](M7-VERIFICATION.md) documents the former desktop prototype and its test results.

## Android TV-first delivery

The [implementation plan](ANDROID-TV-FIRST-IMPLEMENTATION.md#11-milestones-and-acceptance-gates) defines the sequence from baseline and real-device feasibility through server parity, Android TV release qualification, and desktop integration. The Python terminal and GTK clients remain functional references throughout migration.

A0 is complete. A1 is accepted for progression to A2 following the owner’s Chromecast smoke test and passing automated checks; detailed [device verification](ANDROID-TV.md#chromecast-acceptance-checklist) remains outstanding. A2 (Rust server foundation and protocol parity) is next. Follow the [A0/A1 verification record](A0-A1-VERIFICATION.md) for the acceptance decision and exceptions.
