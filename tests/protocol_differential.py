"""Compare actual Python/Rust HTTP requests against the same synthetic portal.

Run after cargo build --locked -p media-hub-providers --example a2_protocol_probe.
The binary must be the local build. No live credentials or URLs are used.
"""
import hashlib
import json
import subprocess
import sys
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qsl, urlsplit

from media_hub_tui.lib.stalker import StalkerPortal
from media_hub_tui.lib.stbemu import StbEmuMag520Portal

MAC = "02:00:00:00:00:01"
MAG = {
    "sn": "FIXTURESERIAL", "device_id": "a" * 64, "device_id2": "Ab" * 32,
    "signature": "fixture-signature", "prehash": "c" * 40, "hw_version_2": "d" * 40,
    "adid": "fixture-adid", "timezone": "Europe/Paris", "user_agent": "fixture-api",
    "hw_version": "fixture-hw", "image_version": "221", "portal_version": "5.6.11",
}
BINARY = "target/debug/examples/a2_protocol_probe"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        url = urlsplit(self.path)
        query = parse_qsl(url.query, keep_blank_values=True)
        headers = {k.lower(): v for k, v in self.headers.items()}
        self.server.trace.append((self.command, url.path, query, headers))
        params = dict(query)
        action = params.get("action")
        status, body = 200, ""
        if url.path == "/":
            self.send_response(302)
            self.send_header("Location", "/custom/c/index.html")
            self.end_headers()
            return
        if url.path == "/custom/c/index.html":
            body = '<script src="main.js"></script>'
        elif url.path.endswith(".js") or url.path.endswith("load_js.php"):
            pass
        elif action == "handshake":
            if self.server.mode == "generic" and not params["token"]:
                status = 404
            else:
                body = json.dumps({"js": {"token": "handshake-token", "random": "ServerChallenge"}})
        elif action == "get_profile":
            body = json.dumps({"js": {"token": "profile-token"}})
        elif action == "get_categories":
            body = json.dumps({"js": [{"id": "4", "title": "Movies"}, {"id": "5", "title": "TV Series"}]})
        elif action == "get_ordered_list":
            if params.get("episode_id", "0") == "201":
                rows = [{"id":"333","is_file":1,"cmd":"/media/file_333.mpg"}]
                total, size = 1, 1
            elif params.get("season_id", "0") == "102":
                rows = [{"id":"201","episode_id":"201","series_number":7,"name":"Episode 7"}]
                total, size = 1, 1
            elif params.get("movie_id", "0") == "2":
                rows = [{"id":"102","season_id":"102","season_number":2,"name":"Season 2"}]
                total, size = 1, 1
            else:
                rows = ([{"id":"7","name":"Movie"},{"id":"2","name":"Series","is_series":1}]
                        if params["p"] == "1" else [{"id":"9","name":"Movie 2"}])
                total, size = 3, 2
            body = json.dumps({"js":{"data":rows,"total_items":total,"max_page_items":size}})
        elif action == "get_movie_details":
            body = json.dumps({"js":{"name":"Movie","description":"Fixture plot"}})
        elif action == "get_genres":
            body = json.dumps({"js":[{"id":"1","title":"News"}]})
        elif action in ("get_main_info","get_payment_info","get_agreement_info","get_terms_info"):
            body = json.dumps({"js":{}})
        elif action == "get_short_epg":
            body = json.dumps({"js":[{"name":"News"}]})
        elif action == "create_link":
            command = ("ffrt https://media.invalid/live" if params["type"] == "itv"
                       else "ffmpeg https://media.invalid/episode?token=x%2By&e=123")
            body = json.dumps({"js":{"cmd":command}})
        elif action == "get_fav_ids":
            body = json.dumps({"js":self.server.favorites})
        elif action == "set_fav":
            self.server.favorites = params["fav_ch"].split(",")
            body = json.dumps({"js":True})
        elif action == "set_last_id":
            body = json.dumps({"js":True})
        elif action in ("del_link","set_not_ended"):
            body = json.dumps({"js":True})
        elif action == "get_all_channels":
            body = json.dumps({"js": {"data": [{"id": "1", "name": "News", "tv_genre_id": "1"}]}})
        elif action in ("get_types_list", "get_active_recordings"):
            body = json.dumps({"js": []})
        elif action in ("get_localization", "get_preload_images", "get_epg_info",
                        "get_modules", "get_events", "get_all_fav_channels"):
            body = json.dumps({"js": {}})
        else:
            status = 500
        encoded = body.encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(encoded)))
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(encoded)


def normalize(trace):
    """Normalize only nondeterminism and JSON formatting; keep request order."""
    normalized = []
    for method, path, pairs, headers in trace:
        params = dict(pairs)
        if len(params) != len(pairs):
            raise AssertionError("duplicate query key")
        action = params.get("action")
        if action == "handshake" and params.get("token"):
            token = params["token"]
            assert len(token) == 32 and token.isascii() and token.isalnum() and token == token.upper()
            assert params["prehash"] == hashlib.sha1(token.encode()).hexdigest()
            params["token"] = "<generated-token>"
            params["prehash"] = "<generated-prehash>"
        if "timestamp" in params:
            assert int(params["timestamp"]) > 0
            params["timestamp"] = "<timestamp>"
        if "metrics" in params:
            params["metrics"] = json.loads(params["metrics"])
        # Header name capitalization and absence of an empty Cookie field are
        # transport differences. Query-key order and exact metrics bytes are
        # tracked separately; this first gate compares decoded values.
        selected = {key: headers.get(key, "") for key in (
            "authorization", "cookie", "user-agent", "referer", "x-user-agent",
        )}
        normalized.append((method, path, params, selected))
    return normalized


class Differential(unittest.TestCase):
    def compare(self, mode):
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        server.mode, server.trace, server.favorites = mode, [], ["22","9"]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        url = f"http://127.0.0.1:{server.server_port}"
        try:
            if mode == "generic":
                portal = StalkerPortal(url, MAC, user_agent="fixture-api")
            else:
                portal = StbEmuMag520Portal(url, MAC, MAG)
            with portal:
                portal.handshake()
                portal.get_profile()
                if mode == "mag520":
                    portal.initialize()
                    portal.poll_events()
                self.assertEqual([x["category_id"] for x in portal.get_vod_categories()], ["4"])
                rows1, _ = portal.get_vod_page("4",1)
                rows2, _ = portal.get_vod_page("4",2)
                self.assertEqual([str(x["id"]) for x in rows1 + rows2], ["7","9"])
                self.assertEqual(portal.get_movie_details("7")["name"],"Movie")
                self.assertEqual(portal.get_seasons("2")[0]["season_id"],"102")
                self.assertEqual(portal.get_episodes("2","102")[0]["episode_id"],"201")
                if mode == "mag520":
                    self.assertEqual(portal.get_itv_categories()[0]["category_id"],"1")
                    live = portal.resolve_playback({"item_type":"channel","channel_id":"1","cmd":"ffrt http:///ch/1"})
                    self.assertEqual(live.url,"https://media.invalid/live")
                    self.assertEqual(len(portal.short_epg("1")),1)
                    link = portal.resolve_playback({"item_type":"episode","movie_id":"2",
                        "season_id":"102","episode_id":"201","episode_number":7})
                    self.assertEqual(link.url,"https://media.invalid/episode?token=x%2By&e=123")
                    portal.finish_playback(link,41)
                self.assertEqual(portal.toggle_portal_favorite("7")[1], ["22","9","7"])
            python_trace = server.trace[:]
            server.trace.clear()
            server.favorites = ["22","9"]
            subprocess.run([BINARY, url, mode], check=True, timeout=60)
            rust_trace = server.trace[:]
            self.assertEqual(normalize(python_trace), normalize(rust_trace))
            # Keep wire ordering differences visible without silently treating
            # the normalized gate as complete byte-for-byte parity.
            differences = [i for i, (p, r) in enumerate(zip(python_trace, rust_trace))
                           if [k for k, _ in p[2]] != [k for k, _ in r[2]]]
            self.assertEqual(differences, [], f"{mode}: query-key order differs")
        finally:
            server.shutdown()
            server.server_close()
            thread.join()

    def test_generic(self):
        self.compare("generic")

    def test_mag520(self):
        self.compare("mag520")


if __name__ == "__main__":
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        BINARY = sys.argv.pop(1)
    unittest.main()
