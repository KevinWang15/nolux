#!/bin/sh
# Builds gpui_playground and records the README's demo GIFs (see demo/record.py).
# Usage: demo/record.sh [scene ...]
set -e
cd "$(dirname "$0")/.."
cargo build --locked -p gpui_playground
exec python3 demo/record.py "$@"
