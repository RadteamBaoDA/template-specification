#!/usr/bin/env bash
# After building the images, writes their content-addressed references into deploy/.env (the file the compose `app` service reads):
#   AGENT_SANDBOX_IMAGE, ACHL_SANDBOX_IMAGE, ACHL_CHECKER_IMAGE = <repo>@sha256:<image id>
# ACHL_THRESHOLD_PROFILE=production refuses a bare tag for these (app/config.ts), and each release records them. Run after
#   docker compose --profile build build     (or scripts/build-image.sh --achl)
# Usage: scripts/pin-image-env.sh [path-to-env-file]      (default: deploy/.env)
# The sha256 is the image ID, which is the image's content digest on the containerd image store (Docker Desktop and Docker 29 default).
# On the classic overlay2 store an image ID is not resolvable as repo@sha256: and this script fails instead of writing a wrong reference.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
env_file="${1:-$here/../deploy/.env}"
touch "$env_file"
pin() { # <ENV_NAME> <image tag>
  local id repo ref
  id="$(docker image inspect --format '{{.Id}}' "$2")" || { echo "image $2 not found: build it first" >&2; exit 1; }
  repo="${2%%@*}"; repo="${repo%:*}"
  ref="$repo@$id"
  case "$id" in sha256:[0-9a-f]*) ;; *) echo "unexpected image id for $2: $id" >&2; exit 1 ;; esac
  docker image inspect "$ref" >/dev/null 2>&1 || { echo "$ref does not resolve on this daemon (classic image store?)" >&2; exit 1; }
  grep -v "^$1=" "$env_file" > "$env_file.tmp" || true
  echo "$1=$ref" >> "$env_file.tmp"
  mv "$env_file.tmp" "$env_file"
  echo "$1=$ref"
}
pin AGENT_SANDBOX_IMAGE "${AGENT_SANDBOX_BASE_IMAGE:-agent-sample-rust:local}"
pin ACHL_SANDBOX_IMAGE "${AGENT_ACHL_IMAGE:-agent-sample-achl:local}"
pin ACHL_CHECKER_IMAGE "${ACHL_CHECKER_IMAGE:-agent-sample-checker:local}"
