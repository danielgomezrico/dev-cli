.PHONY: setup build release install uninstall clean test skill check-skill

setup:
	@if ! command -v cargo >/dev/null 2>&1; then \
		echo "Installing Rust via rustup..."; \
		curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y; \
		. "$$HOME/.cargo/env"; \
	else \
		echo "Rust already installed: $$(cargo --version)"; \
	fi
	cargo fetch

build:
	cargo build

release:
	cargo build --release

install:
	cargo install --path . --force

uninstall:
	cargo uninstall dev

clean:
	cargo clean

test:
	cargo test

skill:
	cargo run -q -- agent skill > skills/dev/SKILL.md

check-skill:
	cargo run -q -- agent skill --check skills/dev/SKILL.md
