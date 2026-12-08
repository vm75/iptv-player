# IPTV Desktop prototype

A standalone React, TypeScript, and Vite prototype of the media player shown in the [Figma exports](references/). Playback, IPTV portals, server downloads, Google sign-in, and TV pairing use local demo data and simulated actions. Preferences and viewing activity persist in browser localStorage.

## Run locally

Run these commands from the repository root with Node.js 20.19+ or 22.12+ and npm.

```sh
cd mockup
npm ci
npm run dev
```

Open the URL printed by Vite. Run `npm run build` to type-check and build, then `npm run preview` to serve the build locally.

Use Tab or the arrow keys to move between controls, Enter to select, and Escape to close dialogs or go back. Open **Library** in the compact Home and Live TV navigation to reach Search, Favorites, and Watch History. On a narrow viewport, use the menu beside **IPTV Desktop**. On Home, each shelf scrolls independently. **Settings** contains Portal Management, Profile Management, Local Library, and YouTube. Local Library simulates adding, scanning, and removing server folder sources; the demo paths and scan timestamps persist in browser storage. No actual filesystem access is performed. To try phone-controlled playback, open **YouTube → Link with TV code → Simulate phone pairing → Play phone queue**.

## Component structure

| Location | Responsibility |
| --- | --- |
| [main.tsx](src/main.tsx), [session.ts](src/session.ts) | App shell, hash navigation, and shared actions |
| [ui.tsx](src/ui.tsx), [styles.css](src/styles.css), [navigation.ts](src/navigation.ts) | Reusable controls and cards, CSS design tokens and breakpoints, and directional focus |
| [catalog.ts](src/catalog.ts), [store.ts](src/store.ts) | Demo catalog and browser persistence |
| [library.tsx](src/library.tsx), [playback.tsx](src/playback.tsx), [youtube.tsx](src/youtube.tsx), [settings.tsx](src/settings.tsx) | Screen and dialog implementations |

## Validate

```sh
npx playwright install chromium
npm test
```

Set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to use an existing Chromium binary. The [visual suite](tests/visual.spec.ts) captures all 22 screens at 1440 × 810 and crops all five dialogs to their exported bounds. It writes renders, side-by-side comparisons, and per-image RGB metrics under `test-results/`. The [workflow suite](tests/workflows.spec.ts) covers profile isolation, filtering and favorites, playback and catch-up, downloads, YouTube pairing, Home scrolling, and mobile and TV-sized navigation.

The original Figma exports remain unchanged. The visual suite reports comparisons for the redesigned management screens (12, 13, 14 and 20) without enforcing their old pixel-difference threshold, and captures a new `local-library.png` for review. The existing threshold remains enforced for the other reference screens.
