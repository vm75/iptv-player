#!/usr/bin/env bash
# Capture actual Slint windows, resizing each running screen without relaunching.
set -euo pipefail
binary="${1:-target/debug/iptv-desktop-slint}"
output="${2:-target/m7-visual}"
mkdir -p "$output"
export SLINT_BACKEND="${SLINT_BACKEND:-winit}" LIBGL_ALWAYS_SOFTWARE=1 SLINT_SCALE_FACTOR=1
# Xvfb is X11; avoid inheriting a Wayland display from the host.
unset WAYLAND_DISPLAY
pid=""
cleanup() {
    if [[ -n "$pid" ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        pid=""
    fi
}
trap cleanup EXIT
for screen in home live movies series empty; do
    log="$output/$screen.log"
    "$binary" --visual-fixture "$screen" 1280 720 >"$log" 2>&1 &
    pid=$!
    window=""
    for ((attempt=0; attempt<100; attempt++)); do
        if ! kill -0 "$pid" 2>/dev/null; then
            echo "Fixture exited before opening: $screen" >&2
            cat "$log" >&2
            exit 1
        fi
        # Some X11 backends do not advertise _NET_WM_PID. Only one fixture runs.
        window="$(xdotool search --onlyvisible --name '^IPTV Player$' 2>/dev/null | head -n1 || true)"
        [[ -n "$window" ]] && break
        sleep 0.25
    done
    if [[ -z "$window" ]]; then
        echo "Fixture window was not found: $screen" >&2
        cat "$log" >&2
        exit 1
    fi
    for size in 1280x720 1920x1080 1672x941 1024x600 800x450 640x360 1280x720; do
        width="${size%x*}"; height="${size#*x}"
        echo "Resizing running $screen window to $size"
        timeout 10s xdotool windowsize --sync "$window" "$width" "$height"
        sleep 0.5
        kill -0 "$pid"
        # Capture the resized window itself, not a new process or the desktop.
        png="$output/$screen-$size.png"
        [[ ! -e "$png" ]] || png="$output/$screen-$size-restored.png"
        timeout 15s import -window "$window" "$png"
        actual="$(identify -format '%wx%h' "$png")"
        if [[ "$actual" != "$size" ]]; then
            echo "Unexpected window dimensions: wanted $size, got $actual" >&2
            exit 1
        fi
    done
    cleanup
done
