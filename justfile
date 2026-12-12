# abrevo — read-only Brevo CLI for agents

# Build (debug)
build:
    cargo build

# Tests (unit, property and end-to-end against a local mock; no network)
test:
    cargo test

# Lint (warnings = errors) and format check, as in CI
lint:
    cargo fmt --all -- --check
    cargo clippy --all-targets -- -D warnings

# Install into ~/.cargo/bin
install:
    cargo install --path .

# Release build
release:
    cargo build --release

# Re-render the README logo from the SVG
logo:
    rsvg-convert -w 512 -h 512 assets/logo.svg -o assets/logo.png

# Run a command in debug mode
run *ARGS:
    cargo run -- {{ARGS}}
