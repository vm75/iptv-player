# M2 — Catalog and series verification

Run from the repository root:

```sh
git switch main
git pull --ff-only origin main
cargo test --locked
cargo test --locked --workspace
cargo run --locked -p iptv-desktop
```

Back up library.sqlite with the application closed before testing the v2 migration.

## Manual acceptance
- In Live TV, Movies and Series, select Everything and let all visible categories synchronize. Check coverage; repeated selection skips completed categories. Refresh catalog forces a refresh.
- Hide a category and confirm its exclusive titles disappear from Everything and global search. Shared titles remain if they belong to another visible category. Re-enable it and confirm cached titles return.
- Switch sections during synchronization; verify no stale result from the previous section is published. Simulate an interrupted refresh and verify prior cached titles remain.
- Use Quick filter and Global search separately. Global search covers all synchronized sections, not unsynchronized remote titles. Check favorite priority, provider order, alphabetical order and recently added.
- Browse several seasons and episodes, restart, then verify cache fallback on a failed portal request. Use Sync episodes on a series and confirm the reported count.
- Select a channel/movie/show with a logo/poster; verify the preview appears without a test button. Change selection rapidly and verify old artwork never replaces the current preview. Revisit the title to check disk cache reuse.
- Open Details for a movie/show and repeat after an interrupted metadata request; cached information should remain available.
- Confirm M1 playback, favorites and watch-state regressions are absent.

## Boundaries
The existing GTK harness is not the production UI. Artwork is loaded on selection, not bulk-prefetched; supported HTTP(S) image URLs do not carry portal authentication cookies or headers, and redirects are disabled. Relative paths resolve against the configured portal endpoint. Global search is limited to synchronized categories and uses SQLite substring matching. Full series synchronization is explicitly invoked; ordinary browsing caches each successful listing. Personalization flows are M3.

## CI
See CI.md for the manual backend/workspace modes. Run a full workspace job once at the acceptance gate; no push-triggered jobs. Repository default branch must expose the manual workflow before dispatch. The new M2 tests cover synchronization failure, cancellation, exclusions, provider sorting, cache persistence and URL handling. Do not mark M2 accepted until compilation/tests and authorized portal smoke tests pass.
