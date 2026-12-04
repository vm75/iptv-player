# M3 — Personalization verification

From the repository root (back up library.sqlite with the app closed):

```sh
git switch main
git pull --ff-only origin main
cargo test --locked
cargo test --locked --workspace
cargo run --locked -p iptv-desktop
```

The manual Rust CI workflow can run once at the milestone gate:
```sh
gh workflow run rust.yml --ref main -f scope=workspace
```
GitHub requires the workflow to exist on the default branch; see CI.md.

## Acceptance cases
1. Play a movie briefly, stop, open Personal library > Continue watching. Play it from that view and verify resume. Watch for 30 seconds or more; it should also appear in Recently watched. Finish or reach 90%; it should leave Continue watching. Mark unwatched and verify a fresh start.
2. Tune a live channel for at least 30 seconds. It should appear in Recently tuned, not the VOD resume list.
3. Open a series, browse a season and episode, then play and stop. Verify resume from the episode row and personal library. Favorite the episode. Use Refresh progress to update the watched/resume indicators.
4. Mark an episode, a season, through an episode, and the entire series; then unmark each supported scope. Verify the next unwatched episode crosses seasons, and newly discovered episodes invalidate caught-up status. Incomplete coverage must not be labeled caught up.
5. Use Profiles to create a second profile. Verify shared catalog but independent exclusions, favorites, history, watch state, collection membership and sort. Switch back and restart to verify persistence. Rename a profile; delete an inactive disposable test profile by typing its exact name.
6. Create a collection, add catalog items and a personal library episode, reorder, play/browse, rename, remove and delete. Confirm ordinary favorites and portal favorites do not change when collections are edited.
7. Sync portal favorites with an authorized portal. Toggle one channel and sync again; verify account-wide portal favorites are independent of local favorites. Restore the channel's original portal favorite state after testing.
8. Exclude a category: personal views and Continue Series must hide titles whose only memberships are excluded. Re-enable it; local history, watch state, favorites and collections should return.
9. Restart the app and verify M1/M2 regressions: settings, browsing, global search, artwork, catalog exclusions and playback still work.

## Boundaries
GTK remains a functional harness, not the final design. Personal views show cached, visible media; excluded or unavailable media retain underlying state. Portal favorites are supported for live channels, subject to the provider's API. Series refresh is on demand; no background new-episode polling. Personal views require explicit Refresh to see current progress while open. Checkpoint/history/completion thresholds are fixed at 10s/30s/90%; catalog sort is the profile preference exposed in GTK. Playback controls and the engine-neutral adapter are M4. Do not approve M3 until the workspace tests and authorized portal smoke tests pass.
