"""Series navigation, episode resolution and download scope tests."""

import asyncio
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Event
from types import SimpleNamespace
from unittest import IsolatedAsyncioTestCase, TestCase
from unittest.mock import Mock, patch

import requests
from textual.widgets import Button

from media_hub_tui.app import StalkerApp
from media_hub_tui.download_manager import episode_download_job
from media_hub_tui.lib.stalker import StalkerPortalError
from media_hub_tui.lib.stbemu import StbEmuMag520Portal
from media_hub_tui.screens.browser_screen import BrowserScreen
from media_hub_tui.screens.detail_screen import DetailScreen
from media_hub_tui.screens.series_screen import SeriesEntry, SeriesScreen


SERIES = {"id": "101", "name": "Example Show", "is_series": "1", "item_type": "series"}
SEASON = {"id": "102", "name": "Season 1", "is_season": True, "season_number": "1"}
SEASON_TWO = {"id": "103", "name": "Season 2", "is_season": True, "season_number": "2"}
ORIGIN = "https://portal.example.invalid"
MAC = "02:00:00:00:00:01"
PROFILE = {
    "sn": "ABC1234567890",
    "device_id": "a" * 64,
    "device_id2": "b" * 32,
    "signature": "signature",
    "hw_version_2": "c" * 40,
    "prehash": "d" * 40,
}


def episode(episode_id, number):
    return {
        "id": episode_id, "name": f"Episode {number}", "is_episode": True,
        "series_number": str(number), "series": ["1", "2", "3"],
    }


def normalize_episode(row, season_id, season_title):
    return dict(
        row, item_type="episode", movie_id=SERIES["id"], season_id=season_id,
        episode_id=row["id"], episode_number=row["series_number"],
        series_title=SERIES["name"], season_title=season_title,
    )


class SeriesPortalTests(TestCase):
    def setUp(self):
        self.portal = StbEmuMag520Portal(ORIGIN, MAC, PROFILE)
        self.portal._bootstrapped = True
        self.portal.session.get = Mock(side_effect=self.portal_reply)
        self.calls = []
        self.fail_second_page = False

    def portal_reply(self, url, params, **kwargs):
        self.calls.append(params)
        action = params["action"]
        status = 200
        if action == "handshake":
            data = {"token": "token", "random": "challenge"}
        elif action == "get_profile":
            data = {"id": "profile"}
        elif action == "create_link":
            data = {"cmd": "ffmpeg https://media.example.invalid/v.mp4?st=example"}
        elif params.get("episode_id") not in ("0", None):
            data = {"data": [{"id": "900", "cmd": "/media/file_900.mpg", "is_file": True}]}
        elif params.get("season_id") not in ("0", None):
            if params["p"] == 1:
                data = {"total_items": "3", "max_page_items": 2, "data": [episode("401", 1), episode("402", 2)]}
            else:
                status = 503 if self.fail_second_page else 200
                data = {"data": [episode("403", 3)]}
        else:
            data = {"total_items": "2", "max_page_items": 2, "data": [SEASON, SEASON_TWO]}
        response = requests.Response()
        response.status_code = status
        response._content = json.dumps({"js": data}).encode()
        return response

    def test_loads_all_pages_and_sends_the_selected_episode_number(self):
        seasons = self.portal.get_seasons("101")
        self.assertEqual([item["season_id"] for item in seasons], ["102", "103"])
        episodes = self.portal.get_episodes("101", seasons[0]["season_id"])
        self.assertEqual([item["episode_id"] for item in episodes], ["401", "402", "403"])
        pages = [p["p"] for p in self.calls if p.get("season_id") == "102" and p.get("episode_id") == "0"]
        self.assertEqual(pages, [1, 2])
        self.assertTrue(self.portal.resolve_episode(episodes[1]).endswith("?st=example"))
        self.assertEqual(self.calls[-2]["episode_id"], "402")
        self.assertEqual(self.calls[-1]["series"], "2")
        self.assertEqual(self.calls[-1]["cmd"], "/media/file_900.mpg")

    def test_incomplete_season_fails_instead_of_queuing_a_partial_batch(self):
        self.fail_second_page = True
        with self.assertRaisesRegex(StalkerPortalError, "HTTP 503"):
            self.portal.get_episodes("101", "102")


class SeriesQueueTests(TestCase):
    def test_episode_links_are_resolved_when_downloads_start_and_order_is_preserved(self):
        portal = Mock()
        portal.media_user_agent = "Fixture Media UA"
        events = []
        done = Event()

        def resolve(item):
            events.append(("resolve", item["episode_id"]))
            return f"https://media.example.invalid/{item['episode_id']}.mp4"

        def run(cmd, **kwargs):
            events.append(("download", Path(cmd[-1]).stem))
            process = Mock()
            process.returncode = 0
            process.stdout = []
            return PopenFixture(process)

        portal.resolve_episode.side_effect = resolve
        with TemporaryDirectory() as tmp, patch("media_hub_tui.download_manager.Path.cwd", return_value=Path(tmp)), patch(
            "media_hub_tui.download_manager.subprocess.Popen", side_effect=run,
        ) as popen:
            app = StalkerApp()
            app.post_message = Mock(side_effect=lambda _: done.set() if app.downloads and app.downloads[-1].status == "done" else None)
            jobs = [
                episode_download_job(portal, normalize_episode(episode("401", 1), "102", "Season 1"), Path(tmp)),
                episode_download_job(portal, normalize_episode(episode("402", 2), "102", "Season 1"), Path(tmp)),
            ]
            self.assertEqual(events, [])
            self.assertEqual(app.enqueue_downloads(jobs + jobs), 2)
            self.assertTrue(done.wait(5))
            self.assertEqual(events, [("resolve", "401"), ("download", "401"), ("resolve", "402"), ("download", "402")])
            self.assertIn("Season 1 [102]", popen.call_args.args[0][popen.call_args.args[0].index("-o") + 1])
            self.assertTrue(popen.call_args.args[0][-1].endswith("/402.mp4"))


class PopenFixture:
    def __init__(self, process):
        self.process = process

    def __enter__(self):
        return self.process

    def __exit__(self, *exc):
        return False


class SeriesUITests(IsolatedAsyncioTestCase):
    async def test_browse_and_queue_one_episode_one_season_or_whole_series(self):
        portal = Mock(portal_url=ORIGIN, mac=MAC)
        seasons = [
            dict(SEASON, season_id="102", movie_id="101"),
            dict(SEASON_TWO, season_id="103", movie_id="101"),
        ]
        episode_rows = {
            "102": [normalize_episode(episode("401", 1), "102", "Season 1"),
                    normalize_episode(episode("402", 2), "102", "Season 1")],
            "103": [normalize_episode(episode("403", 1), "103", "Season 2")],
        }
        portal.get_episodes.side_effect = lambda _movie, season: episode_rows[season]
        app = StalkerApp()
        app.enqueue_downloads = Mock(return_value=1)
        with patch.object(BrowserScreen, "_queue_categories"), patch.object(SeriesScreen, "_load_entries"), patch.object(
            DetailScreen, "resolve_stream",
        ):
            async with app.run_test(size=(100, 42)) as pilot:
                browser = BrowserScreen(ORIGIN, MAC, portal=portal)
                await app.push_screen(browser)
                browser._on_content_selected(SERIES)
                await pilot.pause()
                series = app.screen
                self.assertIsInstance(series, SeriesScreen)
                self.assertEqual(str(series.query_one("#download-group", Button).label), "Download whole series")
                series._show_entries(seasons)
                whole = await self.prepare(app, series, seasons)
                self.assertEqual(len(whole), 3)
                series.on_select_entry(SimpleNamespace(item=SeriesEntry(seasons[0])))
                await pilot.pause()
                season = app.screen
                self.assertEqual(str(season.query_one("#download-group", Button).label), "Download season")
                episodes = season._episodes(seasons[0])
                season._show_entries(episodes)
                self.assertEqual(len(await self.prepare(app, season, episodes)), 2)
                season.on_select_entry(SimpleNamespace(item=SeriesEntry(episodes[0])))
                await pilot.pause()
                detail = app.screen
                self.assertEqual(str(detail.query_one("#btn-download", Button).label), "Download episode")
                detail._formats = [{"id": "best", "resolution": "Original"}]
                picker = detail.query_one("#format-list")
                picker.append(SeriesEntry(episodes[0]))
                await pilot.pause()
                picker.index = 0
                detail.on_start_download()
                job, = app.enqueue_downloads.call_args.args[0]
                self.assertIn("[401]", job.title)
                self.assertEqual(job.format_id, "best")
                self.assertIsNone(job.url)

    async def prepare(self, app, screen, entries):
        with patch.object(app, "call_from_thread", side_effect=lambda callback, *args: callback(*args)):
            SeriesScreen._prepare_downloads.__wrapped__(screen, entries)
            await asyncio.sleep(0)
        return app.enqueue_downloads.call_args.args[0]
