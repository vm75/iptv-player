"""Persistent metadata snapshots, isolated by portal and device profile."""

from __future__ import annotations

import hashlib
import json
import logging
import os
from pathlib import Path
import re
import tempfile

logger = logging.getLogger(__name__)

CATALOG_FIELDS = {
    "id", "category_id", "category_type", "name", "title", "item_type",
    "channel_id", "movie_id", "video_id", "is_series", "season_id",
    "season_name", "season_number", "episode_id", "series_number",
    "episode_number", "file_id", "description", "desc", "time", "duration",
    "series_title", "season_title", "fav",
}
# These commands are catalog references. Actual media URLs are resolved on demand.
CATALOG_COMMAND = re.compile(r"(?:[a-zA-Z0-9]+ )?(?:https?:///ch/[\w.-]+|/media/file_[\w.-]+\.mpg)")


def item_key(item):
    return str(item.get("id") or item.get("channel_id") or item.get("movie_id") or item.get("name") or "")


def catalog_rows(items):
    rows = []
    for item in items:
        if not isinstance(item, dict):
            continue
        row = {
            key: value for key, value in item.items()
            if key in CATALOG_FIELDS and isinstance(value, (str, int, float))
        }
        command = item.get("cmd")
        if isinstance(command, str) and CATALOG_COMMAND.fullmatch(command):
            row["cmd"] = command
        rows.append(row)
    return rows


def _digest(value):
    data = json.dumps(value, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(data).hexdigest()


class CatalogCache:
    def __init__(self, portal_url, mac, config, directory=None):
        root = Path(directory) if directory is not None else Path(
            os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache"
        ) / "media-hub-tui"
        identity = [portal_url.rstrip("/"), mac.strip().casefold(), *(
            config.get(name) or "" for name in ("portal_mode", "sn", "device_id", "device_id2")
        )]
        self.directory = root / "catalog-v1" / _digest(identity)

    def _path(self, key):
        return self.directory / f"{_digest(key)}.json"

    def read(self, key):
        try:
            return json.loads(self._path(key).read_text(encoding="utf-8"))
        except FileNotFoundError:
            return None
        except (OSError, ValueError):
            logger.debug("Could not read a catalog cache entry.")
            return None

    def write(self, key, value):
        pending = None
        try:
            self.directory.mkdir(parents=True, mode=0o700, exist_ok=True)
            with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=self.directory, delete=False) as file:
                pending = Path(file.name)
                json.dump(value, file, ensure_ascii=False, separators=(",", ":"))
            pending.replace(self._path(key))
        except (OSError, ValueError, TypeError):
            logger.debug("Could not save a catalog cache entry.")
        finally:
            if pending is not None:
                try:
                    pending.unlink(missing_ok=True)
                except OSError:
                    logger.debug("Could not remove a temporary catalog cache entry.")
