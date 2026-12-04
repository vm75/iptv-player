# Roadmap
M1 — Backend foundation: shared core, typed commands/events, database migrations, regression tests. Validated by user.
M2 — Catalog and series: Everything synchronization, exclusions, search, sorting, persisted seasons/episodes, metadata and artwork cache. Validated by user.
M3 — Personalization: history, resume, next episode, watched hierarchies, profiles, favorites, collections. Implementation committed; awaiting milestone verification.
M4 — Playback: engine abstraction, controls, tracks, EPG and lifecycle. Implementation ready for [desktop portal verification](DESKTOP.md#m4-playback-verification).
M5 — Downloads and recording: persistent queues, VOD/episodes, live recording and offline playback. [Verified](DESKTOP.md#m5-downloads-and-recording).
M6 — Backend acceptance: Python parity or better, security, regression and authorized portal tests. [Verified](M6-VERIFICATION.md).
M7 — Production Slint desktop UI: approved visual designs, modular application API, early real GStreamer rendering gate, complete desktop feature parity and user acceptance. See [detailed implementation plan](M7-IMPLEMENTATION.md). No standalone prototype.
M8 — Android TV design and implementation; reuse shared Rust core, evaluate Slint TV suitability and playback on target hardware.
M9 — Terminal frontend; reuse shared Rust core, independent of graphical frontend.
Do not replace the Python client until fixture parity and live authorized portal tests pass.
