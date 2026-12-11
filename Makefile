.PHONY: run-tui run-gtk run-mock run-server test regression apk-dev apk-install apk-release

DEV_APK := apps/android-tv/app/build/outputs/apk/debug/app-debug.apk
ADB := adb $(if $(strip $(DEVICE_SERIAL)),-s "$(DEVICE_SERIAL)")

run-tui:
	uv run media-hub-tui

run-gtk:
	cargo run --locked -p media-hub-desktop

run-mock:
	cd mockup && npm run build && npm run dev

MEDIA_HUB_CONFIG ?= $(HOME)/.config/media-hub/server.json

run-server:
	npm --prefix apps/web-ui run build:browser
	cargo run --locked -p media-hub-server -- "$(MEDIA_HUB_CONFIG)"

test:
	cargo test --locked --workspace

regression:
	bash scripts/regression.sh

apk-dev:
	npm --prefix apps/web-ui ci
	apps/android-tv/gradlew -p apps/android-tv :app:assembleDebug

apk-install:
	@test -f "$(DEV_APK)" || { echo "Run make apk-dev first"; exit 1; }
	$(ADB) install -r "$(DEV_APK)"

# Requires a private release keystore and Android SDK build-tools 36.0.0.
apk-release:
	npm --prefix apps/web-ui ci
	apps/android-tv/gradlew -p apps/android-tv :app:assembleRelease
	bash scripts/sign-release-apk.sh
