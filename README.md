# stalker-tui

A terminal UI application for browsing and downloading IPTV content from Stalker-protocol portals.

## Features

- Browse **Live TV**, **VOD** (movies), and **Series** by category
- Resolve stream URLs and open with **mpv**
- **Download VOD** in original format with **resolution selection** via yt-dlp
- **Download progress** view with per-job progress bars
- Configuration stored in `~/.config/stalker-tui/config.json`

## Setup

The project requires Python 3.12 or newer. `uv` uses Python 3.12 for this
checkout and creates a `.venv` automatically.

```bash
cd stalker-tui

uv run stalker-tui
```

On first launch, enter your portal URL and MAC address. The app will connect and show the browser.

## Key Bindings

| Key | Action |
|-----|--------|
| `d` | Open Downloads view |
| `s` | Settings / re-configure portal |
| `q` | Quit |
| `Esc` | Go back |
