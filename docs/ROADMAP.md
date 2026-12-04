# Roadmap
1. Foundation: workspace, protocol port, sanitized fixture and mock server tests; early libmpv rendering spike.
2. Stalker parity: generic and MAG520 auth/bootstrap, refresh, catalog, series, favorites, playback lifecycle and EPG.
3. SQLite library: migrations, reconciliation, Everything, category exclusions, incremental filter and sorting.
4. Profiles and collections, local and portal favorites, metadata and cache.
5. Watch tracking, resume, next episode, manual watched controls.
6. Ratatui frontend with external mpv IPC; parity against Python.
7. Desktop frontend with integrated playback after rendering spike.
8. Downloads parity and additional providers.
9. Android TV/phone via UniFFI and Media3.
10. External subtitle providers, smart collections, optional device synchronization.
Status: initial Rust transport only; all other phases pending. Do not replace the Python client until fixture parity and live authorized portal tests pass.
