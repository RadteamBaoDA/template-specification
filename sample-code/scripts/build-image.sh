#!/usr/bin/env bash
# Builds the sandbox image from the read-only Rust checkout.
# Usage: scripts/build-image.sh          # base image only (agent-sample-rust:local)
#        scripts/build-image.sh bench    # base image, then the benchmark image on top
#                                        # (agent-sample-bench:local; deploy/Dockerfile.bench)
#        scripts/build-image.sh --achl   # bench image, then the ACHL bridge layer on both
#                                        # (agent-sample-achl:local, agent-sample-achl-bench:local; deploy/Dockerfile.achl)
set -euo pipefail

case "${1:-}" in
  ""|bench|--achl) ;;
  *) echo "usage: $0 [bench|--achl]" >&2; exit 2 ;;
esac

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
rust_dir="$(cd "$here/../../rust-lightweight-agent" && pwd)"
image="${AGENT_SANDBOX_BASE_IMAGE:-agent-sample-rust:local}"
bench_image="${AGENT_BENCH_IMAGE:-agent-sample-bench:local}"

docker build -f "$rust_dir/Dockerfile.sandbox" --build-context netns="$here/../deploy/checker" -t "$image" "$rust_dir"

if [ "${1:-}" = "bench" ] || [ "${1:-}" = "--achl" ]; then
  docker build -f "$here/../deploy/Dockerfile.bench" \
    --build-context agent-base="docker-image://$image" \
    -t "$bench_image" "$here/../deploy"
fi

if [ "${1:-}" = "--achl" ]; then
  # The bridge is python3 stdlib only. The base image has python3 (design §7.1); the bench variant always does.
  docker build -f "$here/../deploy/Dockerfile.achl" \
    --build-context agent-base="docker-image://$image" \
    -t "${AGENT_ACHL_IMAGE:-agent-sample-achl:local}" "$here/../deploy"
  docker build -f "$here/../deploy/Dockerfile.achl" \
    --build-context agent-base="docker-image://$bench_image" \
    -t "${AGENT_ACHL_BENCH_IMAGE:-agent-sample-achl-bench:local}" "$here/../deploy"
fi
