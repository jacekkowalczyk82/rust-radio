#!/usr/bin/env bash
set -euo pipefail

if [[ $# -gt 1 ]]; then
  echo "Usage: $0 [rust-target]" >&2
  exit 2
fi

if [[ $# -eq 1 ]]; then
  rustup target add "$1"
  cargo build --release --target "$1"
else
  cargo build --release
fi