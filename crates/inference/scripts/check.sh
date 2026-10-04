#!/usr/bin/env bash
# Runs the inference crate's checks with an isolated cargo target directory.
#
# Usage:
#   crates/inference/scripts/check.sh          offline tests and clippy
#   crates/inference/scripts/check.sh --real   also runs the real-inference tests against downloaded models
#
# Windows runtime validation is deferred by the user; this script is bash and macOS/Linux oriented.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
export CARGO_TARGET_DIR="$REPO_ROOT/.local/inference/target"
CRATE="$REPO_ROOT/crates/inference/Cargo.toml"

echo "== clippy (-D warnings) =="
cargo clippy --manifest-path "$CRATE" --all-targets -- -D warnings

echo "== offline tests =="
cargo test --manifest-path "$CRATE" --lib --test unit --test preprocess

if [[ "${1:-}" == "--real" ]]; then
  if [[ ! -f "$REPO_ROOT/models/siglip2-so400m-patch16-256/vision_model.onnx" ]]; then
    echo "models are not downloaded; run crates/inference/scripts/prepare.sh first" >&2
    exit 1
  fi
  echo "== real inference tests =="
  # Single-threaded: each test loads ~5 GB of weights.
  cargo test --release --manifest-path "$CRATE" --test real_models -- --test-threads=1 --nocapture
fi

echo "all checks passed"
