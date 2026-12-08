.PHONY: run-tui run-gtk test

run-tui:
	uv run stalker-tui

run-gtk:
	cargo run --locked -p iptv-desktop

test:
	cargo test --locked --workspace
