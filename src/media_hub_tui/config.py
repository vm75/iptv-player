"""Configuration management for media-hub-tui.

Loads and saves portal settings (portal_url, mac, etc.) to
~/.config/media-hub-tui/config.json.
"""

from __future__ import annotations

import json
from pathlib import Path
import tempfile

CONFIG_DIR = Path.home() / ".config" / "media-hub-tui"
CONFIG_FILE = CONFIG_DIR / "config.json"


def load_config() -> dict:
    """Return config dict with defaults applied."""
    defaults = {
        "media_player": "mpv",
        "download_dir": "./downloads",
        "user_agent": "Mozilla/5.0 (QtEmbedded; U; Linux; C) AppleWebKit/533.3 (KHTML, like Gecko) MAG200 stbapp ver: 2 rev: 250 Safari/533.3",
        "sn": "",
        "device_id": "",
        "timezone": "",
        "portal_mode": "legacy",
    }
    if CONFIG_FILE.exists():
        try:
            cfg = json.loads(CONFIG_FILE.read_text())
            defaults.update(cfg)
        except Exception:
            pass
    return defaults


def save_config(data: dict) -> None:
    """Persist config dict to disk."""
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    # The file can include provisioned device credentials.
    with tempfile.NamedTemporaryFile(mode="w", dir=CONFIG_DIR, delete=False) as handle:
        pending = Path(handle.name)
        try:
            json.dump(data, handle, indent=2)
            handle.close()
            pending.replace(CONFIG_FILE)
        finally:
            pending.unlink(missing_ok=True)


def has_config() -> bool:
    """Return True if a usable config (portal_url + mac) is saved."""
    cfg = load_config()
    return bool(cfg.get("portal_url") and cfg.get("mac"))


def make_portal(portal_url: str, mac: str, config: dict):
    """Create the portal client selected in setup."""
    from media_hub_tui.lib.stalker import StalkerPortal
    from media_hub_tui.lib.stbemu import MODE, StbEmuMag520Portal

    if config.get("portal_mode") == MODE:
        return StbEmuMag520Portal(portal_url, mac, config)
    return StalkerPortal(
        portal_url=portal_url,
        mac=mac,
        serial=config.get("sn") or None,
        user_agent=config.get("user_agent") or None,
        device_id=config.get("device_id") or None,
        timezone=config.get("timezone") or "Europe/Paris",
        retries=2,
        timeout=15,
    )
