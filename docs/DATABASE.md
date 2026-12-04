# Database design (planned)
SQLite migrations; foreign keys enabled; transactional sync; indexes for profile/account, category membership, title and timestamps. Tables:
- portal_accounts (id, provider_type, config_reference); profiles (id, account_id, name).
- media_items (id, account_id, kind, provider_id, parent_id, title, provider_added_at, first_seen_at, availability); stable scoped identity; include parent scope where IDs are reused.
- categories (id, account_id, kind, provider_id, name); media_categories (media_id, category_id).
- metadata (media_id, source, payload, updated_at); thumbnail disk cache.
- watch_state (profile_id, media_id, position, duration, watched, last_played); watch_history (session_id, profile_id, media_id, started_at, ended_at).
- local_favorites (profile_id, media_id); portal_favorites (account_id, media_id).
- category_exclusions (profile_id, category_id); collections (id, profile_id, name); collection_items (collection_id, media_id, position).
- catalog_sync_state (account_id, scope, generation, completeness, refreshed_at); profile_preferences; downloads; subtitles; media_fts.
Everything is a query over visible category membership, not a stored duplicate list. Items in multiple categories remain visible if any included category remains. Pin favorites before chosen sort with deterministic ID tie-break. Failed or partial sync never implies removal. Preserve personalization for unavailable media. Caught-up status is derived from known episodes; unknown/incomplete episodes must not imply caught up.
