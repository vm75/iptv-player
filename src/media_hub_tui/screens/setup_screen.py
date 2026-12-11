"""Setup screen: enter portal URL, MAC address, and advanced settings."""

from __future__ import annotations

from textual import on
from textual.app import ComposeResult
from textual.containers import Center, Vertical, Horizontal
from textual.screen import Screen
from textual.widgets import Button, Collapsible, Input, Label, Select, Static

from media_hub_tui.config import has_config, load_config, make_portal, save_config
from media_hub_tui.lib import stbemu

MAG520_SETTINGS = {
    "hw_version": ("Hardware version", stbemu.DEFAULT_HW_VERSION),
    "image_version": ("Image version", stbemu.DEFAULT_IMAGE_VERSION),
    "portal_version": ("Portal version", stbemu.DEFAULT_PORTAL_VERSION),
    "media_user_agent": ("HTTP User-Agent (Content)", stbemu.MEDIA_USER_AGENT),
    "adid": ("adid (optional)", ""),
}


class SetupScreen(Screen):
    """First-run portal configuration screen."""

    CSS = """
    SetupScreen {
        align: center middle;
    }
    #panel {
        width: 72;
        height: auto;
        max-height: 90%;
        border: round $accent;
        padding: 2 4;
        overflow-y: auto;
        scrollbar-gutter: stable;
    }
    #title {
        text-align: center;
        text-style: bold;
        color: $accent;
        margin-bottom: 1;
    }
    #subtitle {
        text-align: center;
        color: $text-muted;
        margin-bottom: 2;
    }
    #section-header {
        text-style: bold;
        color: $accent;
        margin-top: 1;
        margin-bottom: 0;
    }
    #divider {
        color: $text-muted;
        margin-bottom: 1;
    }
    Label {
        margin-top: 1;
    }
    .hint {
        color: $text-muted;
        margin-top: 0;
        margin-bottom: 0;
    }
    Input {
        margin-bottom: 0;
    }
    #action-row {
        height: auto;
        margin-top: 2;
    }
    #action-row Button {
        width: 1fr;
    }
    #connect-btn {
        margin-right: 1;
    }
    #error-msg {
        color: $error;
        text-align: center;
        height: 1;
        margin-top: 1;
    }
    Collapsible {
        margin-top: 1;
        padding: 0;
        border: none;
    }
    """

    def compose(self) -> ComposeResult:
        cfg = load_config()

        with Center():
            with Vertical(id="panel"):
                yield Static("📡  Stalker TUI", id="title")
                yield Static("Terminal IPTV Browser & Downloader", id="subtitle")

                # ── Required ─────────────────────────────────────────
                yield Static("Connection", id="section-header")
                yield Static("─" * 44, id="divider")
                yield Label("Portal URL")
                yield Input(
                    value=cfg.get("portal_url", ""),
                    placeholder="http://your.portal.com/stalker_portal",
                    id="portal-url",
                )
                yield Label("MAC Address")
                yield Input(
                    value=cfg.get("mac", ""),
                    placeholder="00:1A:2B:3C:4D:5E",
                    id="mac",
                )

                yield Label("Portal mode")
                yield Select(
                    [("Standard", "legacy"), ("STBEmu MAG520", stbemu.MODE)],
                    allow_blank=False,
                    value=stbemu.MODE if cfg.get("portal_mode") == stbemu.MODE else "legacy",
                    id="portal-mode",
                )

                # ── Advanced ──────────────────────────────────────────
                with Collapsible(title="Advanced settings", collapsed=True):
                    yield Label("Serial Number (sn)")
                    yield Static("Optional in Standard mode", classes="hint")
                    yield Input(
                        value=cfg.get("sn", ""),
                        placeholder="A1B2C3D4E5F67  (13 chars)",
                        id="sn",
                    )
                    yield Label("Device ID")
                    yield Static("Optional in Standard mode", classes="hint")
                    yield Input(
                        value=cfg.get("device_id", ""),
                        placeholder="64-char hex string",
                        id="device-id",
                    )
                    yield Label("Timezone")
                    yield Input(
                        value=cfg.get("timezone", ""),
                        placeholder="Blank uses the portal mode default",
                        id="timezone",
                    )
                    yield Label("HTTP User-Agent (API)")
                    yield Input(
                        value=cfg.get("user_agent", stbemu.API_USER_AGENT),
                        placeholder=stbemu.API_USER_AGENT,
                        id="user-agent",
                    )
                    yield Label("Media Player")
                    yield Input(
                        value=cfg.get("media_player", "mpv"),
                        placeholder="mpv",
                        id="media-player",
                    )
                    yield Label("Download Directory")
                    yield Input(
                        value=cfg.get("download_dir", "./downloads"),
                        placeholder="./downloads",
                        id="download-dir",
                    )

                with Collapsible(title="STBEmu MAG520 device details", collapsed=True, id="mag520-fields"):
                    yield Static("Use the values from your provisioned STBEmu profile.", classes="hint")
                    for key, label in stbemu.PROFILE_FIELDS.items():
                        if key not in ("sn", "device_id"):
                            yield Label(label)
                            yield Input(value=cfg.get(key, ""), id=key.replace("_", "-"), password=True)
                    for key, (label, default) in MAG520_SETTINGS.items():
                        yield Label(label)
                        yield Input(
                            value=cfg.get(key) or default,
                            id=key.replace("_", "-"),
                            password=key == "adid",
                        )

                with Horizontal(id="action-row"):
                    yield Button("Connect", variant="primary", id="connect-btn")
                    yield Button("Cancel", id="cancel-btn")
                yield Static("", id="error-msg")

    # ------------------------------------------------------------------ #

    def on_mount(self) -> None:
        self.query_one("#mag520-fields").display = self.query_one("#portal-mode", Select).value == stbemu.MODE

    @on(Select.Changed, "#portal-mode")
    def on_mode_changed(self, event: Select.Changed) -> None:
        self.query_one("#mag520-fields").display = event.value == stbemu.MODE

    @on(Button.Pressed, "#cancel-btn")
    def on_cancel(self) -> None:
        if has_config():
            self.app.pop_screen()
        else:
            self.app.quit()

    @on(Button.Pressed, "#connect-btn")
    def on_connect(self) -> None:
        portal_url = self.query_one("#portal-url", Input).value.strip()
        mac        = self.query_one("#mac", Input).value.strip()
        err        = self.query_one("#error-msg", Static)

        if not portal_url:
            err.update("⚠  Portal URL is required.")
            return
        if not mac:
            err.update("⚠  MAC address is required.")
            return

        def _val(field_id: str, fallback: str = "") -> str:
            return self.query_one(field_id, Input).value.strip() or fallback

        data = load_config()
        mode = self.query_one("#portal-mode", Select).value
        data.update({
            "portal_mode": mode,
            "portal_url":   portal_url,
            "mac":          mac,
            "sn":           _val("#sn"),
            "device_id":    _val("#device-id"),
            "timezone":     _val("#timezone"),
            "user_agent":   _val("#user-agent", stbemu.API_USER_AGENT),
            "media_player": _val("#media-player", "mpv"),
            "download_dir": _val("#download-dir", "./downloads"),
        })

        for key in ("device_id2", "signature", "hw_version_2", "prehash"):
            data[key] = _val("#" + key.replace("_", "-"))
        for key, (_, default) in MAG520_SETTINGS.items():
            data[key] = _val("#" + key.replace("_", "-"), default)
        try:
            portal = make_portal(portal_url, mac, data)
            save_config(data)
        except ValueError as exc:
            err.update(str(exc))
            if mode == stbemu.MODE:
                self.query_one("#mag520-fields", Collapsible).collapsed = False
                self.query_one(Collapsible).collapsed = False
            return
        except OSError:
            err.update("Could not save portal settings.")
            return

        from media_hub_tui.screens.browser_screen import BrowserScreen
        if len(self.app.screen_stack) > 1 and isinstance(self.app.screen_stack[-2], BrowserScreen):
            self.app.pop_screen()
        self.app.switch_screen(BrowserScreen(portal_url=portal_url, mac=mac, portal=portal, config=data))
