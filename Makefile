.PHONY: run-tui run-slint run-gtk test

run-tui:
	uv run stalker-tui

run-slint:
	LIBGL_ALWAYS_SOFTWARE=1 cargo run --locked -p iptv-desktop-slint

run-gtk:
	cargo run --locked -p iptv-desktop

test:
	git pull --ff-only
	cargo check --locked -p iptv-desktop-slint
	cargo test --locked -p iptv-desktop-slint
	LIBGL_ALWAYS_SOFTWARE=1 cargo run --locked -p iptv-desktop-slint
