"""Logging configuration for media-hub-tui.

Redirects all log output to a rotating file so the Textual TUI is not
polluted by log messages on stderr.

Log file location: logs/media-hub-tui.log
"""

from __future__ import annotations

import logging
import logging.handlers
from pathlib import Path


LOG_DIR = Path.cwd() / "logs"
LOG_FILE = LOG_DIR / "media-hub-tui.log"

_configured = False


def setup_logging(level: int = logging.DEBUG) -> None:
    """Configure root logger to write to a rotating log file.

    Safe to call multiple times — only configures once.
    """
    global _configured
    if _configured:
        return
    _configured = True

    LOG_DIR.mkdir(parents=True, exist_ok=True)

    handler = logging.handlers.RotatingFileHandler(
        LOG_FILE,
        maxBytes=5 * 1024 * 1024,   # 5 MB per file
        backupCount=3,
        encoding="utf-8",
    )
    handler.setLevel(level)
    fmt = logging.Formatter(
        "%(asctime)s [%(levelname)-8s] %(name)s: %(message)s",
        datefmt="%Y-%m-%d %H:%M:%S",
    )
    handler.setFormatter(fmt)

    root = logging.getLogger()
    # Remove any existing handlers (e.g. the default StreamHandler that
    # would write to stderr and corrupt the TUI).
    root.handlers.clear()
    root.addHandler(handler)
    root.setLevel(level)

    logging.getLogger("urllib3").setLevel(logging.WARNING)
    logging.getLogger("requests").setLevel(logging.WARNING)
