"""Offline tests for the captured MAG520 request shapes."""

import json
from pathlib import Path
from unittest import IsolatedAsyncioTestCase, TestCase
from unittest.mock import Mock, patch
from urllib.parse import parse_qs, urlsplit

import requests
from textual.app import App
from textual.widgets import Input, Select, TabbedContent

from media_hub_tui.config import make_portal
from media_hub_tui.download_manager import episode_download_job
from media_hub_tui.lib.stalker import StalkerPortal, StalkerPortalError
from media_hub_tui.lib.stbemu import API_USER_AGENT, MEDIA_USER_AGENT, MODE, PlaybackLink, StbEmuMag520Portal
from media_hub_tui.screens.browser_screen import BrowserScreen
from media_hub_tui.screens.detail_screen import DetailScreen
from media_hub_tui.screens.setup_screen import SetupScreen


MAC = "02:00:00:00:00:01"
ORIGIN = "https://portal.example.invalid"
PROFILE = {
    "portal_mode": MODE,
    "sn": "AbC1234567890",
    "device_id": "a" * 64,
    "device_id2": "b" * 64,
    "signature": "fixture-signature",
    "hw_version_2": "2" * 40,
    "prehash": "3" * 40,
    "adid": "example-adid",
}


def response(value=None, status=200, headers=None, text=None):
    result = requests.Response()
    result.status_code = status
    result.headers.update(headers or {})
    result._content = (json.dumps({"js": value}) if text is None else text).encode()
    return result


class PortalFixture:
    def __init__(self):
        self.requests = []
        self.reject_next_genres = False
        self.category_error = None
        self.profile_token = None
        self.token_count = 0

    def __call__(self, url, *, params, headers, timeout, allow_redirects):
        path = urlsplit(url).path
        query = {key: values[0] for key, values in parse_qs(urlsplit(url).query).items()}
        query.update(params or {})
        action = query.get("action")
        self.requests.append((path, query, headers))
        if path in ("", "/"):
            return response(status=302, headers={"Location": "/stalker_portal/c/index.html"})
        if path.endswith("/c/index.html"):
            return response(text='<script src="../server/api/load_js.php"></script><script src="a.js"></script>')
        if not action:
            return response(text="")
        if action == "handshake":
            self.token_count += 1
            return response({"token": f"fixture-token-{self.token_count}", "random": "SERVER-Challenge"})
        if action == "get_profile":
            return response({"id": "test-profile", "token": self.profile_token})
        if action in ("get_genres", "get_categories") and self.category_error is not None:
            return self.category_error
        if action == "get_genres":
            if self.reject_next_genres:
                self.reject_next_genres = False
                return response(status=401)
            return response([{"id": "8", "title": "News"}])
        if action == "get_all_channels":
            return response({"data": [{"id": "42", "name": "Example", "tv_genre_id": "8", "cmd": "ffrt http:///ch/42"}]})
        if action == "get_ordered_list" and query["type"] == "vod":
            return response({"data": [{"id": "77", "cmd": "/media/file_77.mpg"}]})
        if action == "create_link":
            cmd = "https://media.example.invalid/a.m3u8?token=x%2By"
            if query["type"] == "vod":
                cmd = "ffmpeg https://media.example.invalid/b.mp4?st=x%2By&e=1234"
            return response({"cmd": cmd, "error": ""})
        return response([])

    def for_action(self, action):
        return [row for row in self.requests if row[1].get("action") == action]


class StbEmuModeTests(TestCase):
    def setUp(self):
        self.fixture = PortalFixture()
        self.portal = make_portal(ORIGIN, MAC, PROFILE)
        self.portal.session.get = Mock(side_effect=self.fixture)

    def test_bootstrap_defaults_catalog_and_live_play_share_session(self):
        self.assertEqual(self.portal.get_itv_categories()[0]["name"], "News")
        self.assertEqual([path for path, _, _ in self.fixture.requests[:4]], [
            "", "/stalker_portal/c/index.html", "/stalker_portal/server/api/load_js.php", "/stalker_portal/c/a.js",
        ])
        self.assertEqual([q.get("action") for _, q, _ in self.fixture.requests[4:14]], [
            "get_types_list", "handshake", "get_profile", "get_localization", "get_preload_images",
            "get_epg_info", "get_modules", "get_all_channels", "get_events", "get_fav_ids",
        ])
        _, handshake, headers = self.fixture.for_action("handshake")[0]
        self.assertEqual(handshake["token"], "")
        self.assertEqual(handshake["prehash"], PROFILE["prehash"])
        self.assertNotIn("Authorization", headers)
        self.assertEqual(headers["Cookie"], "mac=02%3A00%3A00%3A00%3A00%3A01; stb_lang=en; timezone=America%2FLos_Angeles; adid=example-adid")
        _, profile, headers = self.fixture.for_action("get_profile")[0]
        self.assertEqual(headers["User-Agent"], API_USER_AGENT)
        self.assertEqual(headers["Authorization"], "Bearer fixture-token-1")
        self.assertEqual(headers["X-User-Agent"], "Model: MAG520; Link: WiFi")
        self.assertEqual(profile["hw_version"], "1.7-BD-00")
        self.assertEqual(profile["image_version"], "220")
        self.assertIn("PORTAL version: 5.6.10;", profile["ver"])
        self.assertEqual(profile["prehash"], handshake["prehash"])
        self.assertEqual(profile["sn"], PROFILE["sn"])
        self.assertEqual(profile["device_id2"], PROFILE["device_id2"])
        self.assertEqual(json.loads(profile["metrics"])["random"], "SERVER-Challenge")
        self.assertEqual(self.portal.media_user_agent, MEDIA_USER_AGENT)

        items, pages = self.portal.get_channels_page("8", 1)
        self.assertEqual(pages, 1)
        link = self.portal.resolve_playback(items[0])
        self.assertEqual(link.url, "https://media.example.invalid/a.m3u8?token=x%2By")
        _, query, _ = self.fixture.for_action("create_link")[0]
        for key, expected in {
            "cmd": "ffrt http:///ch/42", "series": "", "forced_storage": "0",
            "disable_ad": "0", "download": "0", "force_ch_link_check": "0",
        }.items():
            self.assertEqual(query[key], expected)
        self.assertEqual(self.fixture.for_action("set_last_id")[0][1]["id"], "42")
        self.assertEqual(len(self.fixture.for_action("handshake")), 1)

    def test_provisioned_overrides_are_used_on_the_wire(self):
        device_id2 = "0123456789AbCdEf" * 2
        custom = make_portal(ORIGIN + "/stalker_portal/server/load.php", MAC, dict(
            PROFILE, hw_version="custom-hardware", image_version="321", portal_version="7.2.1",
            user_agent="custom-API", media_user_agent="custom-media", device_id2=device_id2,
            signature="custom-signature",
        ))
        self.assertIsInstance(custom, StbEmuMag520Portal)
        custom.session.get = Mock(side_effect=self.fixture)
        custom.get_profile()
        _, query, headers = self.fixture.for_action("get_profile")[0]
        self.assertEqual(query["device_id2"], device_id2)
        self.assertEqual(query["signature"], "custom-signature")
        self.assertEqual(query["hw_version"], "custom-hardware")
        self.assertEqual(query["image_version"], "321")
        self.assertIn("PORTAL version: 7.2.1;", query["ver"])
        self.assertEqual(headers["User-Agent"], "custom-API")
        self.assertEqual(custom.media_user_agent, "custom-media")

    def test_vod_link_and_release(self):
        link = self.portal.resolve_playback({"item_type": "episode", "movie_id": "2", "season_id": "3", "id": "4"})
        self.assertEqual(link.url, "https://media.example.invalid/b.mp4?st=x%2By&e=1234")
        self.assertEqual(self.fixture.for_action("get_ordered_list")[0][1]["episode_id"], "4")
        _, query, _ = self.fixture.for_action("create_link")[0]
        self.assertEqual((query["cmd"], query["series"], query["forced_storage"]), ("/media/file_77.mpg", "1", ""))
        self.portal.finish_playback(link, 15)
        release = self.fixture.for_action("del_link")[0][1]
        self.assertEqual(release["item"], "ffmpeg https://media.example.invalid/b.mp4?st=x%2By")
        self.assertEqual(release["e"], "1234")
        self.assertEqual(self.fixture.for_action("set_not_ended")[0][1]["end_time"], 15)

    def test_episode_retries_rejected_source_url_with_file_reference(self):
        source = "http://media.example.invalid/episode-2.mp4"
        file_ref = "/media/file_77.mpg"

        def episode_file(url, **kwargs):
            observed = self.fixture(url, **kwargs)
            params = kwargs.get("params") or {}
            if params.get("action") == "get_ordered_list":
                return response({"data": [{"id": "77", "is_file": True, "cmd": source}]})
            if params.get("action") == "create_link" and params["cmd"] == source:
                return response({"cmd": "", "error": "nothing_to_play"})
            return observed

        self.portal.session.get.side_effect = episode_file
        episode = {"item_type": "episode", "movie_id": "2", "season_id": "3", "episode_id": "4", "episode_number": "2"}
        link = self.portal.resolve_playback(episode)
        self.assertEqual((link.video_id, link.file_id, link.series), ("2", "77", "2"))
        self.assertEqual(link.url, "https://media.example.invalid/b.mp4?st=x%2By&e=1234")
        self.assertEqual(episode_download_job(self.portal, episode, Path("downloads")).resolve_url(), link.url)
        queries = [query for _, query, _ in self.fixture.for_action("create_link")]
        self.assertEqual([(query["cmd"], query["series"]) for query in queries], [(source, "2"), (file_ref, "2")] * 2)

    def test_html_catalog_errors_are_visible_for_live_and_vod(self):
        self.fixture.category_error = response(text="<html>private server response</html>")
        for load in (self.portal.get_itv_categories, self.portal.get_vod_categories):
            with self.subTest(load=load.__name__), self.assertRaisesRegex(
                StalkerPortalError, "HTML page instead of JSON",
            ):
                load()
        self.fixture.category_error = None
        self.assertEqual(self.portal.get_itv_categories()[0]["name"], "News")

    def test_reports_http_200_authorization_failure_after_one_refresh(self):
        self.fixture.category_error = response(text="Authorization failed.")
        with self.assertRaisesRegex(StalkerPortalError, "itv/get_genres was not authorized"):
            self.portal.get_itv_categories()
        self.assertEqual(self.fixture.token_count, 2)
        with self.assertRaisesRegex(StalkerPortalError, "vod/get_categories was not authorized"):
            self.portal.get_vod_categories()
        self.assertEqual(self.fixture.token_count, 4)

    def test_uses_replacement_profile_token_for_catalog(self):
        self.fixture.profile_token = "replacement-profile-token"
        self.portal.get_itv_categories()
        _, _, headers = self.fixture.for_action("get_genres")[0]
        self.assertEqual(headers["Authorization"], "Bearer replacement-profile-token")

    def test_refreshes_once_for_expired_session(self):
        self.portal.get_itv_categories()
        self.fixture.reject_next_genres = True
        self.portal.get_itv_categories()
        self.assertEqual(self.fixture.token_count, 2)
        self.assertEqual(self.fixture.for_action("get_genres")[-1][2]["Authorization"], "Bearer fixture-token-2")
        self.assertEqual(len(self.fixture.for_action("get_types_list")), 1)

    def test_does_not_follow_cross_origin_redirect(self):
        self.portal.session.get.side_effect = None
        self.portal.session.get.return_value = response(status=302, headers={
            "Location": "https://other.example.invalid/c/index.html",
        })
        with self.assertRaisesRegex(StalkerPortalError, "different origin"):
            self.portal.get_profile()
        self.portal.session.get.assert_called_once()

    def test_movie_uses_file_listing_and_falls_back_after_link_rejection(self):
        playlist = "ffmpeg https://media.example.invalid/playlist.m3u8"
        managed = "/media/file_88.mpg"

        def mixed_files(url, **kwargs):
            observed = self.fixture(url, **kwargs)
            params = kwargs.get("params") or {}
            if params.get("action") == "get_ordered_list":
                return response({
                    "data": [
                        {"id": "77", "is_file": True, "cmd": playlist},
                        {"id": "88", "is_file": True, "cmd": managed},
                    ],
                })
            if params.get("action") == "create_link" and params["cmd"] == playlist:
                return response({"cmd": "", "error": "File unavailable"})
            return observed

        self.portal.session.get.side_effect = mixed_files
        link = self.portal.resolve_playback({
            "item_type": "vod", "movie_id": "11", "cmd": "/media/file_11.mpg",
        })
        self.assertIn(".mp4?", link.url)
        self.assertEqual((link.video_id, link.file_id), ("11", "88"))
        self.assertEqual(len(self.fixture.for_action("get_ordered_list")), 1)
        self.assertEqual([q["cmd"] for _, q, _ in self.fixture.for_action("create_link")], [playlist, managed])

    def test_player_uses_configured_content_agent_without_portal_headers(self):
        self.portal.media_user_agent = "configured playback agent"
        media_url = "https://media.example.invalid/channel.m3u8?token=sample"
        screen = DetailScreen(item={}, portal_url=ORIGIN, mac=MAC, portal=self.portal)
        screen._stream_url = media_url
        screen._playback_link = PlaybackLink(media_url, media_url)
        screen._set_status = Mock()
        with patch("media_hub_tui.screens.detail_screen.load_config", return_value={"media_player": "mpv"}), patch(
            "media_hub_tui.screens.detail_screen.subprocess.Popen",
        ) as run:
            screen._launch_player()
        run.assert_called_once_with(["mpv", "--user-agent=configured playback agent", media_url], env=None)

    def test_legacy_config_still_uses_standard_client(self):
        legacy = make_portal(ORIGIN, MAC, {})
        self.assertIs(type(legacy), StalkerPortal)
        self.assertEqual(legacy.generate_headers()["X-User-Agent"], "Model: MAG250; Link: WiFi")


class StbEmuSetupTests(IsolatedAsyncioTestCase):
    async def test_failed_tabs_are_retryable(self):
        app = App()
        async with app.run_test(size=(100, 45)) as pilot:
            screen = BrowserScreen(ORIGIN, MAC)
            screen.load_categories = Mock()
            await app.push_screen(screen)
            await pilot.pause()
            tabs = screen.query_one("#tabs", TabbedContent)
            for tab in ("tab-live", "tab-vod"):
                tabs.active = tab
                await pilot.pause()
                self.assertIn(tab, screen._loading_tabs)
                screen._finish_categories(tab, None, "Authorization failed.")
                self.assertNotIn(tab, screen._loaded_tabs)
                self.assertNotIn(tab, screen._loading_tabs)
                screen.action_reload_categories()
                screen.load_categories.assert_called_with(tab)
                self.assertIn(tab, screen._loading_tabs)
                screen._finish_categories(tab, [])
                self.assertIn(tab, screen._loaded_tabs)

    async def test_fields_visible_in_mode_and_saved_as_overrides(self):
        supplied = {**PROFILE, "portal_url": ORIGIN, "mac": MAC}
        with patch("media_hub_tui.screens.setup_screen.load_config", return_value=supplied), patch(
            "media_hub_tui.screens.setup_screen.save_config",
        ) as save, patch("media_hub_tui.screens.browser_screen.BrowserScreen._queue_categories"):
            app = App()
            async with app.run_test(size=(100, 55)) as pilot:
                screen = SetupScreen()
                await app.push_screen(screen)
                await pilot.pause()
                self.assertEqual(screen.query_one("#portal-mode", Select).value, MODE)
                self.assertTrue(screen.query_one("#mag520-fields").display)
                self.assertEqual(screen.query_one("#hw-version", Input).value, "1.7-BD-00")
                self.assertEqual(screen.query_one("#image-version", Input).value, "220")
                self.assertEqual(screen.query_one("#media-user-agent", Input).value, MEDIA_USER_AGENT)
                screen.query_one("#portal-version", Input).value = "9.1.1"
                screen.query_one("#user-agent", Input).value = "API setting"
                screen.query_one("#media-user-agent", Input).value = "media setting"
                screen.on_connect()
                await pilot.pause()
                saved = save.call_args.args[0]
                self.assertEqual(saved["portal_version"], "9.1.1")
                self.assertEqual(saved["user_agent"], "API setting")
                self.assertEqual(saved["media_user_agent"], "media setting")
                self.assertEqual(app.screen._portal.media_user_agent, "media setting")
