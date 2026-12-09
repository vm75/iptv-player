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


# MediaServiceCore also uses OkHttp 3's Kotlin accessors. Adapt only the exact
# calls in the pinned sources; don't suppress compiler errors or downgrade OkHttp.
core = root / "MediaServiceCore"
expected = "42384aa92f8a4ba9051e36ac9fd2fbe520710721"
actual = subprocess.check_output(["git", "-C", str(core), "rev-parse", "HEAD"], text=True).strip()
if actual != expected:
    raise SystemExit(f"Unexpected MediaServiceCore revision: {actual}")

base = core / "youtubeapi/src/main/java/com/liskovsoft"
edits = {
    "googleapi/drive3/DriveServiceInt.kt": [
        ("import okhttp3.MediaType\n", "import okhttp3.MediaType.Companion.toMediaTypeOrNull\n", 1),
        ("MediaType.parse(FILE_MIME_TYPE)", "FILE_MIME_TYPE.toMediaTypeOrNull()", 2),
    ],
    "googlecommon/common/helpers/RetrofitOkHttpHelper.kt": [
        ("request.headers()", "request.headers", 1),
        ("request.url()", "request.url", 2),
    ],
    "youtubeapi/app/nsigsolver/common/InfoExtractor.kt": [
        ("it.body()?.string()", "it.body?.string()", 1),
    ],
    "youtubeapi/app/potokennp2/misc/JavaScriptUtil.kt": [
        ('").body()?.string()', '").body?.string()', 1),
    ],
    "youtubeapi/innertube/initialresponse/InitialResponseService.kt": [
        ("response.body()?.string()", "response.body?.string()", 1),
    ],
}
for name in ("PoTokenV8", "PoTokenWebView", "PoTokenWebView2", "PoTokenWebView3",
             "PoTokenWebView4", "TvPoTokenWebView4"):
    edits[f"youtubeapi/app/potokennp2/generators/{name}.kt"] = [
        ("response.code()", "response.code", 1),
        ("response.body() == null", "response.body == null", 1),
        ("response.body()?.string()", "response.body?.string()", 1),
    ]

pending = []
for relative, replacements in edits.items():
    source = base / relative
    original = source.read_bytes()
    updated = original
    newline = b"\r\n" if b"\r\n" in original else b"\n"
    for old, new, count in replacements:
        old = old.encode().replace(b"\n", newline)
        new = new.encode().replace(b"\n", newline)
        if updated.count(old) == count:
            updated = updated.replace(old, new)
        elif old not in updated and updated.count(new) >= count:
            continue  # Already patched.
        else:
            raise SystemExit(f"Unexpected upstream source: {source}: {old!r}")
    if updated != original:
        pending.append((source, updated))
for source, updated in pending:
    source.write_bytes(updated)
print(f"MediaServiceCore OkHttp compatibility: {len(pending)} files updated.")
