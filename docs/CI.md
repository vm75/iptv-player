# CI
Rust CI is manually dispatched. Choose **backend** for shared Rust services or **workspace** for the complete desktop build and milestone acceptance. The backend job skips GTK/GStreamer system packages; both scopes cache compiled dependencies independently. Concurrent runs of the same scope and ref cancel older runs. The Linux runner is Ubuntu 24.04. Choose **windows** for native x64 MSVC Slint and shared backend tests on Windows Server 2022; **workspace** now runs both the Linux workspace and the native Windows job. The Windows job installs matching official GStreamer 1.26.11 runtime/development SDKs and verifies checksums; GTK is excluded.

```sh
gh workflow run rust.yml --ref main -f scope=backend
gh workflow run rust.yml --ref main -f scope=workspace
gh workflow run rust.yml --ref main -f scope=windows
```

GitHub requires workflow_dispatch workflows to exist on the repository default branch (`main`). A successful Windows CI run checks native compilation and unit tests; interactive playback remains a separate manual acceptance test.

Baseline run 47271497360 spent 130 seconds compiling/testing and 34 seconds installing system dependencies. A builder container is deferred until measured warm-cache workspace runs show native dependency setup is worth optimizing. No container registry credentials or new package publishing permissions are required for the current approach.
