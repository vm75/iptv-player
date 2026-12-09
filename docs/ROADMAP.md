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

The [implementation plan](ANDROID-TV-FIRST-IMPLEMENTATION.md#11-milestones-and-acceptance-gates) defines the sequence from baseline and real-device feasibility through server parity, the A3 Android TV slice, and the shared browser and Android TV milestones. The Python terminal and GTK clients remain functional references throughout migration.

A0 through A3 are accepted. A4 brings the A3 workflows to the browser. Subsequent feature and release milestones cover both clients. See [A0/A1](A0-A1-VERIFICATION.md), [A2](A2-VERIFICATION.md) and [A3](A3-VERIFICATION.md) for the acceptance records and [A4](A4-VERIFICATION.md) for browser qualification.
