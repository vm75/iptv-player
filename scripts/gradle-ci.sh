#!/usr/bin/env bash
# Retry dependency repository rate limiting; do not bypass build or lint checks.
set -euo pipefail
cd "$(dirname "$0")/.."
log="$(mktemp)"
trap 'rm -f "$log"' EXIT
for attempt in 1 2 3; do
    if apps/android-tv/gradlew -p apps/android-tv --console=plain "$@" 2>&1 | tee "$log"; then
        exit 0
    else
        status=$?
    fi
    if [[ "$attempt" == 3 ]] || ! grep -Eqi 'Received status code 429|HTTP[^[:alnum:]]*429|429 Too Many Requests' "$log"; then
        exit "$status"
    fi
    delay=$((attempt * 60))
    echo "Dependency repository rate limited Gradle; retrying in ${delay}s (attempt $((attempt+1))/3)" >&2
    sleep "$delay"
done
