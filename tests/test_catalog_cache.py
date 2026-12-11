"""Offline coverage for persisted catalog snapshots and background refresh."""

from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import IsolatedAsyncioTestCase, TestCase
from unittest.mock import Mock, patch

import requests
from textual.app import App
from textual.widgets import OptionList, Static, TabbedContent

from media_hub_tui.catalog_cache import CatalogCache, catalog_rows
from media_hub_tui.lib.stalker import StalkerPortal, StalkerPortalError
from media_hub_tui.screens.browser_screen import BrowserScreen, CatalogView, CategoryItem, ContentItem
from media_hub_tui.screens.series_screen import SeriesScreen

PORTAL = "https://portal.example.invalid"
MAC = "02:00:00:00:00:01"
CONFIG = {"portal_mode": "legacy", "sn": "profile1"}
CATEGORY = {"name": "Shows", "category_id": "10", "category_type": "Series"}
SHOW = {"id": "100", "name": "Saved show", "item_type": "series"}
SEASON = {"id": "20", "season_id": "20", "name": "Season 1"}
RECORD = ("content", "tab-series", "10", "", False)


class CacheTests(TestCase):
    def test_snapshot_survives_restart_and_stays_in_its_account_scope(self):
        with TemporaryDirectory() as tmp:
            cache = CatalogCache(PORTAL, MAC, CONFIG, tmp)
            rows = catalog_rows([
                {**SHOW, "token": "private-token", "cmd": "https://media.example.invalid/title?token=private"},
                {"id": "42", "cmd": "ffrt http:///ch/42"},
            ])
            cache.write(RECORD, {"pages": [rows], "total": 1})
            restored = CatalogCache(PORTAL + "/", MAC, CONFIG, tmp)
            self.assertEqual(restored.read(RECORD)["pages"][0], [SHOW, {"id": "42", "cmd": "ffrt http:///ch/42"}])
            self.assertIsNone(CatalogCache(PORTAL, "02:00:00:00:00:02", CONFIG, tmp).read(RECORD))
            self.assertIsNone(CatalogCache(PORTAL, MAC, dict(CONFIG, sn="profile2"), tmp).read(RECORD))
            path, = Path(tmp).rglob("*.json")
            self.assertNotIn("private", path.read_text())
            path.write_text("{")
            self.assertIsNone(restored.read(RECORD))


    def test_malformed_standard_catalog_replies_are_errors_not_empty_snapshots(self):
        portal = StalkerPortal(PORTAL, MAC)
        portal.ensure_token = Mock()
        reply = requests.Response()
        reply.status_code = 200
        reply._content = b"<html>Portal unavailable</html>"
        portal.make_request_with_retries = Mock(return_value=reply)
        with self.assertRaises(StalkerPortalError):
            portal.get_itv_categories()
        with self.assertRaises(StalkerPortalError):
            portal.get_vod_page("1", 1)


class BrowserCacheTests(IsolatedAsyncioTestCase):
    def seed(self, tmp):
        cache = CatalogCache(PORTAL, MAC, CONFIG, tmp)
        cache.write(("active-tab",), "tab-series")
        cache.write(("categories", "tab-series"), [CATEGORY])
        cache.write(("selection", "tab-series"), {"category_id": "10", "favorites": False})
        cache.write(RECORD, {"pages": [[SHOW], [{"id": "101", "name": "Saved second page"}]], "total": 3})
        return cache

    async def test_startup_shows_cached_tab_and_pages_before_network_finishes(self):
        portal = Mock()
        portal.get_series_categories.return_value = [dict(CATEGORY, name="Fresh categories")]
        portal.get_series_page.side_effect = [
            ([dict(SHOW, name="Fresh show")], 4),
            ([], 4),  # The Series tab can filter all movies out of a portal page.
            ([{"id": "102", "name": "Fresh third page"}], 4),
            ([{"id": "103", "name": "Fresh fourth page"}], 4),
        ]
        with TemporaryDirectory() as tmp:
            cache = self.seed(tmp)
            app = App()
            async with app.run_test(size=(100, 44)) as pilot:
                screen = BrowserScreen(PORTAL, MAC, portal=portal, config=CONFIG, cache=cache)
                screen.load_categories = Mock()
                screen._load_content_async = Mock()
                await app.push_screen(screen)
                await pilot.pause()
                screen.load_categories.assert_called_once_with("tab-series")
                self.assertEqual(screen.query_one("#tabs", TabbedContent).active, "tab-series")
                listing = screen.query_one("#series-content-list", OptionList)
                self.assertEqual(
                    [listing.get_option_at_index(i).item["name"] for i in range(listing.option_count)],
                    ["Saved show", "Saved second page"],
                )
                self.assertIn(
                    "Shows", [row.category["name"] for row in screen.query("#series-cat-list CategoryItem").results(CategoryItem)],
                )
                portal.get_series_page.assert_not_called()
                view = screen._views["tab-series"]
                with patch.object(app, "call_from_thread", side_effect=lambda callback, *args: callback(*args)):
                    BrowserScreen.load_categories.__wrapped__(screen, "tab-series")
                    screen._load_content_async.assert_called_once_with(view)
                    self.assertIn("Showing cached results", str(screen.query_one("#status-bar", Static).content))
                    with patch.object(screen, "_show_content_progress", wraps=screen._show_content_progress) as progress:
                        BrowserScreen._load_content_async.__wrapped__(screen, view)
                        progress.assert_called()
                self.assertTrue(view.fresh)
                self.assertEqual([call.kwargs["page_number"] for call in portal.get_series_page.call_args_list], [1, 2, 3, 4])
                self.assertEqual(cache.read(RECORD)["pages"][3][0]["name"], "Fresh fourth page")
                self.assertEqual(cache.read(("categories", "tab-series"))[0]["name"], "Fresh categories")
                self.assertEqual(listing.option_count, 3)
                self.assertTrue(all(isinstance(listing.get_option_at_index(i), ContentItem) for i in range(3)))
                screen._on_content_selected = Mock()
                screen.on_content_selected(OptionList.OptionSelected(listing, listing.get_option_at_index(2), 2))
                self.assertEqual(screen._on_content_selected.call_args.args[0]["name"], "Fresh fourth page")

    async def test_failed_refresh_and_late_callback_leave_the_current_view_intact(self):
        load_content = BrowserScreen._load_content_async.__wrapped__
        with TemporaryDirectory() as tmp, patch.object(BrowserScreen, "load_categories"), patch.object(
            BrowserScreen, "_load_content_async",
        ):
            cache = self.seed(tmp)
            app = App()
            async with app.run_test(size=(100, 44)) as pilot:
                screen = BrowserScreen(PORTAL, MAC, config=CONFIG, cache=cache)
                await app.push_screen(screen)
                await pilot.pause()
                previous = screen._views["tab-series"]
                screen._finish_categories("tab-series", None, "Portal offline.")
                screen._finish_content(previous, None, 0, "Portal offline.")
                self.assertEqual(previous.pages[0], [SHOW])
                self.assertIn("cached", str(screen.query_one("#status-bar", Static).content))
                current = CatalogView("tab-series", "11")
                screen._open_listing(current)
                self.assertTrue(previous.cancelled.is_set())
                with patch.object(screen, "_fetch_content_page") as fetch:
                    load_content(screen, previous)
                    fetch.assert_not_called()
                screen._finish_content(previous, [[{"id": "late"}]], 1)
                self.assertIs(screen._views["tab-series"], current)
                self.assertEqual(current.pages, [])
                self.assertEqual(cache.read(RECORD)["pages"][0], [SHOW])

    async def test_a_failed_later_page_does_not_replace_the_saved_list(self):
        portal = Mock()
        portal.get_series_page.side_effect = [
            ([dict(SHOW, name="Incomplete refresh")], 3),
            StalkerPortalError("Connection lost."),
        ]
        with TemporaryDirectory() as tmp, patch.object(BrowserScreen, "load_categories"):
            cache = self.seed(tmp)
            app = App()
            async with app.run_test(size=(100, 44)) as pilot:
                screen = BrowserScreen(PORTAL, MAC, portal=portal, config=CONFIG, cache=cache)
                await app.push_screen(screen)
                await pilot.pause()
                view = screen._views["tab-series"]
                with patch.object(app, "call_from_thread", side_effect=lambda callback, *args: callback(*args)):
                    BrowserScreen._load_content_async.__wrapped__(screen, view)
                self.assertEqual(portal.get_series_page.call_count, 2)
                self.assertEqual(cache.read(RECORD)["pages"][0], [SHOW])
                self.assertEqual(view.pages[0], [SHOW])
                status = str(screen.query_one("#status-bar", Static).content)
                self.assertIn("Connection lost", status)
                self.assertIn("Showing cached results", status)

    async def test_series_uses_cached_seasons_and_retains_them_on_failure(self):
        with TemporaryDirectory() as tmp, patch.object(SeriesScreen, "_load_entries") as refresh:
            cache = self.seed(tmp)
            cache.write(("seasons", "100"), [SEASON])
            app = App()
            async with app.run_test(size=(100, 44)) as pilot:
                screen = SeriesScreen(Mock(), SHOW, cache=cache)
                await app.push_screen(screen)
                await pilot.pause()
                refresh.assert_called_once()
                self.assertEqual(screen.entries, [SEASON])
                screen._show_entries(None, "Portal offline.")
                self.assertEqual(cache.read(("seasons", "100")), [SEASON])
                self.assertEqual(screen.entries, [SEASON])
