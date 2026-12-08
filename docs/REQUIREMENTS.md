# Requirements

Qualify Android TV before the new desktop client. Retain the Python terminal and GTK reference clients, keep protocol and library logic UI-independent, and preserve existing live/VOD/series browsing, favorites, playback and downloads. See the [implementation plan](ANDROID-TV-FIRST-IMPLEMENTATION.md) for device gates and shared UI scope.

- Live TV, VOD and Series each have a virtual Everything category, deduplicated and respecting exclusions.
- Category exclusions apply to browsing, search, filters and derived views; never erase history or cached content.
- Quick filter updates the current view as edited, locally, without a request per keystroke. Retain global search separately. Indicate incomplete catalog coverage.
- Sort name ascending/descending, recently added, provider order; favorites always first. Provider added time and local first-seen time are distinct.
- Show thumbnails, channel logos, movie/show information and episode details; cache images asynchronously.
- Recently watched, resume movies/episodes, next unwatched episode across seasons. Record live history separately.
- Mark movie, episode, season, series watched/unwatched; marking a series affects known episodes only. Newly discovered episodes make it no longer caught up. Support mark through episode.
- Local profiles share a portal account and catalog but own history, resume, exclusions, local favorites, preferences and named custom collections. Collections do not mutate portal favorites.
- Desktop embeds video with controls, fullscreen, tracks and channel/episode sidebar. Terminal uses mpv IPC.
- Future: web subtitle discovery, cached external subtitles, language/offset settings; player-native rendering.

Verify shared behavior in core and protocol tests, preserve reference-client coverage, and qualify the production clients against the [platform acceptance gates](ANDROID-TV-FIRST-IMPLEMENTATION.md#11-milestones-and-acceptance-gates).
