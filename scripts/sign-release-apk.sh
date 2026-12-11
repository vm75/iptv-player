#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${MEDIA_HUB_ANDROID_KEYSTORE:?Set MEDIA_HUB_ANDROID_KEYSTORE to your private keystore path}"
: "${MEDIA_HUB_ANDROID_KEY_ALIAS:?Set MEDIA_HUB_ANDROID_KEY_ALIAS}"
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
: "${sdk:?Set ANDROID_HOME to your Android SDK}"
tools="$sdk/build-tools/36.0.0"
out=apps/android-tv/app/build/outputs/apk/release
unsigned="$out/app-release-unsigned.apk"
signed="$out/app-release.apk"
test -f "$unsigned"
test -f "$MEDIA_HUB_ANDROID_KEYSTORE"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
"$tools/zipalign" -P 16 -f 4 "$unsigned" "$tmp/aligned.apk"
args=(--ks "$MEDIA_HUB_ANDROID_KEYSTORE" --ks-key-alias "$MEDIA_HUB_ANDROID_KEY_ALIAS")
if [[ -n "${MEDIA_HUB_ANDROID_STORE_PASSWORD:-}" ]]; then
  args+=(--ks-pass env:MEDIA_HUB_ANDROID_STORE_PASSWORD)
fi
if [[ -n "${MEDIA_HUB_ANDROID_KEY_PASSWORD:-}" ]]; then
  args+=(--key-pass env:MEDIA_HUB_ANDROID_KEY_PASSWORD)
fi
"$tools/apksigner" sign "${args[@]}" --out "$tmp/signed.apk" "$tmp/aligned.apk"
"$tools/apksigner" verify --verbose --print-certs "$tmp/signed.apk"
"$tools/zipalign" -c -P 16 4 "$tmp/signed.apk"
mv "$tmp/signed.apk" "$signed"
(cd "$out" && sha256sum app-release.apk > app-release.apk.sha256)
printf 'Signed APK: %s\n' "$signed"
