MODEL ?= $(HOME)/.local/share/snowlearner/models/ggml-base.bin

.PHONY: build release test test-speech test-windows lint fmt snapshot docs

build:
	cargo build

release:
	cargo build --release

test:
	cargo test
	cargo test --no-default-features

test-speech:
	SNOWLEARNER_TEST_MODEL=$(MODEL) cargo test --test speech_e2e -- --ignored

# The app's windows on a headless GNOME (needs mutter, Xwayland, zenity, xprop, xdotool).
test-windows:
	cargo test --test windows_e2e -- --ignored

lint:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	cargo clippy --all-targets --no-default-features -- -D warnings
	cargo clippy --all-targets --no-default-features --features audio -- -D warnings

fmt:
	cargo fmt

snapshot:
	cargo run -- snapshot snapshot.png --seconds 120 --caption

docs:
	scripts/render-docs.sh
