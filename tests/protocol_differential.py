"""Compare actual Python/Rust HTTP requests against the same synthetic portal.

Run after cargo build --locked -p iptv-providers --example a2_protocol_probe.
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

from stalker_tui.lib.stalker import StalkerPortal
from stalker_tui.lib.stbemu import StbEmuMag520Portal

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
        elif action == "get_all_channels":
            body = json.dumps({"js": {"data": [{"id": "1", "name": "News", "tv_genre_id": "1"}]}})
        elif action in ("get_types_list", "get_fav_ids", "get_active_recordings"):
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
        server.mode, server.trace = mode, []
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
            python_trace = server.trace[:]
            server.trace.clear()
            subprocess.run([BINARY, url, mode], check=True, timeout=60)
            rust_trace = server.trace[:]
            self.assertEqual(normalize(python_trace), normalize(rust_trace))
            # Keep wire ordering differences visible without silently treating
            # the normalized gate as complete byte-for-byte parity.
            differences = [i for i, (p, r) in enumerate(zip(python_trace, rust_trace))
                           if [k for k, _ in p[2]] != [k for k, _ in r[2]]]
            if differences:
                print(f"{mode}: query-key ordering differs at request indices {differences}")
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
