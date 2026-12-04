#!/usr/bin/env bash
# Capture actual Slint windows with synthetic, offline data.
set -euo pipefail
binary="${1:-target/debug/iptv-desktop-slint}"
output="${2:-target/m7-visual}"
mkdir -p "$output"
export SLINT_BACKEND=winit-software LIBGL_ALWAYS_SOFTWARE=1 SLINT_SCALE_FACTOR=1
pid=""
cleanup() { if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; }
trap cleanup EXIT
for size in 800x450 1024x600 1280x720 1672x941 1920x1080; do
    width="${size%x*}"; height="${size#*x}"
    for screen in home live movies series empty; do
        "$binary" --visual-fixture "$screen" "$width" "$height" >"$output/$screen-$size.log" 2>&1 &
        pid=$!
        window="$(timeout 25s xdotool search --sync --onlyvisible --pid "$pid" --limit 1 --name 'IPTV Player')"
        sleep 1
        kill -0 "$pid"
        import -window "$window" "$output/$screen-$size.png"
        identify "$output/$screen-$size.png"
        cleanup
        pid=""
    done
done
