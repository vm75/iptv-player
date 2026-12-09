#!/usr/bin/env python3
"""Minimal compatibility patch for the pinned upstream engine.

Safe to run repeatedly on an already prepared engine. No protocol changes.
"""
import pathlib
import subprocess
import sys

if len(sys.argv) != 2:
    raise SystemExit("Usage: patch-smarttube-engine.py ENGINE_DIRECTORY")

root = pathlib.Path(sys.argv[1]).resolve()
shared = root / "SharedModules"
expected = "3ba376dd50714984705314680d9a28a24c06a96d"
actual = subprocess.check_output(["git", "-C", str(shared), "rev-parse", "HEAD"], text=True).strip()
if actual != expected:
    raise SystemExit(f"Unexpected SharedModules revision: {actual}")

source = shared / "sharedutils/src/main/java/com/liskovsoft/sharedutils/okhttp/DohProviders.kt"
original = source.read_bytes()
newline = b"\r\n" if b"\r\n" in original else b"\n"
old_import = b"import okhttp3.HttpUrl" + newline
new_import = old_import + b"import okhttp3.HttpUrl.Companion.toHttpUrlOrNull" + newline
old_call = b"HttpUrl.parse(s)"
new_call = b"s.toHttpUrlOrNull()"
if new_import in original and new_call in original and old_call not in original:
    print("SmartTube OkHttp compatibility patch already applied.")
elif original.count(old_import) == 1 and original.count(old_call) == 1 and new_import not in original:
    source.write_bytes(original.replace(old_import, new_import).replace(old_call, new_call))
    print("Applied SmartTube OkHttp 4 compatibility patch.")
else:
    raise SystemExit(f"Unexpected upstream source: {source}")
