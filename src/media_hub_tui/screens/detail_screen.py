"""Detail screen: shows metadata and stream/download actions for a content item."""

from __future__ import annotations

import logging
import os
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
from pathlib import Path
from typing import Optional

from textual import on, work
from textual.app import ComposeResult
from textual.binding import Binding
from textual.containers import Horizontal, VerticalScroll
from textual.screen import Screen
from textual.widgets import (
    Button,
    Footer,
    Header,
    Label,
    ListItem,
    ListView,
    ProgressBar,
    Static,
)

from media_hub_tui.config import load_config, make_portal
from media_hub_tui.download_manager import DownloadJob, episode_download_job, list_formats
from media_hub_tui.favorites import favorite_key
from media_hub_tui.lib import stbemu

logger = logging.getLogger(__name__)


def finish_mag520_playback(portal, link, process, progress_dir):
    """Release the link and report a captured resume position when the player exits."""
    position = None
    try:
        process.wait()
        if progress_dir is not None:
            path = Path(progress_dir.name) / "position"
            if path.is_file():
                position = int(path.read_text().strip())
    except (OSError, ValueError):
        logger.warning("Could not read the player resume position.")
    finally:
        if progress_dir is not None:
            progress_dir.cleanup()
    try:
        portal.finish_playback(link, position)
    except Exception:
        logger.warning("Portal did not accept VOD playback cleanup.")


class DetailScreen(Screen):
    """Shows item metadata, stream URL, and download options."""

    BINDINGS = [
        Binding("escape", "app.pop_screen", "Back"),
    ]

    CSS = """
    DetailScreen {
        align: center middle;
    }
    #panel {
        width: 80;
        height: auto;
        max-height: 90%;
        border: round $accent;
        padding: 2 3;
        overflow-y: auto;
        scrollbar-gutter: stable;
    }
    #item-title {
        text-style: bold;
        color: $accent;
        margin-bottom: 1;
    }
    #item-meta {
        color: $text-muted;
        margin-bottom: 1;
    }
    #stream-url {
        background: $surface;
        padding: 0 1;
        margin-bottom: 1;
        overflow: auto hidden;
        height: 3;
    }
    #action-row {
        height: auto;
        margin-top: 1;
    }
    #action-row Button {
        margin-right: 1;
    }
    #status {
        margin-top: 1;
        color: $text-muted;
    }
    #format-title {
        margin-top: 1;
        text-style: bold;
    }
    #format-list {
        height: 12;
        border: solid $accent;
        margin-bottom: 1;
    }
    """

    def __init__(
        self, item: dict, portal_url: str, mac: str, portal=None, toggle_favorite=None, favorite=False,
    ) -> None:
        super().__init__()
        self.item = item
        self.portal_url = portal_url
        self.mac = mac
        self._portal = portal
        self._toggle_favorite = toggle_favorite
        self._favorite = favorite
        self._playback_link: stbemu.PlaybackLink | None = None
        self._player_process = None
        self._link_used = False
        self._stream_url: Optional[str] = None
        self._formats: list[dict] = []

    def _get_portal(self):
        if self._portal is None:
            self._portal = make_portal(self.portal_url, self.mac, load_config())
        return self._portal

    def compose(self) -> ComposeResult:
        title = self.item.get("name") or self.item.get("title") or "(unknown)"
        item_type = self.item.get("item_type", "")
        description = self.item.get("description") or self.item.get("desc") or ""
        duration = self.item.get("time") or self.item.get("duration") or ""

        yield Header()
        with VerticalScroll(id="panel"):
            yield Static(title, id="item-title")
            meta_parts = [t for t in [item_type.upper(), duration] if t]
            yield Static("  |  ".join(meta_parts), id="item-meta")
            if description:
                yield Static(description)
            yield Static("", id="program-name", markup=False)
            yield Static("Stream URL:", id="stream-label")
            yield Static("(resolving…)", id="stream-url", markup=False)
            with Horizontal(id="action-row"):
                from media_hub_tui.config import load_config
                cfg = load_config()
                player = cfg.get("media_player", "mpv")
                yield Button("📋 Copy URL", id="btn-copy", variant="default")
                yield Button(f"▶  Open in {player}", id="btn-mpv", variant="default")
                if self._toggle_favorite is not None and favorite_key(self.item) is not None:
                    yield Button(self._favorite_label(), id="btn-favorite")
                if item_type in ("vod", "episode"):
                    label = "Download episode" if item_type == "episode" else "⬇  Download"
                    yield Button(label, id="btn-download", variant="primary")
            yield Static("", id="status")

            # Format picker – hidden until Download is pressed
            yield Static("Select resolution:", id="format-title")
            yield ListView(id="format-list")
            yield Button("⬇  Start Download", id="btn-start-dl", variant="success")
        yield Footer()

    def on_mount(self) -> None:
        # Hide format section initially
        self.query_one("#format-title").display = False
        self.query_one("#format-list").display = False
        self.query_one("#btn-start-dl").display = False
        self.query_one("#program-name").display = False
        # Resolve stream URL in background
        self.resolve_stream()

    @work(thread=True)
    def resolve_stream(self, launch=False) -> None:
        try:
            portal = self._get_portal()
            item_type = self.item.get("item_type", "")
            url: Optional[str] = None

            if isinstance(portal, stbemu.StbEmuMag520Portal) and item_type in ("channel", "vod", "episode"):
                if item_type == "channel" and not launch:
                    channel_id = self.item.get("channel_id") or self.item.get("id")
                    programs = portal.short_epg(channel_id)
                    if programs and isinstance(programs[0], dict) and programs[0].get("name"):
                        self.app.call_from_thread(self._show_program, str(programs[0]["name"]))
                link = portal.resolve_playback(self.item)
                self.app.call_from_thread(self._set_stream_url, link.url, playback_link=link)
                if launch:
                    self.app.call_from_thread(self._launch_player)
                return

            if item_type == "episode":
                url = portal.resolve_episode(self.item)
            else:
                if isinstance(portal, stbemu.StbEmuMag520Portal):
                    portal.ensure_token()
                else:
                    portal.handshake()
                    portal.get_profile()
                if item_type in ("vod", "channel"):
                    url = portal.get_stream_link(self.item)

            self.app.call_from_thread(self._set_stream_url, url)
        except Exception as exc:
            self.app.call_from_thread(self._set_stream_url, None, str(exc))

    def _show_program(self, name):
        widget = self.query_one("#program-name", Static)
        widget.update(name)
        widget.display = True

    def _set_stream_url(self, url: Optional[str], error: str = "", playback_link=None) -> None:
        self._stream_url = url
        self._playback_link = playback_link
        self._link_used = False
        self.query_one("#btn-mpv", Button).disabled = False
        widget = self.query_one("#stream-url", Static)
        if url:
            widget.update(url)
        else:
            widget.update(f"Failed to resolve URL. {error}")

    # ------------------------------------------------------------------ #
    # Button handlers                                                     #
    # ------------------------------------------------------------------ #

    def _favorite_label(self):
        return "♥ Remove favorite" if self._favorite else "♡ Add favorite"

    @on(Button.Pressed, "#btn-favorite")
    def on_toggle_favorite(self) -> None:
        if self._toggle_favorite is not None:
            self._toggle_favorite(self.item, self._favorite_finished)

    def _favorite_finished(self, added, message):
        if not self.is_mounted:
            return
        if added is not None:
            self._favorite = added
            self.query_one("#btn-favorite", Button).label = self._favorite_label()
        self._set_status(message)

    @on(Button.Pressed, "#btn-copy")
    def on_copy(self) -> None:
        if not self._stream_url:
            self._set_status("⚠  No URL available yet.")
            return
        try:
            import pyperclip
            pyperclip.copy(self._stream_url)
            self._set_status("✅  URL copied to clipboard.")
        except Exception as exc:
            self._set_status(f"Copy failed: {exc}")

    @on(Button.Pressed, "#btn-mpv")
    def on_open_mpv(self) -> None:
        if not self._stream_url:
            self._set_status("⚠  No URL available yet.")
            return
        if (
            self._playback_link is not None and self._player_process is not None
            and self._player_process.poll() is None
        ):
            self._set_status("The player is already running.")
            return
        if self._playback_link is not None and self._link_used:
            self.query_one("#btn-mpv", Button).disabled = True
            self.resolve_stream(launch=True)
            return
        self._launch_player()

    def _launch_player(self) -> None:
        player = load_config().get("media_player", "mpv")
        args = [player]
        env = None
        progress_dir = None
        link = self._playback_link
        is_mpv = Path(player).stem.lower() == "mpv"
        try:
            if link is not None and is_mpv:
                args.append(f"--user-agent={self._portal.media_user_agent}")
                if link.video_id is not None:
                    args.append("--http-header-fields=Icy-MetaData: 1,Accept-Encoding: identity")
                    progress_dir = TemporaryDirectory(prefix="media-hub-tui-")
                    script = Path(stbemu.__file__).with_name("stbemu_progress.lua")
                    args.append(f"--script={script}")
                    env = {**os.environ, "STALKER_TUI_MPV_PROGRESS": str(Path(progress_dir.name) / "position")}
            elif link is not None and Path(player).stem.lower() in ("vlc", "cvlc"):
                args.append(f"--http-user-agent={self._portal.media_user_agent}")
            args.append(self._stream_url)
            self._player_process = subprocess.Popen(args, env=env)
        except OSError:
            if progress_dir is not None:
                progress_dir.cleanup()
            self._set_status(f"⚠  Could not open {player}. Check the media player setting.")
            return

        self._link_used = True
        if link is not None and link.video_id is not None:
            Thread(
                target=finish_mag520_playback,
                args=(self._portal, link, self._player_process, progress_dir),
                daemon=True,
            ).start()
        self._set_status(f"▶  Launched {player}.")

    @on(Button.Pressed, "#btn-download")
    def on_download_pressed(self) -> None:
        if not self._stream_url:
            self._set_status("⚠  Resolving stream URL… please wait.")
            return
        self._set_status("Fetching available formats…")
        self.query_one("#btn-download", Button).disabled = True
        self.fetch_formats(self._stream_url)

    @work(thread=True)
    def fetch_formats(self, url: str) -> None:
        media_user_agent = getattr(self._portal, "media_user_agent", None)
        fmts = list_formats(url, user_agent=media_user_agent)
        self.app.call_from_thread(self._show_formats, fmts)

    def _show_formats(self, formats: list[dict]) -> None:
        self._formats = formats
        lst = self.query_one("#format-list", ListView)
        lst.clear()
        for fmt in formats:
            label = f"{fmt['id']:10}  {fmt['ext']:6}  {fmt['resolution']:10}  {fmt['note']}"
            lst.append(ListItem(Label(label)))
        self.query_one("#format-title").display = True
        self.query_one("#format-list").display = True
        self.query_one("#btn-start-dl").display = True
        self._set_status("Select a resolution then press 'Start Download'.")

    @on(Button.Pressed, "#btn-start-dl")
    def on_start_download(self) -> None:
        fmt_list = self.query_one("#format-list", ListView)
        idx = fmt_list.index
        if idx is None or not self._formats:
            self._set_status("⚠  Please select a format from the list.")
            return
        chosen = self._formats[idx]
        self._set_status(f"Starting download: {chosen['resolution']} ({chosen['id']})…")

        output_dir = Path(load_config().get("download_dir") or "./downloads").expanduser()
        if self.item.get("item_type") == "episode":
            job = episode_download_job(self._get_portal(), self.item, output_dir, format_id=chosen["id"])
        else:
            job = DownloadJob(
                title=self.item.get("name") or self.item.get("title") or "download",
                url=self._stream_url,
                output_dir=output_dir,
                format_id=chosen["id"],
                user_agent=getattr(self._portal, "media_user_agent", None),
            )
        if self.app.enqueue_downloads([job]):
            self.app.pop_screen()
        else:
            self._set_status("This download is already in the queue or completed.")

    def _set_status(self, msg: str) -> None:
        self.query_one("#status", Static).update(msg)
