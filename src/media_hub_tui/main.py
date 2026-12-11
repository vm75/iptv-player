"""Entry point for media-hub-tui."""

from __future__ import annotations

import sys

from media_hub_tui.app import StalkerApp
from media_hub_tui.config import has_config, load_config
from media_hub_tui.logging_config import setup_logging


def run() -> None:
    """Launch the TUI application."""
    setup_logging()
    app = StalkerApp()

    if has_config():
        cfg = load_config()
        from media_hub_tui.screens.browser_screen import BrowserScreen

        async def push_browser():
            app.push_screen(BrowserScreen(portal_url=cfg["portal_url"], mac=cfg["mac"], config=cfg))

        app.call_after_refresh(push_browser)
    else:
        from media_hub_tui.screens.setup_screen import SetupScreen

        async def push_setup():
            app.push_screen(SetupScreen())

        app.call_after_refresh(push_setup)

    app.run()


if __name__ == "__main__":
    run()
