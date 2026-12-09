"""Launch the production Rust browser entry against an authorized synthetic portal."""
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import threading
from http.server import ThreadingHTTPServer

from a2_server_integration import Portal

ROOT = Path(__file__).resolve().parent.parent


class BrowserPortal(Portal):
    def do_GET(self):
        if not self.path.startswith("/media/"):
            return super().do_GET()
        if self.headers.get("Authorization") or self.headers.get("Cookie"):
            return self.send(403, b"")
        video = self.server.video
        range_value = self.headers.get("Range")
        if not range_value:
            return self.send(200, video, self.server.video_type)
        match = re.fullmatch(r"bytes=(\d+)-(\d*)", range_value)
        if not match or int(match[1]) >= len(video):
            return self.send(416, b"")
        start = int(match[1])
        end = min(int(match[2]) if match[2] else len(video) - 1, len(video) - 1)
        self.send_response(206)
        self.send_header("Content-Type", self.server.video_type)
        self.send_header("Content-Range", f"bytes {start}-{end}/{len(video)}")
        self.send_header("Content-Length", str(end - start + 1))
        self.end_headers()
        self.wfile.write(video[start:end + 1])


def main():
    with tempfile.TemporaryDirectory() as directory, ThreadingHTTPServer(("127.0.0.1", 0), BrowserPortal) as portal:
        root = Path(directory)
        webm = os.environ.get("IPTV_BROWSER_TEST_FORMAT") == "webm"
        video = root / ("video.webm" if webm else "video.mp4")
        encoding = ["-c:v", "libvpx", "-deadline", "realtime"] if webm else [
            "-c:v", "libx264", "-preset", "ultrafast", "-movflags", "+faststart",
        ]
        subprocess.run([
            "ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
            "testsrc2=size=160x90:rate=15", "-t", "60", *encoding, "-threads", "1", str(video),
        ], check=True)
        portal.mode, portal.trace, portal.leaked = "mag520", [], False
        portal.video = video.read_bytes()
        portal.video_type = "video/webm" if webm else "video/mp4"
        thread = threading.Thread(target=portal.serve_forever, daemon=True)
        thread.start()
        config = {
            "listen": os.environ["IPTV_BROWSER_TEST_LISTEN"], "database": "library.sqlite",
            "web_ui": str(ROOT / "apps/web-ui/dist-browser"),
            "accounts": [{"id": "home", "label": "Fixture portal", "settings": "portal.json"}],
            "clients": [
                {"id": "browser", "token": "a" * 64, "account": "home", "profile": "Default"},
                {"id": "reader", "token": "b" * 64, "account": "home", "profile": "Other grant"},
            ],
        }
        settings = {
            "endpoint": f"http://127.0.0.1:{portal.server_port}",
            "mac": "02:00:00:00:00:01", "serial": "FIXTURESERIAL",
            "device_id": "a" * 64, "device_id2": "Ab" * 32,
            "signature": "fixture-signature", "prehash": "c" * 40,
            "hw_version_2": "d" * 40, "adid": "fixture-adid",
            "profile": "Default", "mag520": True, "timezone": "Europe/Paris",
            "user_agent": "fixture-api", "media_user_agent": "fixture-media",
        }
        for name, data in (("server.json", config), ("portal.json", settings)):
            path = root / name
            path.write_text(json.dumps(data))
            path.chmod(0o600)
        with subprocess.Popen([ROOT / "target/debug/iptv-server", root / "server.json"]) as process:
            signal.signal(signal.SIGTERM, lambda *_: process.terminate())
            try:
                return process.wait()
            finally:
                portal.shutdown()
                thread.join()


if __name__ == "__main__":
    raise SystemExit(main())
