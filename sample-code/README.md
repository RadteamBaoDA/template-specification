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

For a real local model, serve Qwen in LM Studio at `http://host.docker.internal:1234/v1` as seen from Docker Desktop (`host.docker.internal` passes the local-URL rule of `AGENT_MODELS`, so no IP form is needed). Real models are configured only through the env models of section 12. From `sample-code/deploy` with the same images and server key as above, run

```sh
docker compose --profile e2e run --rm \
  -e AGENT_MODELS=lmstudio -e AGENT_MODEL_LMSTUDIO_KIND=local \
  -e AGENT_MODEL_LMSTUDIO_BASE_URL=http://host.docker.internal:1234/v1 \
  -e AGENT_MODEL_LMSTUDIO_MODEL=qwen3-4b-instruct-2507 \
  e2e npm run e2e -- --live-sandbox --model lmstudio
```

(`--all-models` runs every model in `AGENT_MODELS`.) Each model gets an isolated instance seeded from env and must pass two stages: a smoke run (`Create hello.txt`, cleanup, the proxy recorded token usage) and then [five live-model tasks](tests/model-cases.ts) through Chromium. Chromium checks the workflow, exact signed answer, response validation and cleanup, and only approves individual calculator requests. Request counts in the suite stage come from Rust metrics. Playwright output goes to `reports/e2e-models-<timestamp>/playwright/<name>/`. **Cost:** the five cases add roughly nine model requests per model on top of the smoke run, so a frontier model is billed for them. The last local run passed 5/5 with nine model requests, five cleanups and zero sandboxes left. These small inline tasks exercise streaming and integration. The scripted suite separately tests file tools and failure handling.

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

## 11. ACHL: verified runs and the learning service

ACHL adds a *verified run* mode to the chat (a template, input files, mechanical checks, a scanned output) and a learner that studies recurring check failures and proposes releases. It is off unless `ACHL_ENABLED=1`. Design: `docs/superpowers/specs/2026-12-19-achl-learning-service-design.md`; criterion map and evidence: `docs/achl-ac-map.md`.

**Every release is `internal_only`. No official score is claimed.** Official L3 suites (JobBench, LAB, WorkBuddy) are out of scope for the sample (D-8) and are recorded as `UNSUPPORTED_DOMAIN`. The only agent runtime is the Rust lightweight agent; every model call (solver and editor; selection runs through the editor session) goes through `app/proxy.ts` using a `providers` row, so no other runtime, endpoint or provider key exists in the stack.

### Build the images

```bash
scripts/build-image.sh --achl          # base + bench + the ACHL bridge layer: agent-sample-achl:local, agent-sample-achl-bench:local
docker build -f deploy/Dockerfile.checker -t agent-sample-checker:local \
  --build-context achl=../rust-lightweight-agent/benchmarks/achl .      # checker (run from sample-code/)
# learner (Harness² pinned at 6868817, installed from a clean `git archive` of the pin):
OPEN_SANDBOX_API_KEY=x AGENT_LEARNER_TOKEN=<32+ chars> HARNESS2_DIR=<absolute path to the harness2 clone, checked out at 6868817> \
  docker compose -f deploy/docker-compose.yml --profile learn build learner
```

Compose has the same targets as `--profile build` services `agent-achl` and `checker`.

**Digest pinning.** Every base image in `deploy/Dockerfile.*`, `learner/Dockerfile`, `rust-lightweight-agent/Dockerfile.sandbox` and the compose images (`opensandbox/server`, `alpine`, `alpine/socat`, `docker:29-cli`) is pinned `@sha256:` (multi-arch index digest, resolved with `docker buildx imagetools inspect`; refresh them deliberately); `opensandbox/execd` in `deploy/opensandbox.toml` is pinned by its release-1.3.1 index digest too. Exceptions: `FROM agent-base` is the locally built agent image passed with `--build-context` (it cannot carry a digest; its own bases are pinned), `Dockerfile.bench` keeps `node:22` on purpose (it mirrors the LAB task toolchain of the solver sandbox; the checker, app and e2e images are Node 24). `apt` in every Dockerfile resolves from `snapshot.debian.org` at one dated `DEBIAN_SNAPSHOT` ARG per file (default `20261218T000000Z`, recorded in the checker `VERSION`); bump it deliberately, together with the base digests. The checker's Chromium archive is fetched by `deploy/checker/install-browser.py` and the build fails unless its sha256 equals the pinned `BROWSER_SHA256` (bump with `playwright-core`). After building, record the built images by digest for the app:

```bash
scripts/pin-image-env.sh        # writes AGENT_SANDBOX_IMAGE / ACHL_SANDBOX_IMAGE / ACHL_CHECKER_IMAGE = <repo>@sha256:<id> into deploy/.env
```

With `ACHL_THRESHOLD_PROFILE=production` the app refuses to start unless those three settings are `<repo>@sha256:<64 hex>` (the script needs the containerd image store, the Docker Desktop and Docker 29 default; it refuses to write a reference the daemon cannot resolve). Dev profiles keep accepting tags. Each release row (`achl_release.images`, JSON `{sandbox, checker}`) records the image references it was created with; releases created before the column exist keep `NULL`.

**Node 24 guard.** `app/main.ts` (direct run) and `deploy/checker/run-checks.mjs` exit with `Node 24 or newer is required` on an older Node. The learner service (profile `learn`) runs on the host network, mounts only `learner-data:/data`, holds no docker socket, no app data volume and no provider key (its preflight refuses to start if one is set).

### Enable it

1. Set `OPEN_SANDBOX_API_KEY` (compose refuses to interpolate any service without it, so every `docker compose` command below needs it), `ACHL_ENABLED=1`, `AGENT_LEARNER_TOKEN` (at least 32 characters, different from `AGENT_OPERATOR_TOKEN`) and, optionally, `AGENT_LEARNER_PORT`, `ACHL_THRESHOLD_PROFILE`, `ACHL_SANDBOX_IMAGE`, `ACHL_CHECKER_IMAGE` (see `.env.example`). Start `app`, then `docker compose --profile learn up -d learner`. A relative `HARNESS2_DIR` resolves against `deploy/`, and the clone must be checked out at the pin.
2. **Provider, route and price (no SQL).** Add one provider in the UI (note its id). Qualify it as the solver and price it, as an operator or approver (`$T` is the operator token, `$B` the management URL):
   `curl -X PUT $B/api/achl/admin/routes/<providerId> -H "Authorization: Bearer $T" -H 'content-type: application/json' -d '{"qualified": true, "inputUsdPerMtok": 3, "outputUsdPerMtok": 15}'`
   The prices are USD per million tokens; without them every charge is unknown and the next request answers `402`. Each qualified route is a pinned solver profile `<providerId>/<modelId>@<routeRevision>` with its own cells and its own baseline; several providers may be qualified, and a cell's studies run on its own profile. Omitted fields keep their stored value; changing capabilities, region, `localOnly`, a price, `contextWindow` or `maxOutputTokens` opens a new route revision (a new profile, new cells, fresh learning), while a pure `qualified` toggle edits in place. With no qualified route nothing is seeded for learning, and an un-qualified or revised route's old cells get no new studies (`412 solver_unpinned` on a stray rollout). A price change also ends in-flight runs bound to the old revision. Editing a provider's model after qualification un-qualifies that profile until the next `PUT` opens a new revision. Cells created before this change (profile `production`) are kept for audit but are no longer served or studied; each qualified route starts from a fresh baseline on the next boot or qualifying `PUT`. `contextWindow` / `maxOutputTokens` (positive integers, output below the window; `null` clears) are what the solver is launched with, from the route row (env-seeded models: `AGENT_MODEL_<NAME>_CONTEXT_WINDOW` / `_MAX_OUTPUT_TOKENS`); unset routes get 128000 / 8192. `GET /api/achl/admin/routes` lists the rows. Both calls are audited.
3. **Editor role and budget (ACHL Q-1).** Studies spend money, so nothing paid runs until both are set by the operator:
   `PUT /api/achl/admin/roles/editor` with `{"providerId": "<id>"}` and `PUT /api/achl/admin/budget` with `{"limitUsd": 5}`. Without a budget a study is refused (`402`). An unknown charge (usage the provider did not report) blocks further paid work until reconciled: `GET /api/achl/admin/budget` lists the studies that hold one, and `POST /api/achl/admin/studies/<id>/reconcile` with `{"usd": 0.5}` (the real cost, or `null` to write it off) clears it. Every call is audited. Other operator calls: `POST /api/achl/admin/items/<id>/revoke` (revokes a catalog item, suspends its releases and reverts any deployment that served them) and `POST /api/achl/admin/cells/<cell>/resume` (restarts a paused canary).
4. With the app running, `npm run achl:traffic` posts fixture tasks as `synthetic_traffic` runs (labelled apart from user runs in the admin cells view). With the app stopped, `npm run achl:sweep` runs each family's stable release over its approved dev fixtures as origin `sweep` (it starts its own proxy so sandboxes can reach it, and refuses with exit 1 while an app listens on the management or proxy port, because a second stack on the same DB would interrupt the live app's runs and release its learning slot: under compose run `docker compose stop app`, then `docker compose run --rm app npm run achl:sweep`). `npm run achl:live` is the live gate; it exits 2 with `BLOCKED on Q-1` while a precondition is missing (a missing price on the qualified route included). `npm run achl:live -- --local` makes it runnable without a real provider, see the next section.

### Run the live loop locally (no real model)

`--local` seeds the scripted local provider (`tests/scripted-provider.ts`, a test double, never a model) as an env model named `scripted` (`http://127.0.0.1:8799/v1`, through the same `seedEnvModels` as `AGENT_MODELS`) and so as the sole qualified route priced 3 / 15 USD per Mtok, assigns it the editor role and sets a 1 USD budget, then runs every step. It needs the local threshold profile and a running stack. On Docker Desktop (all commands from `deploy/`, `deploy/.env` as in section 5 plus the values below):

```bash
# .env: ACHL_ENABLED=1  ACHL_THRESHOLD_PROFILE=local  AGENT_OPERATOR_TOKEN  AGENT_MASTER_KEY_B64  AGENT_LEARNER_TOKEN (>= 32 chars)
#       AGENT_TRUSTED_LOCAL_URLS=http://127.0.0.1:8799/v1  ACHL_CHECKER_NETWORK_POLICY=off   (user-defined docker network: see below)
#       APP_IMAGE / ACHL_SANDBOX_IMAGE / ACHL_CHECKER_IMAGE to use images you built under other tags
docker compose --profile build build agent-achl checker && docker compose --profile e2e build e2e
docker compose --profile app --profile learn --profile local up -d app learner scripted-provider
docker compose --profile app exec -T app npx tsx scripts/achl-live-loop.ts --local     # ~15 minutes, prints PASS/FAIL per step
```

The scripted provider answers the office family deterministically: it reads `source-sheets.json` and writes `workbook.json`, counting the derived Summary tab as a source (an `OFFICE_COVERAGE` failure) unless the system prompt carries the `workbook-reconcile` skill text. So the baseline fails, the `single_workflow` arm swaps in the approved alternate skill, and the candidate passes. The other families only reach a receipt (`CHECK_UNAVAILABLE` or failed checks). Step 7 (editor R2 candidate) runs only when the cheap arm fails, so this loop does not exercise the editor. `--local` refuses (exit 1, nothing written) when a qualified route other than the scripted provider, another editor role or a different budget already exists, and it pins the loop to the scripted provider. Stop with `docker compose --profile app --profile learn --profile local down -v`: `-v` drops `app-data`, so the scripted route is not left qualified on a stack you later point at a real provider.

### Checker isolation (execd)

Inside every sandbox OpenSandbox runs execd on `127.0.0.1:44772`, unauthenticated. Verified live: uid 1000 in the checker sandbox can connect to it, which would let checked code act as root in the checker. The checker therefore runs the probe and the pinned checks as uid 1000 in their own user + network namespace (`deploy/checker/netns-exec.sh`: `setpriv --reuid=1000 unshare -Urn`, loopback only, no capabilities, `no_new_privs`); the sandbox is created with the server extension `bootstrap.execd.isolation`, which removes the container's seccomp/apparmor confinement and adds `SYS_ADMIN` so uid 1000 may create that namespace (the checker's root only runs our `run-checks.mjs`). Because that leaves nested user namespaces creatable, the wrapper installs a seccomp filter before dropping capabilities (`unshare`/`setns`/`mount`/... and `clone` with `CLONE_NEWUSER` get EPERM, `clone3` gets ENOSYS so libc falls back to `clone`; any failure there fails closed, an unknown CPU architecture too), runs from `/` with `python3 -I -S` and absolute tool paths (the cwd holds the untrusted snapshot), and the archive scan runs through the same wrapper as uid 1001. With isolation on, the probe also runs unwrapped as uid 1000 in the container's own network namespace against the egress targets and must report `blocked`, so a missing host firewall cannot go unnoticed when `ACHL_CHECKER_NETWORK_POLICY=off`. Isolation defaults to on everywhere. The probe still fails closed: if execd is reachable from where the checks run, no file is written and no check runs. `ACHL_CHECKER_ISOLATION=0` disables the namespace (then a reachable execd blocks every run). `ACHL_CHECKER_NETWORK_POLICY=off` omits the sandbox `networkPolicy`, which the server rejects on a docker user-defined network such as `agent-sample-sandbox`. Re-check on a live stack (compose network namespace): `docker compose --profile e2e run --rm --entrypoint npx e2e tsx scripts/checker-live.ts` prints PASS/FAIL for the positive control (reachable without the wrapper), the blocked probe through the wrapper, the nested-userns, planted-`socket.py` and thread-spawn checks (D0-D3b; a D1 PASS requires the `inside` marker, so a wrapper that merely exits 1 shows FAIL) and a full checker run.

**Agent tool commands (execd isolation).** In the agent sandbox, execd (unauthenticated, 127.0.0.1:44772) is reachable from anything running as the agent's uid, so a `bash` tool command could drive it directly, and could read the agent's `/proc/<pid>/environ` (proxy bearer) and memory. `provision` therefore starts `wss-serve` with `--client-wrapper "/bin/sh /opt/sandbox/tool-exec.sh"`: every shell command, hook and stdio-MCP process of the agent runs as `<wrapper> <program> <args>` inside **one shared tool namespace per sandbox** (user + network + PID + mount namespace; fresh loopback only, no route to execd or anywhere else; a fresh `/proc` that shows only the tool processes). Each call additionally goes through `netns-exec.sh` with the seccomp filter (no nested userns / mount surface, `pidfd_getfd` -> EPERM; `ptrace`, `process_vm_readv/writev` and `kcmp` are allowed only because the PID namespace confines them to tool processes), `no_new_privs` and dropped capabilities. Both scripts live in `deploy/checker/`; `netns-exec.sh` is the checker's file too (the checker passes none of the new flags and keeps today's filter and cwd handling).

How a call runs (`deploy/checker/tool-exec.sh`): (1) it takes a lock and reads `/tmp/.toolns-<uid>/holder.pid`; if there is no valid holder it starts one: `unshare -Urnpf --kill-child --mount-proc -- /bin/sh netns-exec.sh --holder` in its own session, which is PID 1 of the tool PID namespace (same filter, no capabilities), reaps every orphan in a loop and never exits on its own. (2) The pidfile is **untrusted**: tools run as namespace-root of the same uid and can rewrite it. The wrapper opens the target's `user`, `net`, `pid` and `mnt` namespace files, requires the process to belong to our uid and **all four namespaces to differ from its own** (every uid-1000 process outside the tool namespace, such as wss-serve, execd, the provisioning shell or the wrapper itself, shares them and is refused), and then enters through those same file descriptors, so the target cannot change between check and use. A refused or dead holder is replaced by a fresh one; the command is never run un-isolated and any failure exits non-zero. (3) `nsenter ... -- /bin/sh netns-exec.sh --keep-cwd --allow-ptrace --supervise <program>`: the command keeps the caller's cwd, runs in its own process group under a small supervisor with `PR_SET_PDEATHSIG` (armed with a `getppid` check against the race): when the wrapper or `nsenter` dies (a wss-serve timeout kill, even SIGKILL) the call's whole process group is SIGKILLed. When the command exits normally only the command is reaped: its background jobs keep running (the holder adopts them), and `nohup`/`setsid` children survive both. Start servers detached from the call's stdio (`nohup python3 -m http.server 18080 >log 2>&1 &`): a background job that keeps the call's stdout/stderr open can keep the tool result from completing.

PID namespace, measured (docker, uid 1000, seccomp/apparmor unconfined, `SYS_ADMIN`, kernel 6.6 with Yama `ptrace_scope=1`, util-linux 2.38; experiment script and outputs kept with the infra-pidns report): with the earlier wrapper (user + network namespace only, shared PID namespace and `/proc`) a same-uid process outside it was **visible and could be signalled** (`kill -9` from the wrapper killed it; `pidfd_open` worked), so wss-serve or execd could be killed from a tool command. Reads of `/proc/<pid>/environ|mem|fd`, `ptrace` attach, `process_vm_readv` and `pidfd_getfd` failed in that run, but only through kernel rules that vary by host (the cross-user-namespace credential check, Yama), so the claim "the user namespace blocks it" is not a guarantee. The shared tool namespace makes it independent of them: its PID namespace (`-pf --mount-proc`) has a fresh `/proc` that lists only tool processes, outside PIDs return ESRCH/ENOENT, and `pidfd_getfd` stays denied by the filter. Inside it the holder is PID 1: it reaps orphans (no zombies) and ignores signals from tools (even `kill -9 1`), so a tool cannot end the namespace; `--kill-child` ties the holder to its `unshare`. `--mount-proc` needs permission to mount procfs in the new user namespace (it worked under the `bootstrap.execd.isolation` emulation; the live OpenSandbox runtime is unverified, and a failure fails provisioning closed, see below). `ptrace`: a tool can `strace`/`gdb` a program it starts (a descendant) and use `PTRACE_TRACEME`; attaching to an unrelated tool process is still refused by Yama (`ptrace_scope=1`, no `CAP_SYS_PTRACE`) where that setting is on. The checker gets the unchanged filter (same script, no flag): its PID namespace and ptrace denies are as before.

Provisioning fails closed: before `wss-serve` starts, `provision` runs the wrapper as uid 1000 from `/workspace` and requires that it starts and keeps `pwd` = `/workspace`, that execd on 127.0.0.1:44772 is reachable unwrapped (positive control) and refused through the wrapper, that nested `unshare -U` fails, that an outer process of the same uid is invisible from a call, that a listener started by one call is reachable from the next, that a pidfile forged to the provisioning shell's pid is refused (the command still runs only in the tool namespace; the probe then restores the real holder), that `ptrace` of an own child works and that `pidfd_getfd` is denied. A missing or broken wrapper (script or python3/setpriv/unshare/nsenter absent, extension not honoured) therefore fails the run's provisioning with `tool wrapper self-check failed: ...`; a tool command is never run un-isolated.

The sandbox is created with `bootstrap.execd.isolation` (seccomp/apparmor removed, `SYS_ADMIN` added so uid 1000 may create the namespace; the OpenSandbox server must support that extension) **only on this wss-serve path** (`create(..., { toolNetns: true })` from `app/runs.ts`). ACHL solver sandboxes (`app/achl/oneshot.ts`) run only the TLS bridge / file tools with no tool subprocess, so they are created without the extension and keep the container's default seccomp and apparmor.

Consequences and limits: **tool commands have no Internet because the sandbox itself has none**: by deployment policy only the model proxy (172.28.249.1:8788) is reachable from the sandbox network (see "Sandbox isolation (v0.7)"), so `curl`, `pip install`, `git clone` fail at the sandbox boundary; prepare dependencies in the image. The wrapper adds that the tool namespace has only a loopback: it hides the container's own loopback services (execd) and the proxy. **All tools of a run share that one loopback**, so `python3 -m http.server`, `npm run dev &` and similar are reachable from later calls (`localhost:<port>`), background jobs stay visible to `ps`/`pgrep`/`kill` and are adopted and reaped by the holder; they die with the sandbox. Timeout-killed calls leave no process group behind, except `nohup`/`setsid` children, which survive on purpose. `whoami` prints `root` (uid 1000 mapped to namespace root, no capabilities); each call starts python3 twice (tens of ms); the namespace is shared **between** tool calls, not isolated from each other (the agent's own tools can see and signal each other's processes, never wss-serve or execd); stdio-MCP servers and hooks that need network break. A forged pidfile cannot widen anything: the worst a tool can do is make the next call start another holder (its own empty namespace, the old one is then unused; a leaked idle process). The tool namespace is created once per sandbox and survives only as long as its holder; if the holder is killed from outside, the next call recreates it and earlier servers are gone. Signals are not namespaced (a tool can still kill the agent: DoS only) and path unix sockets are not netns-scoped (none known in the image). The default and bench images have all setuid/setgid bits stripped (`find / -xdev -perm /6000 -type f -exec chmod a-s {} +`). Not yet confirmed live: the uid execd runs as in the agent image (`deploy/opensandbox.toml` says root, the ACHL comments say the image user) and whether `no_new_privileges` survives the isolation extension; check in a live sandbox with `grep -E 'NoNewPrivs|Seccomp|CapEff|CapBnd' /proc/{1,<execd>,<agent>}/status`. Known unwrapped spawn: `git status` in the prompt build runs unwrapped when the workspace is trusted (`--project-trust always`), latent in the one-run-per-sandbox flow (needs a Rust change to skip it when a wrapper is set).

**Residual (owner open point).** The ACHL sandbox image is described as running execd as the image user `agent` (uid 1000) **(unverified: `deploy/opensandbox.toml` says execd runs as root; check in a live sandbox)**, the same uid as the agent, so execd (unauthenticated, 127.0.0.1) is reachable from the agent process itself (ACHL bridge agents get file tools only, no shell tool; ACHL sandboxes run no tool wrapper): `/achl` (created at build time, agent-owned, files mode 444) is not a boundary against the agent inside its own run. The container boundary (dropped capabilities, `no_new_privs`, default seccomp) still holds; verdicts come from the separate checker sandbox. An execd auth option on the docker runtime would close this.

**Sandbox hardening (gVisor and limits).** What the OpenSandbox create API takes from the client is only `resourceLimits` (cpu, memory, disk; server defaults cpu 1, memory 512Mi, disk 2Gi apply when omitted), `networkPolicy`, `env`, `volumes` and `extensions`. There is no per-request OCI runtime, read-only rootfs, tmpfs or pids field, so none is invented in `app/sandbox.ts`. Server-side knobs live in `deploy/opensandbox.toml`: `pids_limit`, `no_new_privileges`, `drop_capabilities` (already set) and the optional, commented `[secure_runtime] type = "gvisor"`, `docker_runtime = "runsc"` block (needs `runsc` registered under `runtimes` in the Docker daemon config; server-wide, so it applies to every sandbox). **Unverified:** gVisor cannot be run on the Windows dev host, and whether the checker's `unshare -Urn` isolation works under `runsc` has not been tested; re-run `scripts/checker-live.ts` after enabling it. Nothing in the stack sets `apparmor=unconfined`; the checker's isolation extension removes seccomp/apparmor confinement server-side (see above), which is the existing residual of that design.

### Threshold profiles

| | `production` | `local` (default) |
|---|---|---|
| Trigger window | 7 complete UTC days | same |
| Eligible runs / failures / rate | 100 / 10 / 5 % | 10 / 3 / 5 % |
| Canary stages | 5 → 20 → 50 → 100 %, each at least 24 h and 100 runs per arm | same stages, at least 10 minutes and 10 runs per arm |

A deployment keeps the profile it was created with; changing `ACHL_THRESHOLD_PROFILE` later does not rewrite it. Local-profile results are never production evidence.

### Emergency switch

`ACHL_ENABLED=0` at boot opens the database read-only: receipts and the audit stay readable through the admin API, and no writer starts (no seed, rollout, projector, retention, one-shot, learner API). At runtime `POST /api/achl/admin/emergency` with `{"enabled": false}` revokes ACHL grants, frees the learning slot, ends live studies and stops new runs; the switch survives a restart.

### Checker: what the pinned checks guarantee

`checks.mjs` is a public smoke gate. `web.action` evaluates the page in a vm context built from a null-prototype sandbox with code generation off, under the Node permission model; only primitives leave it, and element state sits in closure storage behind non-configurable accessors with the prototypes frozen. `code.tests` / `code.tests_workspace` have an unforgeable verdict (rust-lightweight-agent `checks.mjs`, `runIsolatedNodeTests`): the checker's own fixed command runs the template's pinned `testFile` (or the user's original tests for `code.tests_workspace`) in a **trusted test host** under `node --test --test-isolation=none` and the Node permission model (no child process, no worker, writes only in its own tree), while the code under test runs in a **separate code host**. Every module the tests import that is not itself trusted is replaced by a synthetic module whose exports are values and proxy handles served by the code host over fd 3 as tagged JSON (parsed with `JSON.parse` and a bounded decoder, never a V8 deserializer), so agent code never runs where `assert`, `node:test` or the reporter live. The verdict is read only from a trusted reporter on fd 4, which only the test host and the orchestrator hold (stdout/stderr go to /dev/null; junit/TAP/result files and `package.json` scripts in the snapshot are ignored). The template must pin `testFileSha256` (an unpinned template fails closed, a rewritten test file fails the digest check); skipped/todo tests do not count and `minTests` sets the floor. In the checker image `run-checks.mjs` runs this as root in a code phase after the runner (the runner defers code checks): the test host is uid 1003 (`TEST_UID`, a uid that never runs untrusted code) and the code host uid 1002 (`CODE_UID`), each in its own user+network namespace (`netns-exec.sh`); the code host also gets its own PID namespace (`unshare -Urnpf --kill-child --mount-proc`), so its whole tree dies with it and it cannot see the test host in `/proc`. Both uids are swept after each check; a survivor, or any error after the code host started, is a **fail**, and only a fault of the checker before agent code ran is `unavailable`. Without root the code checks are `unavailable` (`code-tests-need-root`; dev only: `ACHL_ALLOW_SAME_UID=1`), on a pristine tree re-extracted from the root-owned `snapshot.tar`; the code host cannot signal, ptrace or open `/proc/<pid>/fd` of the test host or root, and a call that hangs, floods or crashes the code host ends in a fail. **Scope:** plain data crosses by value (Map/Set/Date/BigInt/`-0`/NaN/holes/cycles/typed arrays/RegExp/errors with `name`/`code`); async functions, default/value exports and CJS `module.exports` work; functions, classes and objects with methods or accessors stay in the code host and the test gets a Proxy handle (property reads, method calls, setters, `new`, `instanceof`); a function the test passes (comparator, `map` callback, event handler) is a synchronous callback in the code host, and callbacks may call back into the code host to a depth of 32; arguments the callee mutated in place are copied back into the test's originals; `export let` and mutated exported state are refreshed on every frame, so reads see the current value. Unsupported shapes (Proxy objects, symbols, a callback that returns a promise or is invoked after its call returned, a class instance passed *to* the code under test, user tests that spawn processes) make a test that crosses them fail (`CODE_REGRESSION`, the detail names the shape) in both checks, even if its assertions pass; an unsupported export that no test calls is harmless. An `AssertionError` thrown inside a callback is a fail even if the code under test swallows it. Handle ids are per run: an unknown or forged id, an out-of-order reply, malformed/oversized/too-deep JSON or garbage on fd 3 is a protocol fault and fails the check; the code host can reach only functions and own properties of plain objects the test itself passed (never a prototype or `constructor`). **Residual limits:** the test host still decodes data chosen by the code host (a bounded tagged decoder over `JSON.parse`; decoded objects are plain test-realm data); a test cannot assert identity between a result and an argument (results are copies); an exported value whose encoding exceeds 256 KiB is not refreshed after import; with `isolation: false` the code host keeps the uid split but loses the namespaces (non-production); the code under test can read the public test and hard-code its expected outputs; and when run without root (dev: `node --test checks.test.mjs`, the sample-code tests) both hosts share one uid, which `runPublicChecks` reports as the `code-tests-same-uid` limitation; production verdicts come only from `run-checks.mjs` as root. Do not base a promotion decision on `code.tests` alone. Verify a built checker image with `deploy/checker/smoke-image.sh <image>` (root-gated tests with skip-as-fail, `/a` vs `/opt/checker` cmp, e2e on pos/neg/forge fixtures).

`web.load` runs the page in a real headless Chromium (`playwright-core` 1.66.1 + `chromium-headless-shell`; the browser is the parser, so there is no static HTML/CSS/XML scanner any more). The checker serves the snapshot read-only over a loopback HTTP server (`127.0.0.1`, ephemeral port; only regular files inside the snapshot, `..`, encoded traversal and symlinks are refused), opens the entry file and routes **every** request: same-origin snapshot files are served; any other host or port, `http(s)`, `ws(s)` (blocked through `routeWebSocket`), `EventSource`, service-worker registration, `ftp:`, `file:` and `chrome:` is aborted and fails the verdict (`page references a network or external resource`); `data:`, `blob:` and `about:` are not network. A link that is never loaded (`<a href="https://...">`, `rel=canonical`) is fine. The verdict also fails on any uncaught error or unhandled rejection (`pageerror`), a page crash, a navigation failure, a missing entry file, a request to a snapshot file that does not exist (except `/favicon.ico`) and a page that does not reach idle. Time is virtual (`page.clock`): after the load event the clock runs `WEB_VIRTUAL_MS` (120 s of virtual time) forward (tick by tick for the first 3 s, so every animation frame runs, then in 1 s `fastForward` steps that fire each due timer and frame once, so a 10k-particle rAF canvas stays well inside the cap), so every timer, interval and animation frame scheduled up to that horizon fires at once and its requests and errors are observed (up to 3 rounds, so a timer set in a `fetch` callback runs too); idle is then 500 ms (`WEB_SETTLE_MS`) of real time with no request in flight. A real wall-clock cap (`WEB_CAP_MS`, 5 s for load + clock + settle) catches a blocked main thread (`while(true){}`), and the browser is closed in every path. A recursive `setTimeout` clock, a polling dashboard or a carousel is honest and passes. Channels that request routing cannot see are closed on purpose: every response carries a Content-Security-Policy (network-origin control only: `connect-src`/`default-src` `'self'`, inline script/style/eval stay allowed; a violation report endpoint on the same loopback server counts as a fail), which covers blob/dedicated/shared workers and `WebTransport` (it does **not** cover speculation rules: `'unsafe-inline'` permits them and prefetch is a browser-process fetch); speculation rules are caught through a CDP `Preload` session instead: every rule set the browser registers (light DOM, closed or declarative shadow roots, any frame) fails the verdict, and inside the empty netns nothing leaves even if a prefetch fires before detection; `WebTransport` always records a violation; a `SharedWorker` is allowed only for a same-origin `http(s)` script (blob:/data:/foreign URLs are violations) whose network is covered by the CSP on the worker script response (its violation reports come from the worker context, so an external `fetch`/WebSocket/`importScripts` from it fails); `RTCPeerConnection`/`webkitRTCPeerConnection` are allowed without `iceServers` (a local loopback data channel passes, any STUN/TURN url fails, however it is passed) and Chromium runs with `--force-webrtc-ip-handling-policy=disable_non_proxied_udp` and `--renderer-process-limit=4`; speculation-rules scripts are reported and removed; same-origin `window.open` popups pass (up to 5; their requests, errors and local files are watched like the page's), an external popup fails. A document's CSP leaves `font-src` open (Blink checks it when an `@font-face` rule is parsed, even if the font is never used): a used external font is still an aborted routed request and fails, an unused declaration passes. After idle the checker hovers (no click) up to 25 elements that a `:hover` rule can apply to, so a hover-only external `url()` fails. `performance.now()`/`Date` advance a small epsilon per read (never past the virtual time once the clock moves), so an honest time-budget loop ends; timers still fire only when the checker advances the clock. Lazy images and iframes are forced eager. **Known limits (author's call):** `web.load` judges what the page does on load to idle; anything a click triggers and JS-only hover handlers (`mouseover` listeners without a `:hover` rule) are not exercised (interaction belongs to `web.action`). Work first scheduled beyond 120 s of virtual time is not seen. Timers the fake clock does not own run in real time and are seen only inside the real quiet window: worker timers, `scheduler.postTask` delays, CSS animation/transition events. A page can still tell virtual from real time through a worker's clock; this cannot hide a request (the page's own timers fire only when the checker moves the clock, and nothing leaves the checker's routing/CSP/empty netns). Images written into a popup's initial `about:blank` document are never fetched by Chromium, so such a popup is not observable (nothing leaves). A harness fault before the page starts (launch failure, an error before navigation) is `unavailable`, not `fail`; once page code has run, recorded violations decide first and a browser that died during the run is a `fail` (`browser process exited during the page run`), so a page cannot turn its verdict into `unavailable` by killing the browser. The browser revision and a sha256 of the installed browser tree are in `/opt/checker/VERSION`, which is folded into `checksVersion`; Playwright's installer does not verify the CDN download against a pinned checksum, so the recorded tree hash is the audit trail and the base image is digest-pinned. If `playwright-core` or the browser cannot be loaded or started the verdict is `unavailable`, never `pass`. Chromium runs with `--no-sandbox` (the checker sandbox, i.e. container + `netns-exec.sh` user/net namespace + seccomp + dropped capabilities, is the boundary; the browser's own sandbox cannot start under that seccomp filter; **residual:** a Chromium renderer exploit would run with the checker's privileges inside that sandbox: uid 1000, empty netns, no capabilities), `--disable-gpu`, `--disable-dev-shm-usage`, no background networking, component update, sync, breakpad or safe-browsing, and a resolver rule that makes every name except `127.0.0.1` unresolvable. `web.action` is unchanged (the vm runner above). **Local runs** (the `checks.test.mjs` suite, `node --test`): `playwright-core` is found through `ACHL_PLAYWRIGHT_CORE` (module directory; the test file defaults it to `sample-code/web/node_modules/playwright-core`, installed by `@playwright/test` 1.66.1) and the browser from `PLAYWRIGHT_BROWSERS_PATH` or Playwright's default cache (`npx playwright-core install chromium-headless-shell`); without either, the Chromium tests skip with a visible reason, unless `ACHL_REQUIRE_CHROMIUM=1` is set (do this wherever the suite is the gate): then a missing browser is a failure. **Image smoke test:** `sh deploy/checker/smoke-image.sh <checker-image>` runs `run-checks.mjs --netns` inside the built image on pass / external `<img>` / infinite loop / WebRTC / SharedWorker / late-interval / late 100 s interval / 10k rAF / time-budget loop / honest SharedWorker, popup and local WebRTC / hover-only and used vs unused external font / shadow-root speculation-rules fixtures (needs docker; see the build command in `Dockerfile.checker`). In the checker image the module sits in `/opt/checker/node_modules` and the browser in `/opt/checker/browsers` (installed at build time with its OS libraries, nothing is downloaded at run time; `run-checks.mjs` passes `PLAYWRIGHT_BROWSERS_PATH` to the runner); `/opt/checker/VERSION` records the `checks.mjs`+`checks-web.mjs` digest (which `run-checks.mjs` reports as `checksVersion`), the `playwright-core` version and the browser revision.

### Output scan: measured quality

The checker scans every output for secrets (detect-secrets, pinned entropy limits `base64_limit=4.5`, `hex_limit=3.0`) and PII (9 rules × en, vi, ja). Measured on the generated corpus (seed 20261219, `deploy/checker/scan-corpus/gen_corpus.py --report`, Task 9):

- PII recall 1.0000 (200/200) for each rule × language; precision against 600 hard negatives 1.0000 (0 false positives per rule).
- Secret recall 160/160; entropy grid 150/150 recall with 0/300 code-negative false positives.
- Known false positives, fail-closed on purpose: **checksum-only rules** (they cannot tell a number from a random one that passes the checksum). Epoch-millisecond timestamps pass the Luhn check about 9.8 % of the time (`credit_card`), and arbitrary 12-digit IDs pass the My Number check about 10.2 % of the time (`jp_my_number`). Such files show as `pii_warn` and download after the user confirms. Hex hashes (sha1, sha256) look like random hex secrets and are blocked (`secret_blocked`) until an admin releases the file (`POST /api/achl/admin/files/:id/release`).

### Known limits

- The proxy adds `stream_options.include_usage` to streamed requests so cost can be reconciled. A strict provider may answer `400` to that field; no usage then means an unknown charge, which holds promotion. Do not use such a provider as the solver without a route fix.
- Live OpenSandbox, a funded provider with a qualified, priced route (step 2), the editor role and a budget are required for the live loop; this repository's `docs/achl-ac-map.md` records it as blocked until they exist.
- The learner image ships no tests or pytest. Run them from the host, from `sample-code/`, with the pinned harness2 clone on the path: `PYTHONPATH="learner;<harness2>" python -m pytest learner/tests -q --ignore=learner/tests/test_h2_demo.py` (use `:` instead of `;` on Linux/macOS). `tests/achl/learner-contract.test.ts` (part of `npx vitest run`) also runs one real learner cycle against the real BE; it skips when python or harness2 is missing (`ACHL_HARNESS2` overrides the default clone path).

## 12. Env-seeded models (3 models: frontier and local) and per-model e2e

Env only **seeds** the database at boot (`app/env-models.ts`, `app/env-seed.ts`); at runtime every model call reads the `providers` row. Put the variables from `.env.example` in `.env`:

| Variable (`<NAME>` = upper-cased name, `-` becomes `_`) | Rule |
|---|---|
| `AGENT_MODELS` | comma list, order = e2e order, `[a-z0-9_-]`, at most 32 |
| `AGENT_MODEL_<NAME>_KIND` | `frontier` or `local` |
| `AGENT_MODEL_<NAME>_BASE_URL` | frontier: `https` (added to the provider allowlist automatically). local: `http` or `https` on a loopback or private host only (127/8, 10/8, 172.16/12, 192.168/16, `::1`, `localhost`, `host.docker.internal`; hostnames are not resolved), added to the trusted local URLs |
| `AGENT_MODEL_<NAME>_MODEL`, `_API_KEY` | model id; key required for frontier, optional for local |
| `AGENT_MODEL_<NAME>_PRICE_IN_USD_PER_MTOK`, `_OUT_` | required for frontier; local defaults to 0 |
| `AGENT_MODEL_<NAME>_CONTEXT_WINDOW`, `_MAX_OUTPUT_TOKENS` | optional positive integers stored on the route (`achl_route.context_window` / `max_output_tokens`, also settable with `PUT /api/achl/admin/routes/:providerId`; `null` clears). The verified run launches the agent with them; unset = 128000 / 8192. Output must stay below the window; a change opens a new route revision |
| `ACHL_EDITOR_MODEL` | name that takes the editor role |
| `ACHL_BUDGET_USD` | total learning spend ceiling in USD (not a daily budget; spend is summed over all time), 0 to 1000000 |

A bad value stops the boot with a message naming the variable (never the value). Seeding is idempotent: the provider is upserted by name (key encrypted with the master key), and its route goes through the same code as `PUT /api/achl/admin/routes/:providerId` (frontier: region `remote`, `localOnly` 0; local: region `local`, `localOnly` 1), so a changed price opens a new route revision. A model removed from env stays in the database (one log line says it is no longer env-managed). A provider created in the UI under the same name is never overwritten: the boot fails with a clear error until one of them is renamed. Routes, the editor role and the budget are seeded only with `ACHL_ENABLED=1`. **Seed rule:** env seeds a value only when the database has none or when the env value changed since the last seed (a non-secret hash in `achl_meta`); a restart never undoes an admin's un-qualification, budget cut or role change. Seeds are audited with actor `env-seed`. Env-managed providers are read-only in the UI/API (`409 env_managed` on PATCH/DELETE): change them in env. Frontier URLs must be public hosts; URLs are stored in normalised form (origin + path, no trailing slash). Compose forwards `deploy/.env` (`env_file`, long `path`/`required` syntax: **Docker Compose >= 2.24.0** required) to the `app` and `e2e` services, so the variables above reach them:

```bash
# from deploy/
docker compose --profile e2e run --rm e2e npm run e2e -- --live-sandbox --model frontier
docker compose --profile e2e run --rm e2e npm run e2e -- --live-sandbox --all-models
docker compose --profile e2e run --rm e2e npm run e2e -- --live-sandbox --plan e2e/model-plan.json
docker compose --profile app exec app npx tsx scripts/achl-live-loop.ts --model frontier
```

One BE instance holds every preset model (up to 32 in `AGENT_MODELS`); the e2e starts ONE isolated instance seeded with all of them and runs the (case, model) pairs of a **plan file**. A pair passes only when the run completed, sandbox cleanup is confirmed and the proxy recorded token usage for that session. Output: `PASS|FAIL <case> @ <model> (<kind>)` per pair, a summary, and `reports/e2e-models-<ts>/results.json` (case, model, kind, status, error; no URL or key); Playwright output is under the same directory.

**Plan file** (`e2e/model-plan.json`, or `--plan <path>`): `{ "<case>": [<selector>, ...] }`. Cases: `smoke` (an API run "Create hello.txt" with cleanup and proxy-usage proof) and the UI families `professional`, `legal`, `office`, `web`, `code` (Playwright selects the model in the chat selector and runs the case). Selectors: an exact model name, `*` (all), `frontier:*`, `local:*`. The plan is validated before anything starts: an unknown case, an unknown model name, or a case whose selectors match no preset model stops the run naming the case and selector. Default (shipped) plan: every case on every model.

```json
{ "smoke": ["*"], "legal": ["frontier:*"], "office": ["local:*"], "web": ["my-local"], "code": ["frontier", "my-local"] }
```

Per-model runs (the owner runs them; nothing here starts a model call by itself):

- `npm run e2e -- --live-sandbox --plan [path]`: run the plan (default `e2e/model-plan.json`). **Cost: every frontier pair is billed** (a model on all 6 cases = 6 billed runs); narrow the plan to control spend.
- `--model <name>`: the plan restricted to that model. `--all-models`: the default plan (every case on every model; not combinable with `--plan`). All three need `--live-sandbox`. The scripted Playwright scenarios are not run (they assert scripted-provider output).
- `npm run achl:live -- --model <name>`: the live loop with that model's priced route as the solver and `ACHL_EDITOR_MODEL` as editor; run it in the environment of the running app (same `AGENT_MODELS`). A missing precondition is `BLOCKED on Q-1: ...`, exit 2.
- `npm run e2e` without flags is unchanged (test doubles).
