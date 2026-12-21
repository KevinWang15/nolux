#!/usr/bin/env bash
# Assemble a standalone dist/Nolux.app bundle and dist/Nolux-macos.zip on macOS.
set -euo pipefail

CRATE_DIR="$(cd "$(dirname "$0")/.." && pwd)"
REPO_ROOT="$(cd "$CRATE_DIR/.." && pwd)"
BIN="${1:-$CRATE_DIR/target/release/Nolux}"
BIN2="${2:-}"

if [[ ! -f "$BIN" ]]; then
  echo "Binary not found: $BIN" >&2
  echo "Build first with: cargo build --release" >&2
  exit 1
fi

if [[ -n "$BIN2" ]]; then
  exec bash "$REPO_ROOT/packaging/macos/package.sh" "$CRATE_DIR/dist" "$BIN" "$BIN2"
else
  exec bash "$REPO_ROOT/packaging/macos/package.sh" "$CRATE_DIR/dist" "$BIN"
fi
