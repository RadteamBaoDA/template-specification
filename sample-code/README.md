# Agent sample

Local management app for the Rust agent sandbox: providers, a chat UI, and a model proxy the sandbox calls back into.
Spec: `../docs/superpowers/specs/2026-12-19-agent-sample-design.md` (SPEC-ASAMPLE-001). Plan: `../docs/superpowers/plans/2026-12-19-agent-sample.md`.

Target: one Linux Docker host running an operator-installed OpenSandbox server (D-3). Windows Docker Desktop is an optional compatibility check.

## 1. Setup

```bash
cd sample-code
npm install                      # root: Express, ws, OpenSandbox SDK 1.3.1, vitest, tsx
npm --prefix web install         # web: React, Vite, Playwright 1.66.1 (exact pin)
npx playwright install chromium  # E2E browser (test tooling only)
npm --prefix web run build       # produces web/dist, served by the management listener
```

Requires Node.js 24 or later (`engines` in `package.json`), `openssl` on PATH (per-run CA generation), and Docker for live runs.

## 2. Secrets

Generate once and keep them out of git (`.env`, `.env.local` and `reports/` are ignored):

```bash
# Operator credential (>= 32 characters); used for the browser login and CLI bearer auth
node -e "console.log(require('crypto').randomBytes(32).toString('hex'))"

# Master key for provider API keys in SQLite (must decode to 32 bytes)
node -e "console.log(require('crypto').randomBytes(32).toString('base64'))"
```

Create `sample-code/.env`:

```dotenv
AGENT_OPERATOR_TOKEN=<hex from the first command>
AGENT_MASTER_KEY_B64=<base64 from the second command>
AGENT_DB_PATH=./data/agent.sqlite
# Exact https endpoints a provider may use (comma separated). Nothing else is reachable.
AGENT_PROVIDER_ALLOWLIST=https://provider.example/v1
# Exact http endpoints allowed only for local models (comma separated).
AGENT_TRUSTED_LOCAL_URLS=
# Proxy listener, reachable from the sandbox only (see section 6).
AGENT_PROXY_HOST=172.28.249.1
AGENT_PROXY_PORT=8788
# Management listener: loopback only. Default 8787 matches the Vite dev proxy in web/vite.config.ts.
AGENT_MGMT_PORT=8787
OPEN_SANDBOX_DOMAIN=127.0.0.1:8080
OPEN_SANDBOX_PROTOCOL=http
# OPEN_SANDBOX_API_KEY is required before any non-loopback OpenSandbox host; it is refused over plain http.
OPEN_SANDBOX_API_KEY=
AGENT_SANDBOX_IMAGE=agent-sample-rust:local
# URL the sandbox uses to reach the proxy. host.docker.internal is not defined by default on Linux (section 6).
AGENT_PROXY_PUBLIC_URL=http://172.28.249.1:8788/v1
```

Validation: `loadSettings` rejects a short operator token, a master key that is not 32 bytes, and bad ports. It does not yet validate allowlist entries; a malformed entry only fails when a provider uses it. Secrets are never echoed in errors or logs.

## 3. Allowed URLs

- `AGENT_PROVIDER_ALLOWLIST` holds the only `https://` endpoints a provider may be saved with. The base URL must match an entry exactly. Userinfo, query, fragment and redirects are rejected.
- `AGENT_TRUSTED_LOCAL_URLS` holds explicit local `http://` endpoints for development models (for example `http://127.0.0.1:11434/v1`).
- A changed base URL on an existing provider needs an explicit key decision (replace or clear) in the UI and API.

## 4. Image build

```bash
AGENT_SANDBOX_BASE_IMAGE=agent-sample-rust:local scripts/build-image.sh          # base image
AGENT_SANDBOX_BASE_IMAGE=agent-sample-rust:local scripts/build-image.sh bench    # base + benchmark image
```

The script builds `Dockerfile.sandbox` from the read-only `rust-lightweight-agent` checkout at the repository root (`../rust-lightweight-agent` relative to `sample-code/`, as `scripts/build-image.sh` resolves it). It needs Docker. The image runs `wss-serve` as an isolated, non-root workspace; the backend overrides the default `--help` command per run. The `bench` argument also builds `deploy/Dockerfile.bench` on top of it as `agent-sample-bench:local` (override with `AGENT_BENCH_IMAGE`).

## 5. Stand up OpenSandbox with Docker Compose

Prerequisites: a Linux host with Docker Engine and Compose v2.17+ (needed for `additional_contexts`). The server is `opensandbox/server:release-1.3.1`; the config is `deploy/opensandbox.toml`. Verified end to end on 2026-12-19 on Docker Desktop 29.10.1 (Linux engine, WSL2), see "Docker Desktop / WSL" below.

```bash
cd deploy
(umask 077; printf 'OPEN_SANDBOX_API_KEY=%s\n' "$(openssl rand -hex 32)" > .env)   # Compose reads deploy/.env; gitignored
set -a; . ./.env; set +a   # exports the key for the smoke test below
docker compose --profile build build          # agent-sample-rust:local + agent-sample-bench:local
docker compose build sandbox-firewall
docker compose up -d opensandbox-server
curl -sf http://127.0.0.1:8080/health
```

The server mounts `/var/run/docker.sock`, which gives it root-equivalent control of the host Docker daemon. Sandboxes get no socket and no host mounts. The e2e runner (section 5) also mounts the socket: the same root-equivalent control, so its image must be trusted. The `app` service has no socket.

Then set the app environment (same key, loopback management):

```dotenv
OPEN_SANDBOX_DOMAIN=127.0.0.1:8080
OPEN_SANDBOX_PROTOCOL=http            # loopback only; a non-loopback host requires https and a key
OPEN_SANDBOX_API_KEY=<same value as deploy/.env; copy it into sample-code/.env>
AGENT_SANDBOX_IMAGE=agent-sample-bench:local   # benchmark runs; agent-sample-rust:local otherwise
AGENT_PROXY_HOST=172.28.249.1                    # br-agent-sample gateway; confirm with: ip -4 addr show br-agent-sample
AGENT_PROXY_PUBLIC_URL=http://172.28.249.1:8788/v1
```

The management listener stays on `127.0.0.1`. Only the proxy is bound to the bridge gateway, so bridge sandboxes can reach it.

Smoke test the API. On Docker Desktop the server binds the Docker VM's `127.0.0.1`, so run it in the VM netns (`docker run --rm --network host curlimages/curl ...`, key via `--env-file deploy/.env`, never echoed); on Linux the commands below work as written:

```bash
KEY=$OPEN_SANDBOX_API_KEY
H="OPEN-SANDBOX-API-KEY: $KEY"
ID=$(curl -sf -H "$H" -H 'Content-Type: application/json' http://127.0.0.1:8080/v1/sandboxes \
  -d '{"image":{"uri":"ubuntu:24.04"},"entrypoint":["sleep","infinity"],"timeout":300,"resourceLimits":{"cpu":"1","memory":"1Gi"}}' \
  | python3 -c 'import json,sys;print(json.load(sys.stdin)["id"])')
test -n "$ID" || echo "create failed (empty ID): stop here"
test -n "$ID" && curl -sf -H "$H" "http://127.0.0.1:8080/v1/sandboxes?pageSize=20" >/dev/null \
  && curl -sf -H "$H" "http://127.0.0.1:8080/v1/sandboxes/$ID/endpoints/8080" \
  && curl -sf -X DELETE -H "$H" "http://127.0.0.1:8080/v1/sandboxes/$ID"   # endpoint: expect 127.0.0.1:4xxxx
```

Teardown: `docker compose down` stops the server and keeps its state volume. `docker compose down -v` also drops the server state (sandbox records in `opensandbox-state`).

**Why port 8080:** the OpenSandbox Docker bridge publishes raw host ports only for container ports 8080 and 44772 (execd). Other sandbox ports come back as an HTTP `/proxy/` path, which the TLS client cannot use, so `wss-serve` listens on 8080 in the sandbox.

**Docker Desktop / WSL (verified 2026-12-19, Docker Desktop 29.10.1, Compose v5.8.1):** the compose file works unchanged: the server uses `network_mode: host` inside the Docker VM (127.0.0.1:8080), and sandbox ports publish on the VM's 127.0.0.1 (`getEndpoint(8080)` returned `127.0.0.1:4xxxx`). The br-agent-sample gateway in the VM is `172.28.249.1`. The live E2E must run **in that VM network namespace** too, so it is a compose service (`e2e`, `network_mode: host`, profile `e2e`) and not a process on Windows: from Windows, `host.docker.internal` would expose the management port to sandboxes, which the sandbox probe rejects. The runner gets the docker socket (root-equivalent control of the daemon, like the server; trust the runner image; operator side, preflight only); sandboxes never do. Keep Docker Desktop's "Enable host networking" **disabled**: it may forward VM loopback listeners to Windows, where `host.docker.internal` reaches them (**(unverified)** mechanism).

```bash
cd sample-code/deploy
(umask 077; printf 'OPEN_SANDBOX_API_KEY=%s\n' "$(openssl rand -hex 32)" > .env)
docker compose --profile build build          # agent-sample-rust:local (~1 min) and agent-sample-bench:local (~3 min)
docker compose --profile e2e build e2e        # agent-sample-app:local (first build ~21 min: Chromium + apt deps)
docker compose build sandbox-firewall
docker compose up -d opensandbox-server
docker compose --profile e2e run --rm e2e     # live E2E; evidence in sample-code/reports/e2e-<ts>/
docker compose stop opensandbox-server        # after all sandboxes have been removed
docker compose --profile fw-off run --rm sandbox-firewall-off
docker compose down                           # keeps images and the state volume
```

The adaptive run passed 14 Playwright tests with 26 scripted provider requests. All 13 sessions reached `cleanup: done` and zero sandboxes remained. Git Bash on Windows: prefix docker commands that take `/path` arguments with `MSYS_NO_PATHCONV=1`.

### Adaptive workflow checks

Rebuild both the Rust sandbox and the app after upgrading. The backend launches `wss-serve --adaptive auto` with an explicit tool list and locked ask permissions. The sandbox build enables the Rust `documents` feature. An old image may reject the new CLI arguments or tool names. This deployment selects the built-in workflow in Rust. It does not load an ACHL release.

The chat sidebar shows routing, progress, tool visibility and final counters. “Response format passed” means the local response contract passed. It gives no guarantee of a factually correct answer.

The live suite runs [five synthetic tasks](tests/adaptive-cases.ts) through Chromium, Express, OpenSandbox, Rust and the scoped model proxy. Each verifies a workflow-specific instruction, two actual tool results or calls, the final response, counters and cleanup. The provider is scripted. The web task reads a static HTML snapshot. The code task uses signed arithmetic. The default double suite keeps nine browser tests. See the [separate model evaluation](../rust-lightweight-agent/docs/plans/2026-12-20-adaptive-harness2-comparison.vi.md) for measured answer quality.

For a real local model, serve Qwen in LM Studio at `http://host.docker.internal:1234/v1` as seen from Docker Desktop. From `sample-code/deploy` with the same images and server key as above, run

```sh
docker compose --profile e2e run --rm -e AGENT_E2E_LOCAL_MODEL=qwen3-4b-instruct-2507 e2e
```

This selects [five live-model tasks](tests/model-cases.ts). Chromium checks the workflow, exact signed answer, response validation and cleanup. It only approves individual calculator requests. Provider request counts in this mode come from Rust metrics. The last run passed 5/5 with nine model requests, five cleanups and zero sandboxes left. These small inline tasks exercise streaming and integration. The scripted suite separately tests file tools and failure handling.

Run only one default stack per Docker daemon, including across worktrees. The fixed bridge, firewall chains and host ports are shared. Check `docker ps` and `docker network inspect agent-sample-sandbox` before startup or firewall removal. On Windows check `netsh interface ipv4 show excludedportrange protocol=tcp`. The server uses loopback ports 40000–48999 to avoid the dynamic range starting at 49152 on the tested machine. Adjust the range if your host reserves other ports.

**Warning:** execd has no authentication in the Docker runtime (root in the sandbox, port 44772), and the wss port is raw TLS. Sandbox ports and the server API must never be published on `0.0.0.0` or be reachable from untrusted networks.

### Benchmarks (`agent-sample-bench:local`)

`deploy/Dockerfile.bench` is a sandbox image with the task-side toolchain of the Harness² LAB sandbox (harvey-labs@b58a28a) plus office and web tooling: Python 3.12 with document/data libraries, Node 22 with `docx` and `pptxgenjs`, LibreOffice Writer/Calc/Impress, pandoc, poppler, tesseract, ripgrep, and Playwright Chromium. Python and npm packages are unpinned **(unverified: pin before comparing results)**.

- Harness² orchestration, judges, rubrics and credentials stay on the host. Never bake them into the image.
- WB-code tasks need a per-task image; the generic image lacks repo toolchains.
- No network egress control is set in the image. Harness² recommends blocking `huggingface.co`, `hf.co` and `github.com` during runs; enforce that outside the image.

Q-1 (server/SDK compatibility, label lookup, deletion semantics) is **open**. The live check in section 9 is the test for it.

### Manual testing on Docker Desktop

Runs the built app (BE + web UI + model proxy) as a long-lived stack; the browser on the Windows host reaches it at **http://127.0.0.1:8790** (`AGENT_UI_PORT` overrides; 8787 is often taken on the host; URL form `http://127.0.0.1:${AGENT_UI_PORT:-8790}`).

1. `deploy/.env` needs `OPEN_SANDBOX_API_KEY`, `AGENT_OPERATOR_TOKEN` (>= 32 chars), `AGENT_MASTER_KEY_B64` (32 bytes base64; **keep it, the SQLite provider keys are encrypted with it**) and `AGENT_PROVIDER_ALLOWLIST`. Set the allowlist to your real provider base URL (for example `https://api.example.com/v1`); the placeholder `https://provider.example/v1` rejects everything real. Local models: `AGENT_TRUSTED_LOCAL_URLS`.
2. `docker compose --profile build build agent-base sandbox-firewall && docker compose --profile app up -d --build` (needs `agent-sample-rust:local`).
3. Open the URL, log in with `AGENT_OPERATOR_TOKEN`, add the provider and its key in the UI, start a session.
4. Stop: `docker compose --profile app down` (keeps the `app-data` volume: providers and sessions). Do not run the e2e profile at the same time: both bind `172.28.249.1:8788`.

Chain: browser -> `mgmt-gateway` (socat, own network `mgmt-gw`, published on host loopback only) -> unix socket on volume `mgmt-sock` -> `mgmt-bridge` (socat, Docker VM host netns) -> management listener on the VM's `127.0.0.1:8787`.

**Sandbox isolation (v0.7).** Reserve the Compose network agent-sample-sandbox for this single deployment. OpenSandbox joins containers to br-agent-sample (172.28.249.0/24). Established replies and TCP to 172.28.249.1:8788 pass. New forwarded connections including public Internet are blocked. Prepare dependencies in the image. Docker embedded DNS may still resolve names. Only use trusted fixtures.

The helper requires host NET_ADMIN. IPv4 updates use one filter-table transaction. Globally routed IPv6 prevents startup. IPv6 input and forwarding from this bridge are dropped. The script leaves docker0 untouched. When upgrading, first stop old sandboxes and use v0.6's fw-off command to remove its old rules. Never reuse this subnet or bridge for unrelated containers.

After stopping all runs, verify that docker network inspect agent-sample-sandbox shows no attached containers. Stop the app and server, run the fw-off command above and bring the stack down. Reapply with Compose up after Docker restarts. Never remove rules while agents are running.

Smoke check with the app running. Provisioning also checks AGENT_MGMT_PROBE_EXTRA for UI gateway routes.

    docker run --rm --network agent-sample-sandbox agent-sample-firewall:local sh -c 'nc -z -w 2 172.28.249.1 8788 && ! nc -z -w 2 172.28.249.1 8787'

## 6. Proxy bind address on Linux

`host.docker.internal` is not defined on a default Linux Docker host. Use the bridge gateway IP (commonly `172.28.249.1`, confirm with `docker network inspect agent-sample-sandbox`):

1. Set `AGENT_PROXY_HOST` to the bridge gateway IP so the proxy listens only there, not on all interfaces.
2. Set `AGENT_PROXY_PUBLIC_URL=http://<gateway-ip>:<AGENT_PROXY_PORT>/v1`.
3. Verify from a disposable sandbox before a live run: the proxy answers HTTP 404 JSON, and the management port refuses.

## 7. Startup

The `dev` script does not read `.env`. Load it explicitly:

```bash
npx tsx --env-file=.env app/main.ts   # same as `npm run dev` plus .env (unverified in this environment)
```

It prints `management and proxy listening`. Open `http://127.0.0.1:8787` and sign in with the operator credential. For the Vite dev server, run `npm --prefix web run dev` and sign in at its address; it proxies `/api` to the management port.

Before the listeners open, startup synchronously settles interrupted sessions (marks them `failed`/`interrupted` with cleanup pending), so admission is already closed for their slots. Reconciling pending cleanups and the scheduled retries then run concurrently with listening; a send gets 409 until each slot is released.

## 8. Teardown and recovery

Stop a run from the UI (Stop) or `POST /api/agent/sessions/{id}/stop`. Stopping cancels the agent, revokes the proxy bearer, deletes the sandbox and verifies absence. Then stop the process with Ctrl+C; it closes both listeners and the store.

Recovery rules:

- **Cleanup pending** (sandbox delete failed or unreachable): the run shows `cleanup pending` in the UI and holds the sole slot. New sends return 409 until cleanup is confirmed. The backend retries on a schedule.
- **Restart during a run**: runs without a terminal state are marked `failed` with `interrupted`. Their sandboxes are reconciled by label before the slot is released (AC-06).
- **Ambiguous create**. The backend never repeats create. An empty lookup cannot release the slot even after 21 minutes. If a sandbox appears, save its ID, delete and verify absence. Without an ID the slot stays blocked for operator reconciliation.
- **Offline reconciliation**. Stop the app, quiesce OpenSandbox and verify no queued or in-flight create for the UUID. Check the server inventory and the command below. If a match exists, restart normally for automated cleanup. If absence is uncertain keep admission blocked. Only after authoritative verification and backup may an operator invoke ProviderStore.confirmCleanup(id) on the stopped application's database for that one terminal pending session.

    docker ps -a --filter "label=agentSampleRun=<session UUID>"

## 9. Evidence per acceptance criterion

2026-12-19, v0.7. Backend 198/198 with OpenSSL, frontend 16/16, typecheck and Vite build passed. Default and live suites each passed 9/9 in Chromium. Each verified five completed runs, two cancellations and one expected output_truncated failure. The reconnect UI test injects a retryable HTTP 409. Separate transport tests cover WSS disconnect and resume. The live run used the Rust image and OpenSandbox 1.3.1 with a scripted provider.

Tool cards expose sizes, duration, exit code and recognized test counts where available. Raw stdout and file bodies are excluded. A terminal toolUse reports unfinished_tool_turn without guessing which limit stopped execution.

Run the unit suite with `npm test` and the web suite with `npm --prefix web test`. Typecheck with `npm run typecheck`. Default E2E: `npm run e2e` (add `-- --live-sandbox` for live). Evidence lands in `sample-code/reports/e2e-<timestamp>/` (gitignored): `summary.json`, `playwright.json` and `playwright-html/`.

| AC | Given / When / Then | Proof in this repo | Status |
|---|---|---|---|
| AC-01 | Saved key; model changes; URL changes without key decision | `tests/providers.test.ts` "AC-01: ..."; `web/e2e/providers.spec.ts` (CRUD, masked replacement, URL decision, clear, confirmed delete) | Verified (default E2E) |
| AC-02 | Active run; second send or in-use delete | `tests/sessions.test.ts` "accepts exactly one of two concurrent sends"; `tests/providers.test.ts` "returns 409 ... while a provider is reserved" | Verified (unit) |
| AC-03 | Partial answer; reconnect over repeated event | `web/e2e/chat.spec.ts` "reload during the stream reattaches and shows the text once"; `tests/sessions.test.ts` "resumes from the higher cursor" | Verified (default E2E + unit) |
| AC-04 | Tool permission; operator approves twice | `web/e2e/chat.spec.ts` "two tabs on one permission" (one reply, stale reply 409); `tests/agent.test.ts` "forwards one decision, rejects invalid, duplicate and unknown replies" | Verified (default E2E + unit) |
| AC-05 | Slow create; Stop before readiness | `tests/lifecycle.test.ts` "I1/AC-05: Stop right after create ..." and "cancels and destroys when stop arrives during provision" | Verified (unit with fake sandbox) |
| AC-06 | Delete failed; backend restarts | `tests/lifecycle.test.ts` "keeps the slot busy after a failed delete ... (AC-06)" and "marks an interrupted running session failed ..." | Verified (unit with fake sandbox) |
| AC-07 | Real sandbox, scripted provider, browser tool round trip, usage, proxy and cleanup | `npm run e2e -- --live-sandbox` (launcher verifies no sandbox with the run label remains) | Verified on Docker Desktop with the compose e2e service. 14 Playwright tests passed, 0 remaining sandboxes |
| AC-08 | Missing Docker or OpenSandbox; live start | `tests/e2e-boundary.test.ts` (exit != 0, stderr `preflight failed: ...`, no "mock started") | Verified |

Default E2E output (`npm run e2e`) prints `runtime: test-double sandbox+agent`. That mode uses a fake sandbox and a scripted agent transport (`tests/scripted-agent.ts`), and a local scripted OpenAI-compatible provider (`tests/scripted-provider.ts`). The scripted agent keeps the scoped proxy URL, bearer and model it is provisioned with and streams every model call through the real model proxy to that provider (the launcher checks outcomes, distinct identities, minimum provider calls, cleanup and remaining sandboxes, and records `providerRequests` in `summary.json`). It proves browser behaviour and the proxy path, not agent or model quality.

Live mode (`npm run e2e -- --live-sandbox`) runs preflight first and exits nonzero on failure with no fallback to a double. On a configured host it starts the real backend, the real Rust agent in a sandbox, and the scripted provider. Both modes run an isolated backend with a fresh per-run operator token and master key, so Playwright traces and reports never contain real credentials; the proxy listens on the port of `AGENT_PROXY_PUBLIC_URL` (or `AGENT_PROXY_PORT`). It records the sandbox IDs in `summary.json` and checks that each run's label has no remaining sandbox.

## 10. Blocked and unverified

- **Live E2E** passed on Docker Desktop 29.10.1 (section 5). Linux-host Docker Engine is not re-run.
- **Q-1**: label lookup and deletion absence held against server 1.3.1 in that run (`findByRun` empty for all sessions). Other server versions are untested.
- **Rust wire details** (`write` tool argument names, `wss-serve` flags, trust mode) follow `../rust-lightweight-agent/src/wss_stream.rs`; the live run exercised them against the built image.
- **Linux bridge reachability** of the proxy and management isolation held on the Docker Desktop VM; a native Linux host is unverified (section 6).
- **Compose stack** and the port-8080 endpoint shape were verified on Docker Desktop only.
- **Images**: `agent-sample-rust:local` is built and used by the live run. `agent-sample-bench:local` builds but no bench task was run in it.
- **Benchmark (FR-E2E-02 to FR-E2E-04)** remains open for official runs. See the [Rust evaluation report](../rust-lightweight-agent/docs/plans/2026-12-20-adaptive-harness2-comparison.vi.md) for paired synthetic trials and a separate local Harvey LAB diagnostic.
