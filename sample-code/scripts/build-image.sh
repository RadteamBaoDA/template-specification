#!/usr/bin/env bash
# Builds the sandbox image from the read-only Rust checkout. Usage: scripts/build-image.sh
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
rust_dir="$(cd "$here/../../rust-lightweight-agent" && pwd)"
image="${AGENT_SANDBOX_IMAGE:-agent-sample-rust:local}"

docker build -f "$rust_dir/Dockerfile.sandbox" -t "$image" "$rust_dir"
