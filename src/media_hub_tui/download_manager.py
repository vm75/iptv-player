"""Download manager: runs yt-dlp in background threads and tracks progress."""

from __future__ import annotations

import json
import logging
import re
import subprocess
import threading
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable, List, Optional

logger = logging.getLogger(__name__)


def safe_filename(value, fallback="download"):
    return "".join(c if c.isalnum() or c in " ._-" else "_" for c in str(value)).strip(" .")[:140] or fallback


@dataclass
class DownloadJob:
    title: str
    url: Optional[str]
    output_dir: Path
    format_id: Optional[str] = None          # yt-dlp format selector (e.g. "best", "137+140")
    progress: float = 0.0                    # 0–100
    status: str = "queued"                   # queued | downloading | done | error
    error_msg: str = ""
    _on_update: Optional[Callable[[], None]] = field(default=None, repr=False)
    user_agent: Optional[str] = None
    resolve_url: Optional[Callable[[], Optional[str]]] = field(default=None, repr=False)

    def run(self) -> None:
        self.status = "downloading"
        self._notify()

        safe_title = safe_filename(self.title)
        try:
            url = self.resolve_url() if self.resolve_url is not None else self.url
        except Exception:
            self.status = "error"
            self.error_msg = "Could not resolve the episode playback URL."
            self._notify()
            return
        if not url:
            self.status = "error"
            self.error_msg = "The portal returned no download URL."
            self._notify()
            return

        # Use the caller-provided title as the output filename.
        # This avoids yt-dlp picking 'index' from the HLS manifest URL.
        output_template = str(self.output_dir / f"{safe_title}.%(ext)s")

        from media_hub_tui.config import load_config
        cfg = load_config()
        user_agent = self.user_agent or cfg.get("user_agent") or "Mozilla/5.0 (QtEmbedded; U; Linux; C) AppleWebKit/533.3 (KHTML, like Gecko) MAG200 stbapp ver: 2 rev: 250 Safari/533.3"

        cmd = [
            "yt-dlp",
            "--no-playlist",
            "--newline",
            "--user-agent", user_agent,
            # HLS-friendly options to prevent stalls on short-lived tokens
            "--hls-use-mpegts",           # write segments into a single TS file while downloading
            "--concurrent-fragments", "4",  # download 4 HLS fragments in parallel
            "--retries", "10",
            "--fragment-retries", "10",
            "--buffer-size", "16K",
            "-o", output_template,
        ]

        if self.format_id and self.format_id not in ("best", "original"):
            cmd += ["-f", self.format_id]

        cmd.extend(["--", url])

        logger.info("Starting download: %s", safe_title)

        log_path = Path.cwd() / "logs" / f"download_{safe_title}.log"
        try:
            self.output_dir.mkdir(parents=True, exist_ok=True)
            log_path.parent.mkdir(parents=True, exist_ok=True)
            with open(log_path, "w") as log_file, subprocess.Popen(
                cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                start_new_session=True, text=True, errors="replace",
            ) as proc:
                for line in proc.stdout:
                    clean_line = re.sub(r"https?://[^\s]+", "[media URL]", line)
                    log_file.write(clean_line)
                    log_file.flush()
                    self._parse_progress(clean_line)

            if proc.returncode == 0:
                self.progress = 100.0
                self.status = "done"
                logger.info(f"Download finished: {safe_title}")
            else:
                self.status = "error"
                self.error_msg = f"yt-dlp exited with code {proc.returncode}"
                logger.error(f"Download failed ({proc.returncode}): {safe_title} - check log {log_path.name}")
        except Exception as exc:
            self.status = "error"
            self.error_msg = str(exc)
            logger.exception(f"Download exception for {safe_title}")
        finally:
            self._notify()

    def _parse_progress(self, line: str) -> None:
        line = line.rstrip()
        if line:
            logger.debug(f"[yt-dlp] {line}")
        if "[download]" in line and "%" in line:
            try:
                pts = line.split("%")[0].split()
                if pts:
                    self.progress = float(pts[-1])
                    self._notify()
            except (ValueError, IndexError):
                pass

    def _notify(self) -> None:
        if self._on_update:
            self._on_update()

    def start(self) -> None:
        t = threading.Thread(target=self.run, daemon=True)
        t.start()


def episode_download_job(portal, episode, output_dir, format_id=None):
    """Queue a series episode with its own output and a just-in-time link."""
    series = safe_filename(episode.get("series_title") or "Series", "Series")
    season = safe_filename(episode.get("season_title") or "Season", "Season")
    movie_id = safe_filename(episode["movie_id"])
    season_id = safe_filename(episode["season_id"])
    episode_id = safe_filename(episode["episode_id"])[:32]
    title = episode.get("name") or episode.get("title") or "Episode"
    number = episode.get("episode_number")
    if number is not None:
        title = f"E{str(number).zfill(2)} {title}"
    return DownloadJob(
        title=f"{safe_filename(title)[:100]} [{episode_id}]",
        url=None,
        output_dir=output_dir / f"{series} [{movie_id}]" / f"{season} [{season_id}]",
        format_id=format_id,
        user_agent=getattr(portal, "media_user_agent", None),
        resolve_url=lambda: portal.resolve_episode(episode),
    )


def list_formats(url: str, user_agent: str | None = None) -> list[dict]:
    """
    Run yt-dlp --dump-json to get available formats.
    Returns a list of dicts with keys: id, ext, resolution, note.
    Falls back to parsing --list-formats table if JSON fails.
    """
    # 1. Try --dump-json first (more reliable)
    from media_hub_tui.config import load_config
    cfg = load_config()
    user_agent = user_agent or cfg.get("user_agent") or "Mozilla/5.0 (QtEmbedded; U; Linux; C) AppleWebKit/533.3 (KHTML, like Gecko) MAG200 stbapp ver: 2 rev: 250 Safari/533.3"

    try:
        result = subprocess.run(
            ["yt-dlp", "--user-agent", user_agent, "--dump-json", "--no-playlist", url],
            capture_output=True,
            text=True,
            timeout=30,
        )
        if result.returncode == 0 and result.stdout.strip():
            info = json.loads(result.stdout)
            formats_data = info.get("formats", [])
            if not formats_data and "url" in info:
                # For some direct files, formats might be empty but top-level has info
                formats_data = [info]

            video_formats: list[dict] = []
            for f in formats_data:
                # Skip audio-only unless only audio exists
                if f.get("vcodec") == "none" and len(formats_data) > 1:
                    continue

                f_id = f.get("format_id") or "original"
                ext = f.get("ext") or "mp4"
                res = f.get("resolution") or f"{f.get('width', '?')}x{f.get('height', '?')}"
                if "None" in res or "?x?" in res:
                    res = "unknown"

                note = f.get("format_note") or f.get("format") or ""

                video_formats.append({
                    "id": str(f_id),
                    "ext": str(ext),
                    "resolution": str(res),
                    "note": str(note),
                })

            if video_formats:
                return video_formats
    except Exception as exc:
        logger.warning(f"yt-dlp --dump-json failed: {exc}")

    # 2. Fallback to table parsing
    try:
        result = subprocess.run(
            ["yt-dlp", "--user-agent", user_agent, "--list-formats", "--no-playlist", url],
            capture_output=True,
            text=True,
            timeout=30,
        )
        formats: list[dict] = []
        in_table = False
        for line in result.stdout.splitlines():
            # Robust header detection
            if line.strip().startswith("ID") and ("EXT" in line or "RESOLUTION" in line):
                in_table = True
                continue
            if in_table and (line.startswith("-") or line.startswith("─")):
                continue
            if in_table and line.strip():
                parts = line.split()
                if len(parts) >= 3:
                    # Basic heuristic: ignore the header row if it leaked through
                    if parts[0] == "ID":
                        continue
                    formats.append(
                        {
                            "id": parts[0],
                            "ext": parts[1],
                            "resolution": parts[2],
                            "note": " ".join(parts[3:]),
                        }
                    )

        video_formats = [
            f for f in formats
            if f["resolution"] not in ("audio", "only") and f["id"] not in ("b", "w", "ID")
        ]
        if video_formats:
            return video_formats
    except Exception as exc:
        logger.error(f"yt-dlp --list-formats failed: {exc}")

    # 3. Last resort fallback
    return [{"id": "best", "ext": "?", "resolution": "original", "note": "Direct stream"}]
