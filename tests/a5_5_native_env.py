"""Native environment subprocess tests; no containers or real credentials."""
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import unittest
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parent.parent
BINARY = ROOT / "target/debug/media-hub-server"

class NativeEnvironment(unittest.TestCase):
    def run_case(self, dotenv, explicit, expected):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            config = {
                "listen": f"127.0.0.1:{port}", "database": "library.sqlite",
                "accounts": [{"id": "home", "label": "Fixture", "settings": "portal.json"}],
                "clients": [{"id": "tv", "token": "a"*64, "account": "home", "profile": "Default"}],
            }
            portal = {
                "endpoint": "http://127.0.0.1:1", "mac": "02:00:00:00:00:01",
                "serial": "FIXTURESERIAL", "device_id": "a"*64, "device_id2": "b"*64,
                "signature": "fixture-signature", "prehash": "c"*40, "hw_version_2": "d"*40,
                "adid": "fixture-adid", "profile": "Default", "mag520": False,
            }
            for name, value in (("server.json", config), ("portal.json", portal)):
                path = root / name
                path.write_text(json.dumps(value))
                path.chmod(0o600)
            if dotenv is not None:
                (root / ".env").write_text(dotenv.format(root=root))
                (root / ".env").chmod(0o600)
            env = {k: v for k, v in os.environ.items() if not k.startswith("MEDIA_HUB_")}
            if explicit is not None:
                env["MEDIA_HUB_DOWNLOAD_DIR"] = str(root / explicit)
            with (root / "server.log").open("w") as log:
                process = subprocess.Popen([BINARY, root / "server.json"], cwd=root, env=env,
                                           stdout=log, stderr=log)
                try:
                    deadline = time.monotonic() + 20
                    while True:
                        self.assertIsNone(process.poll(), "Server exited before readiness")
                        try:
                            with urlopen(f"http://127.0.0.1:{port}/api/v1/health", timeout=1) as response:
                                if json.load(response)["status"] == "ready":
                                    break
                        except OSError:
                            pass
                        self.assertLess(time.monotonic(), deadline, "Server never became ready")
                        time.sleep(0.1)
                    if expected:
                        self.assertTrue((root / expected).is_dir())
                    self.assertEqual((root / "dotenv-media").exists(), expected == "dotenv-media")
                finally:
                    process.terminate()
                    try:
                        process.wait(timeout=25)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
                        self.fail("Server did not stop gracefully")
                self.assertEqual(process.returncode, 0)

    def test_missing_file(self):
        self.run_case(None, None, None)

    def test_automatic_loading(self):
        self.run_case("MEDIA_HUB_DOWNLOAD_DIR='{root}/dotenv-media'\n", None, "dotenv-media")

    def test_explicit_process_environment_wins(self):
        self.run_case("MEDIA_HUB_DOWNLOAD_DIR='{root}/dotenv-media'\n", "explicit-media", "explicit-media")

if __name__ == "__main__":
    unittest.main()
