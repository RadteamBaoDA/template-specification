#!/usr/bin/env bash
# Builds the sandbox image from the read-only Rust checkout.
# Usage: scripts/build-image.sh          # base image only (agent-sample-rust:local)
#        scripts/build-image.sh bench    # base image, then the benchmark image on top
#                                        # (agent-sample-bench:local; deploy/Dockerfile.bench)
set -euo pipefail

case "${1:-}" in
  ""|bench) ;;
  *) echo "usage: $0 [bench]" >&2; exit 2 ;;
esac

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
rust_dir="$(cd "$here/../../rust-lightweight-agent" && pwd)"
image="${AGENT_SANDBOX_BASE_IMAGE:-agent-sample-rust:local}"

docker build -f "$rust_dir/Dockerfile.sandbox" -t "$image" "$rust_dir"

if [ "${1:-}" = "bench" ]; then
  docker build -f "$here/../deploy/Dockerfile.bench" \
    --build-context agent-base="docker-image://$image" \
    -t "${AGENT_BENCH_IMAGE:-agent-sample-bench:local}" "$here/../deploy"
fi
