#!/usr/bin/env bash
# Downloads and verifies the pinned model set for Hefty Search.
#
# Runs the in-app downloader, which verifies SHA-256 for every file and only renames a file into
# place once its digest passes. Interrupted runs resume from a .part file.
#
# Usage:
#   crates/inference/scripts/prepare.sh [model_root]
#
# Defaults to <repo>/models. All build output goes to <repo>/.local/inference/target so it never
# collides with the backend's cargo target directory.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
MODEL_ROOT="${1:-$REPO_ROOT/models}"
TARGET_DIR="$REPO_ROOT/.local/inference/target"
CRATE="$REPO_ROOT/crates/inference/Cargo.toml"

echo "repo:       $REPO_ROOT"
echo "model root:  $MODEL_ROOT"
echo "target dir:  $TARGET_DIR"

if ! command -v cargo >/dev/null 2>&1; then
  echo "cargo is required but was not found on PATH" >&2
  exit 1
fi

mkdir -p "$TARGET_DIR" "$MODEL_ROOT"

CARGO_TARGET_DIR="$TARGET_DIR" \
  cargo run --release --manifest-path "$CRATE" --example prepare_models -- "$MODEL_ROOT"

echo
echo "Verifying the cached set by digest..."
CARGO_TARGET_DIR="$TARGET_DIR" \
  cargo run --release --manifest-path "$CRATE" --example smoke -- "$MODEL_ROOT"
