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
AGENT_PROXY_HOST=127.0.0.1
AGENT_PROXY_PORT=8788
# Management listener: loopback only. Default 8787 matches the Vite dev proxy in web/vite.config.ts.
AGENT_MGMT_PORT=8787
OPEN_SANDBOX_DOMAIN=127.0.0.1:8080
OPEN_SANDBOX_PROTOCOL=http
# OPEN_SANDBOX_API_KEY is required before any non-loopback OpenSandbox host; it is refused over plain http.
OPEN_SANDBOX_API_KEY=
AGENT_SANDBOX_IMAGE=agent-sample-rust:local
# URL the sandbox uses to reach the proxy. host.docker.internal is not defined by default on Linux (section 6).
AGENT_PROXY_PUBLIC_URL=http://172.17.0.1:8788/v1
```

Validation: `loadSettings` rejects a short operator token, a master key that is not 32 bytes, and bad ports. It does not yet validate allowlist entries; a malformed entry only fails when a provider uses it. Secrets are never echoed in errors or logs.

## 3. Allowed URLs

- `AGENT_PROVIDER_ALLOWLIST` holds the only `https://` endpoints a provider may be saved with. The base URL must match an entry exactly. Userinfo, query, fragment and redirects are rejected.
- `AGENT_TRUSTED_LOCAL_URLS` holds explicit local `http://` endpoints for development models (for example `http://127.0.0.1:11434/v1`).
- A changed base URL on an existing provider needs an explicit key decision (replace or clear) in the UI and API.

## 4. Image build

```bash
AGENT_SANDBOX_IMAGE=agent-sample-rust:local scripts/build-image.sh
```

The script builds `Dockerfile.sandbox` from the read-only `rust-lightweight-agent` checkout at the repository root (`../rust-lightweight-agent` relative to `sample-code/`, as `scripts/build-image.sh` resolves it). It needs Docker. The image runs `wss-serve` as an isolated, non-root workspace; the backend overrides the default `--help` command per run.

## 5. OpenSandbox server prerequisites (unverified)

`deploy/opensandbox.example.toml` is a sample for one Linux Docker host. Every key in it is **(unverified)** against the server release you install. Check the server's own configuration reference, pin a server version compatible with `@alibaba-group/opensandbox@1.3.1`, and then:

- Serve the API on the host at the `OPEN_SANDBOX_DOMAIN` address.
- Keep sandboxes on a bridge network; do not use host networking or mount the Docker socket.
- Make sure the sandbox can reach the proxy at `AGENT_PROXY_PUBLIC_URL` and cannot reach the management port.

Q-1 (server/SDK compatibility, label lookup, deletion semantics) is **open**. The live check in section 9 is the test for it.

## 6. Proxy bind address on Linux

`host.docker.internal` is not defined on a default Linux Docker host. Use the bridge gateway IP (commonly `172.17.0.1`, confirm with `docker network inspect bridge`):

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
- **Ambiguous create** (the create request may have left without an ID): the backend never repeats the create. It releases the slot only after the label lookup is empty and `TTL (20 min) + 60 s` has passed. An empty immediate lookup is inconclusive.
- **Host inventory when lookup cannot answer** (Q-1): check by label on the Docker host and confirm nothing is left before clearing a stuck slot:

  ```bash
  docker ps -a --filter "label=<label key the server applies>=<session UUID>"
  ```

  The label key is **(unverified)**; find it with `docker inspect <container> --format '{{json .Config.Labels}}'` on a sandbox of a known run. Remove leftovers only after confirming the session UUID.

## 9. Evidence per acceptance criterion

Run the unit suite with `npm test` and the web suite with `npm --prefix web test`. Typecheck with `npm run typecheck`. Default E2E: `npm run e2e` (add `-- --live-sandbox` for live). Evidence lands in `sample-code/reports/e2e-<timestamp>/` (gitignored): `summary.json`, `playwright.json` and `playwright-html/`.

| AC | Given / When / Then | Proof in this repo | Status |
|---|---|---|---|
| AC-01 | Saved key; model changes; URL changes without key decision | `tests/providers.test.ts` "AC-01: ..."; `web/e2e/providers.spec.ts` (CRUD, masked replacement, URL decision, clear, confirmed delete) | Verified (default E2E) |
| AC-02 | Active run; second send or in-use delete | `tests/sessions.test.ts` "accepts exactly one of two concurrent sends"; `tests/providers.test.ts` "returns 409 ... while a provider is reserved" | Verified (unit) |
| AC-03 | Partial answer; reconnect over repeated event | `web/e2e/chat.spec.ts` "reload during the stream reattaches and shows the text once"; `tests/sessions.test.ts` "resumes from the higher cursor" | Verified (default E2E + unit) |
| AC-04 | Tool permission; operator approves twice | `web/e2e/chat.spec.ts` "two tabs on one permission" (one reply, stale reply 409); `tests/agent.test.ts` "forwards one decision, rejects invalid, duplicate and unknown replies" | Verified (default E2E + unit) |
| AC-05 | Slow create; Stop before readiness | `tests/lifecycle.test.ts` "I1/AC-05: Stop right after create ..." and "cancels and destroys when stop arrives during provision" | Verified (unit with fake sandbox) |
| AC-06 | Delete failed; backend restarts | `tests/lifecycle.test.ts` "keeps the slot busy after a failed delete ... (AC-06)" and "marks an interrupted running session failed ..." | Verified (unit with fake sandbox) |
| AC-07 | Real sandbox and scripted provider; browser tool round trip (tool finished, usage 70/17, cleanup done, proxy exercised); verified cleanup | `npm run e2e -- --live-sandbox` (launcher verifies no sandbox with the run label remains) | **Unverified**: no OpenSandbox server or Docker engine on the dev host |
| AC-08 | Missing Docker or OpenSandbox; live start | `tests/e2e-boundary.test.ts` (exit != 0, stderr `preflight failed: ...`, no "mock started") | Verified |

Default E2E output (`npm run e2e`) prints `runtime: test-double sandbox+agent`. That mode uses a fake sandbox and a scripted agent transport (`tests/scripted-agent.ts`), and a local scripted OpenAI-compatible provider (`tests/scripted-provider.ts`). The scripted agent keeps the scoped proxy URL, bearer and model it is provisioned with and streams every model call through the real model proxy to that provider (the launcher fails if the provider saw no request, and records `providerRequests` in `summary.json`). It proves browser behaviour and the proxy path, not agent or model quality.

Live mode (`npm run e2e -- --live-sandbox`) runs preflight first and exits nonzero on failure with no fallback to a double. On a configured host it starts the real backend, the real Rust agent in a sandbox, and the scripted provider. Both modes run an isolated backend with a fresh per-run operator token and master key, so Playwright traces and reports never contain real credentials; the proxy listens on the port of `AGENT_PROXY_PUBLIC_URL` (or `AGENT_PROXY_PORT`). It records the sandbox IDs in `summary.json` and checks that each run's label has no remaining sandbox.

## 10. Blocked and unverified

- **Live OpenSandbox and Docker are not available on the development host.** AC-07 is not recorded. Run `npm run e2e -- --live-sandbox` on a configured host and attach its `summary.json`.
- **Q-1 (SDK/server compatibility, label lookup, deletion absence)** is unverified against a real server. Until verified, treat cleanup as unproven.
- **Rust wire details** (`write` tool argument names, `wss-serve` flags, trust mode) follow `.superpowers/sdd/2026-12-19-agent-sample/rust-wss-protocol.md` and are unverified against the built image.
- **Linux bridge reachability** of the proxy and management isolation is unverified (section 6).
- **Benchmark (FR-E2E-02 to FR-E2E-04)** is deferred. Nothing here downloads datasets, calls a paid model or grades output.
