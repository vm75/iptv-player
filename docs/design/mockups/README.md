# Approved M7 desktop UI mockups

The user approved the minimal Home and Live TV designs individually and the two full application storyboards subsequently. These are visual references for the production Slint implementation, not standalone prototypes or production artwork. The [M7 implementation plan](../../M7-IMPLEMENTATION.md) is authoritative for behavior, scope and regression requirements.

## Reference images

The original PNGs were recovered from the design review and prepared in a repository-relative archive, `m7-approved-mockups.zip`. The four images are present in the repository under `docs/design/mockups/docs/design/mockups/` (the original import retained an extra directory prefix). The individual Home and Live TV images were reopened for the M7.1 visual pass.

| File in this directory | Resolution | Scope |
| --- | --- | --- |
| [01-home-continue-watching.png](docs/design/mockups/01-home-continue-watching.png) | 1672 × 941 | Approved minimal Home and profile selector |
| [02-live-tv.png](docs/design/mockups/02-live-tv.png) | 1672 × 941 | Approved categories, channels, live player and EPG layout |
| [03-desktop-storyboard.png](docs/design/mockups/03-desktop-storyboard.png) | 1536 × 1024 | All 14 reviewed screens |
| [04-desktop-storyboard-alternate.png](docs/design/mockups/04-desktop-storyboard-alternate.png) | 1536 × 1024 | Alternate approved overview of the same screens |

## Implementation precedence

- The individual Home and Live TV mocks take precedence over their smaller storyboard panels.
- Home contains only Continue Watching; no banners, recommendations or Recently Added sections.
- Keep the persistent collapsible sidebar and readily accessible profile selector. Restore approved navigation actions even if omitted from an individual mock.
- Use the actual server-provided artwork and preserve its aspect ratio. Illustrative posters, faces, logos, counts, metadata and schedules in these design references are not application assets or fixture data.
- Storyboards show Movies, movie details, Series, seasons and episodes, playback, search, favorites, history, category management, profile management, settings and portals. They are layout references, not pixel-perfect specifications.
- Preserve M1–M6 behavior, including collections, downloads, recording and offline playback, as specified in the plan even where absent from images.
- These four images exclude the earlier cinematic Home proposals that were superseded by the user's minimal Home decision.

Keep image files under this documentation directory, not under runtime assets.
