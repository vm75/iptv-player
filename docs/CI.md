# CI

Rust CI runs on demand on Ubuntu 24.04. Choose **backend** for shared Rust service tests or **workspace** for the full Rust test suite, including GTK. The workspace scope installs GTK and GStreamer development packages. Each scope caches its build separately, and a new run cancels older runs of the same scope and ref.

```sh
gh workflow run rust.yml --ref main -f scope=backend
gh workflow run rust.yml --ref main -f scope=workspace
```

GitHub requires manually dispatched workflows to exist on the default branch (`main`). See the [repository guide](../AGENTS.md#development-and-verification) for local Rust and Python test commands and the [mockup guide](../mockup/README.md#validate) for Playwright.

Baseline run 47271497360 spent 130 seconds compiling/testing and 34 seconds installing system dependencies. A builder container is deferred until measured warm-cache workspace runs show native dependency setup is worth optimizing. No container registry credentials or new package publishing permissions are required for the current approach.

## Android TV A1

The Android TV workflow runs on changes to the TV host, shared UI or mockup on `main` and `a1-tv-followup`, and can be dispatched manually once it is available on the default branch. It assembles and lints the debug APK, publishes it and its SHA-256 in the `android-tv-debug` artifact, and runs shared UI and approved mockup Playwright checks. Check the complete workflow conclusion before treating the artifact as browser-tested. CI does not establish emulator or Chromecast playback, rendering, keyboard or remote acceptance. The [A0/A1 verification record](A0-A1-VERIFICATION.md) tracks those separately.
