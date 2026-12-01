#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
if ! command -v cargo >/dev/null 2>&1; then
  echo 'Rust toolchain not found. Install Rust >= 1.95 first.' >&2
  exit 1
fi
cargo test --locked
cargo build --release --locked
mkdir -p dist
install -m 0755 target/release/uwubot-rust dist/uwubot-rust
if [[ -f dist/config.yml ]]; then
  echo 'Keeping existing dist/config.yml unchanged.'
else
  install -m 0600 config.yml.example dist/config.yml
fi
printf '\nReady: %s/dist/{uwubot-rust,config.yml}\n' "$PWD"
