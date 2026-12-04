# CI
Rust CI is manually dispatched. Choose **backend** for shared Rust services or **workspace** for the complete desktop build and milestone acceptance. The backend job skips GTK/GStreamer system packages; both scopes cache compiled dependencies independently. Concurrent runs of the same scope and ref cancel older runs. The runner is Ubuntu 24.04.

```sh
gh workflow run rust.yml --ref main -f scope=backend
gh workflow run rust.yml --ref main -f scope=workspace
```

GitHub requires workflow_dispatch workflows to exist on the repository default branch. Set the default branch to main in repository settings (currently stalker-tui) before using these commands, unless a matching manual workflow is installed on that branch.

Baseline run 47271497360 spent 130 seconds compiling/testing and 34 seconds installing system dependencies. A builder container is deferred until measured warm-cache workspace runs show native dependency setup is worth optimizing. No container registry credentials or new package publishing permissions are required for the current approach.
