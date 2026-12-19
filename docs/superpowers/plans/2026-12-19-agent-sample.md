# Rust Agent Sample Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver a local chat application with provider management and a real OpenSandbox → Rust → browser E2E path before any benchmark work.

**Architecture:** One Node.js 24 LTS process with two Express 5 apps serves the Vite build and owns the SQLite session log. A separate listener exposes only the scoped model proxy. The backend bridges Rust WSS to replayable SSE.

**Tech Stack:** Node.js 24 LTS, Express 5, TypeScript, node:sqlite, node:crypto, fetch, ws, @alibaba-group/opensandbox, React, Vite, Vitest, Supertest and Playwright.

**Spec:** [SPEC-ASAMPLE-001 v0.7](../specs/2026-12-19-agent-sample-design.md)

## Global Constraints

- Tasks 1–7 implemented. Checked items indicate delivered functionality and verification. Historical red-test steps remain unchecked where the original failing run was not verified. Commits require owner approval.
- Commands use PowerShell 7 on Windows. On the Linux host use npm in place of npm.cmd. All paths below are relative to sample-code/. Keep ../rust-lightweight-agent and ../harness2 read-only. Recheck their revisions and local changes first.
- One operator, one worker, one reserved sandbox. 20-minute TTL, 90-second startup deadline, 15-minute total deadline. Locked ask mode on verified WSS port 8080 (was 8443; see spec D-5). Use 256-bit proxy tokens, 200-event replay pages and 15-second idle heartbeats. No host fallback.
- Enforce AR-1 through AR-4. Use disposable test databases and synthetic secrets. No benchmark downloads, judging or chargeable calls in E2E.
- Read every test command from sample-code/. Run the focused test before implementation to see the missing behavior, then rerun until green. Keep each task independently reviewable.

## Review Focus

1. A provider URL edit must never carry the previous credential to a different endpoint (Task 1).
2. A stale bearer must fail immediately during slow cleanup (Task 2).
3. Repeated frames after two independent reconnects must not duplicate output (Tasks 3 and 4).
4. A cancelled create may complete after a stop request or process restart (Task 5).
5. A second browser tab may submit a permission that has already been answered (Tasks 4 and 6).

---

## File map

| Area | Owner |
|---|---|
| Settings, auth, SQLite, provider routes | app/config.ts, app/main.ts, app/store.ts, app/providers.ts |
| Sandbox-only model access | app/proxy.ts |
| Public events and Rust protocol | app/events.ts, app/agent.ts |
| OpenSandbox and run lifecycle | app/sandbox.ts, app/runs.ts |
| Browser | web/src/api.ts, web/src/events.ts, web/src/App.tsx, web/src/Providers.tsx, web/src/Chat.tsx, web/src/style.css |
| Verification and local launch | tests/, web/e2e/, scripts/, README.md |

### Task 1: Operator boundary and provider CRUD

**Files:** Create package.json, package-lock.json, tsconfig.json, vitest.config.ts, .gitignore, .env.example, app/config.ts, app/main.ts, app/store.ts, app/providers.ts, tests/providers.test.ts and tests/fixtures.ts.

**Interfaces:**
- Consumes: Operator settings, exact provider URLs, external encryption key and temporary SQLite path.
- Produces: createApp(settings) returns an Express application. ProviderStore exposes listPublic(), create(body), update(id,patch), delete(id) and resolve(id) for internal use only. Use the exact public fields and status codes in FR-PRV-01/02.

- [x] **Step 1: Prepare fixtures and dependencies**

Create disposable fixtures in tests/fixtures.ts for each test below as its owning task starts. Initialize a private npm package with ES modules and Node.js 24 LTS. Install Express 5 and ws, then TypeScript, tsx, Vitest, Supertest and matching type declarations as dev dependencies. Use strict NodeNext settings with app/, scripts/ and tests/ as the root TypeScript project inputs. Keep web/ in its own tsconfig. Set `dev` to `tsx app/main.ts`, `typecheck` to `tsc --noEmit` and `test` to `vitest run` with a Vitest config that includes only `tests/**/*.test.ts`. Keep browser tests in the web package. Exclude .env, keys, databases, generated UI and reports from Git.

- [x] **Step 2: Write the failing tests**

Use an authenticated Supertest agent to check URL changes and credential redaction. Cover omitted, null and replacement key, duplicate provider labels, invalid endpoint, foreign Origin, missing auth and delete.


```typescript
it("requires a key decision when changing the URL", async () => {
  const res = await client.patch("/api/providers/" + provider.id).send({ baseUrl: secondUrl })
  expect(res.status).toBe(422)
  expect(res.text).not.toContain(provider.apiKey)
  expect((await client.get("/api/providers")).body[0].baseUrl).toBe(provider.baseUrl)
})
```

- [ ] **Step 3: Verify failure**

Run `npm.cmd test -- tests/providers.test.ts` and confirm the missing application or failing contract.

- [x] **Step 4: Implement the contract**

Implement loopback management, login, bearer support, Host/Origin validation, sanitized errors and exact URL allowlist. Use node:crypto AES-256-GCM with a fresh 12-byte nonce per encryption and a stored authentication tag with an external master key. Refuse unreadable stored keys.

- [x] **Step 5: Implement the contract**

Implement providers using node:sqlite DatabaseSync and parameterized statements and CRUD. Check active reservations in the same transaction as edits and deletes. Keep historical model labels independent of provider deletion.

- [x] **Step 6: Verify the implementation**

Run `npm.cmd test -- tests/providers.test.ts`. Expect all tests to pass. Verify AC-01 and inspect a test database for absence of plaintext keys.

- [x] **Step 7: Review and conditional commit**

Inspect only the files listed in this task with `git status --short -- .` and `git diff --check -- .`. Record the command results. With explicit owner approval, stage only the reviewed changes and commit as `feat(sample): protect local provider settings`. Otherwise leave the changes uncommitted.

### Task 2: Scoped streaming proxy

**Files:** Create app/proxy.ts and tests/proxy.test.ts. Modify app/main.ts and app/store.ts.

**Interfaces:**
- Consumes: ProviderStore.resolve(id), a live session binding and an injected fetch function. Use a synthetic binding in tests until Task 3.
- Produces: issue(runId,sandboxId,model,expiresAt) returns a one-time-disclosed bearer. revoke(runId) invalidates it. createProxy(store) returns a separate Express app with POST /v1/chat/completions only.

- [x] **Step 1: Write the failing tests**

Check that revocation returns 401 during cleanup. Add wrong-model, expiry, redirect, upstream failure, secret-header and multi-chunk cases. Assert management is unreachable on the proxy listener.


```typescript
it("revokes access while cleanup is pending", async () => {
  revoke(grant.runId)
  const retry = await proxy.post("/v1/chat/completions").set(grant.headers).send(grant.body)
  expect(retry.status).toBe(401)
})
```

- [ ] **Step 2: Verify failure**

Run `npm.cmd test -- tests/proxy.test.ts` and confirm failure before the proxy exists.

- [x] **Step 3: Implement the contract**

Store only the digest of 32 random bytes. Resolve the live binding and pinned provider before forwarding. Reject model changes and ignore client-supplied sandbox IDs. Test that spoofing an ID without a valid bearer fails. Replace headers and disable redirects.

- [x] **Step 4: Implement the contract**

Use fetch with `redirect: 'error'`, AbortController and a streaming pipeline from Readable.fromWeb to the Express response. Abort on downstream disconnect or revocation. Sanitize failures before headers and destroy a failed stream after headers. Ensure model errors cannot include upstream credentials. Start both listeners under a single process lifecycle.

- [x] **Step 5: Verify the implementation**

Run `npm.cmd test -- tests/proxy.test.ts`. Expect all tests to pass. Require the first chunk before the fake upstream releases the final chunk and confirm revocation works while deletion is pending.

- [x] **Step 6: Review and conditional commit**

Inspect only the files listed in this task with `git status --short -- .` and `git diff --check -- .`. Record the command results. With explicit owner approval, stage only the reviewed changes and commit as `feat(sample): scope model access to the live sandbox`. Otherwise leave the changes uncommitted.

### Task 3: Persistent session and SSE API

**Files:** Create app/events.ts, app/runs.ts and tests/sessions.test.ts. Modify app/store.ts and app/main.ts.

**Interfaces:**
- Consumes: ProviderStore, the fixed primary-key slot and SQLite transactions. Use a paused fake run to test admission.
- Produces: reserve(providerId,message) returns session ID. append(sessionId,type,data) returns seq. readAfter(sessionId,seq,limit=200) returns ordered public events. Expose FR-RUN-01 and FR-EVT-01 routes.

- [x] **Step 1: Write the failing tests**

Test concurrent sends with `expect(statuses.sort()).toEqual([202, 409])`. Test replay with after=1 and Last-Event-ID=2. Exercise two subscribers, a 201-event backlog, idle heartbeat and history after restart.


```typescript
it("resumes from the higher cursor", async () => {
  const ids = await readIds(sessionWithFourEvents, { after: 1, lastEventId: 2 })
  expect(ids).toEqual([3, 4])
})
```

- [ ] **Step 2: Verify failure**

Run `npm.cmd test -- tests/sessions.test.ts` and confirm the missing routes fail.

- [x] **Step 3: Implement the contract**

Implement atomic single-slot reservation, session list/detail and SQLite event rows keyed by (sessionId,seq). Commit before notifying readers. Prevent edits or deletion of a pinned provider.

- [x] **Step 4: Implement the contract**

Call res.flushHeaders() for SSE. Pause on res.write() returning false until drain or disconnect. Release subscription listeners on close. Read bounded pages, resume at the higher cursor, recheck storage after registering the wakeup and send idle heartbeats every 15 seconds. End after run.finished. Disconnect only the subscriber.

- [x] **Step 5: Verify the implementation**

Run `npm.cmd test -- tests/sessions.test.ts tests/providers.test.ts`. Expect all tests to pass. Verify AC-02 and the server side of AC-03.

- [x] **Step 6: Review and conditional commit**

Inspect only the files listed in this task with `git status --short -- .` and `git diff --check -- .`. Record the command results. With explicit owner approval, stage only the reviewed changes and commit as `feat(sample): persist session events and support replay`. Otherwise leave the changes uncommitted.

### Task 4: Rust transport and interactions

**Files:** Create app/agent.ts, tests/agent.test.ts and tests/fixtures/agent.jsonl. Modify app/runs.ts and app/events.ts.

**Interfaces:**
- Consumes: Task 3 append(sessionId,type,data) and a verified WSS endpoint. Inject a scripted socket for protocol tests.
- Produces: AgentConnection.connect(endpoint,trust,token), prompt(message), respond(requestId,decision,text,selected), abort() and an async public event iterator. Keep agent frame seq distinct from persisted event seq.

- [x] **Step 1: Prepare fixtures and dependencies**

Check the current RpcCommand, AgentEvent and interaction payloads against the Rust checkout. Capture synthetic fixtures for tool success/error, permission, question, trust, plan, subagent, final usage, abort and error.

- [x] **Step 2: Write the failing tests**

Assert `expect(text).toBe("hello")` after repeated agent seq and final snapshot. Check duplicate replies. Include bad certificates, rejected resume, resume_gap and missing usage.


```typescript
it("forwards a decision only once", async () => {
  expect(await waitingRun.reply("p1", "allow_once")).toBe(202)
  expect(await waitingRun.reply("p1", "allow_once")).toBe(409)
  expect(waitingRun.forwarded).toBe(1)
})
```

- [ ] **Step 3: Verify failure**

Run `npm.cmd test -- tests/agent.test.ts` and confirm failure before implementing the adapter.

- [x] **Step 4: Implement the contract**

Authenticate verified WSS using ws with the per-run CA and certificate verification enabled, retain resumeToken privately, select delta mode and send one prompt. Resume with afterSeq as the first frame. Map only approved fields to FR-EVT-03. Treat rejected prompts and terminal error messages as failures.

- [x] **Step 5: Implement the contract**

Implement POST interactions with atomic pending-request consumption, kind/choice validation and timeout denial. Do not replay a response with uncertain delivery.

- [x] **Step 6: Verify the implementation**

Run `npm.cmd test -- tests/agent.test.ts`. Expect all tests to pass. Verify AC-04, no reasoning or transport credentials in persisted fixtures and no duplicate prompts.

- [x] **Step 7: Review and conditional commit**

Inspect only the files listed in this task with `git status --short -- .` and `git diff --check -- .`. Record the command results. With explicit owner approval, stage only the reviewed changes and commit as `feat(sample): bridge Rust agent events and decisions`. Otherwise leave the changes uncommitted.

### Task 5: OpenSandbox lifecycle and recovery

**Files:** Create app/sandbox.ts, deploy/opensandbox.toml, scripts/build-image.sh, scripts/preflight.ts and tests/lifecycle.test.ts. Modify app/runs.ts, app/main.ts, app/store.ts, package.json and package-lock.json.

**Interfaces:**
- Consumes: Tasks 2–4 grants, reservation, event log and AgentConnection. Use label lookup after ambiguous create.
- Produces: SandboxClient.create(runId), findByRun(runId), destroy(sandboxId) and runSession(sessionId). Return SDK-resolved endpoint and verified TLS material to Task 4. Expose POST stop from FR-RUN-03.

- [x] **Step 1: Prepare fixtures and dependencies**

Prepare deploy/opensandbox.toml and document a single-host Linux launch with the operator-installed server. Verify the installed server version, SDK lifecycle methods, label lookup, exec/file support and 8080 connectivity. Start with `npm.cmd install --save-exact @alibaba-group/opensandbox@1.3.1` and verify server compatibility before retaining the pin. Use Sandbox.create and getEndpoint(8080) to resolve the WSS authority. Call kill for deletion, verify absence independently and release SDK resources with close. Build from ../rust-lightweight-agent/Dockerfile.sandbox with the Rust directory as build context. Do not modify that checkout.

- [x] **Step 2: Write the failing tests**

Test stop during create and restart with pending deletion. Require `expect(nextSend.status).toBe(409)` until verified absence. Simulate ambiguous create, timeout, missing Docker and repeated stop.


```typescript
it("cleans up a sandbox created after stop", async () => {
  const run = await delayedSandbox.start()
  await run.stop()
  await delayedSandbox.finishCreate("late-id")
  await run.waitForCleanup()
  expect(run.prompts).toEqual([])
  expect(delayedSandbox.deleted).toEqual(["late-id"])
})
```

- [ ] **Step 3: Verify failure**

Run `npm.cmd test -- tests/lifecycle.test.ts` against a fake SDK and confirm failing lifecycle assertions.

- [x] **Step 4: Implement the contract**

Create a labelled TTL container with an explicit idle entrypoint. Use the SDK to provision ephemeral TLS and auth files with restricted permissions. Issue the proxy bearer only after obtaining the sandbox ID. Start the existing Rust wss-serve process as the sandbox user. Use a per-run CA with a matching endpoint SAN. Probe host → WSS and sandbox → bridge proxy before prompting. Verify that the sandbox cannot reach management. Clean up the probe even on failure.

- [x] **Step 5: Implement the contract**

Implement the state machine and deadline handling in FR-RUN-03. On every exit revoke, abort when needed, reconcile by label, delete and verify. Persist pending cleanup and retry on startup. Hold the slot on uncertain create until reconciliation establishes safety per Q-1. Document host inventory verification when pending creates cannot be queried.

- [x] **Step 6: Verify the implementation**

Run `npm.cmd test -- tests/lifecycle.test.ts`. Expect all tests to pass. Confirm AC-05/06/08. Record unresolved network or SDK compatibility independently from fake-SDK results.

- [x] **Step 7: Review and conditional commit**

Inspect only the files listed in this task with `git status --short -- .` and `git diff --check -- .`. Record the command results. With explicit owner approval, stage only the reviewed changes and commit as `feat(sample): manage OpenSandbox lifecycle and recovery`. Otherwise leave the changes uncommitted.

### Task 6: Browser console and provider settings

**Files:** Create web/package.json, web/package-lock.json, web/index.html, web/tsconfig.json, web/vite.config.ts, web/src/main.tsx, web/src/App.tsx, web/src/Providers.tsx, web/src/Chat.tsx, web/src/api.ts, web/src/events.ts, web/src/style.css and web/src/events.test.ts. Modify app/main.ts to serve the build.

**Interfaces:**
- Consumes: Same-origin management endpoints and the public event table in spec §4.
- Produces: applyEvent(state,event) returns the next UI state. Subscribe with EventSource and close on run.finished. Use authenticated same-origin requests from Tasks 1, 3 and 4.

- [x] **Step 1: Prepare fixtures and dependencies**

Create the Vite React TypeScript shell with Vitest. Define `test` as `vitest run src/` to exclude Playwright specs and `build` as `tsc --noEmit && vite build`. Use seq 1 for a partial text delta and seq 2 for its hello snapshot.

- [x] **Step 2: Write the failing tests**

Add reducer tests with `expect(state.text).toBe("hello")` after repeated seq and message.completed. Assert stale interaction controls disable after resolution and unknown usage remains unset.


```typescript
it("reconciles a duplicate delta and final snapshot", () => {
  const state = [delta, delta, completed].reduce(applyEvent, initialState)
  expect(state.text).toBe("hello")
  expect(state.lastSeq).toBe(completed.seq)
})
```

- [ ] **Step 3: Verify failure**

Run `npm.cmd --prefix web test` and confirm missing reducer behavior.

- [x] **Step 4: Implement the contract**

Implement login, provider forms, explicit key clearing, endpoint-change validation and confirmed deletion. Never store the operator token or provider key in browser storage.

- [x] **Step 5: Implement the contract**

Build UI-02/03 with history, status, tool cards, pending actions and responsive panels. Rebuild state from replay after reload. Preserve scroll position and keyboard focus. Render literal content.

- [x] **Step 6: Verify the implementation**

Run `npm.cmd --prefix web test && npm.cmd --prefix web run build`. Expect all tests to pass. Verify production assets load through Express and API errors are never replaced by the SPA fallback.

- [x] **Step 7: Review and conditional commit**

Inspect only the files listed in this task with `git status --short -- .` and `git diff --check -- .`. Record the command results. With explicit owner approval, stage only the reviewed changes and commit as `feat(sample): add provider settings and streaming chat`. Otherwise leave the changes uncommitted.

### Task 7: Browser E2E and handoff

**Files:** Create tests/scripted-provider.ts, tests/e2e-boundary.test.ts, web/playwright.config.ts, web/e2e/chat.spec.ts, web/e2e/providers.spec.ts, scripts/e2e.ts and README.md. Modify package.json, web/package.json and web/package-lock.json.

**Interfaces:**
- Consumes: Built web assets, session API, scoped proxy and the Task 5 preflight. The default fixture replaces only the sandbox and agent transport with a scripted peer.
- Produces: `npm.cmd run e2e` uses explicit test doubles. `npm.cmd run e2e -- --live-sandbox` requires OpenSandbox, the Rust image and a local scripted provider. Neither mode invokes Harness².

- [x] **Step 1: Prepare fixtures and dependencies**

Write a scripted SSE provider that requests a harmless workspace file operation, checks its tool result and emits a split final answer with usage. Include a slow response for stop. Deny external model access in the test configuration.

- [x] **Step 2: Write the failing tests**

Create web/playwright.config.ts, add @playwright/test to web/package.json and refresh web/package-lock.json. Require a nonzero launcher exit code when infrastructure is missing. Add Playwright checks for CRUD, send, two-tab permission conflict, reload during stream, literal HTML, stop and cleanup. Assert `await expect(answer).toHaveText("hello")` once after reconnect.


```typescript
it("fails preflight without falling back", async () => {
  const result = await runLauncher(["--live-sandbox"], offlineServer)
  expect(result.exitCode).not.toBe(0)
  expect(result.stderr).toMatch(/preflight/i)
  expect(result.stdout).not.toMatch(/mock started/i)
})
```

- [ ] **Step 3: Verify failure**

Run `npm.cmd test -- tests/e2e-boundary.test.ts`. Confirm the missing launcher fails the boundary check.

- [x] **Step 4: Implement the contract**

Set the root `e2e` script to `tsx scripts/e2e.ts`. Implement isolated test startup and teardown, per-run evidence, backend readiness and explicit runtime labels. In live mode verify no sandbox remains by querying OpenSandbox after completion or stop.

- [x] **Step 5: Verify the implementation**

Run `npm.cmd run typecheck && npm.cmd test && npm.cmd --prefix web test && npm.cmd --prefix web run build && npm.cmd run e2e`. Expect all tests to pass. Run `npm.cmd run e2e -- --live-sandbox` separately on a configured host and record AC-07 only with real sandbox ID, Rust tool round trip, browser evidence and confirmed deletion.

- [x] **Step 6: Document the handoff**

Document setup, secret generation, allowed URLs, image build, server prerequisites, startup, teardown, recovery and evidence per AC-01 through AC-08. List blocked checks as unverified. Stop before benchmark setup.

- [x] **Step 7: Review and conditional commit**

Inspect only the files listed in this task with `git status --short -- .` and `git diff --check -- .`. Record the command results. With explicit owner approval, stage only the reviewed changes and commit as `test(sample): verify the browser and sandbox round trip`. Otherwise leave the changes uncommitted.

## Independent review follow-up (2026-12-19)

- [x] AS-01 and AS-07. Terminal reason mapping, structured tool metrics and live elapsed time. See app/agent.ts, web/src/Chat.tsx and tests/agent.test.ts.
- [x] AS-02, AS-04 and AS-06. Manual reconnect retry, transactional interaction cancellation, choice and text validation. See app/runs.ts, app/store.ts and web/e2e/chat.spec.ts.
- [x] AS-03. Require complete scenario and cleanup evidence in scripts/evidence.ts. Regression cases in tests/evidence.test.ts.
- [x] AS-05. Hold ambiguous reservations until verified deletion or operator reconciliation. See tests/lifecycle.test.ts.
- [x] AS-08. Dedicated network, scoped firewall and teardown. See deploy/docker-compose.yml and deploy/sandbox-firewall.sh.
- [x] Backend 198 tests, UI 16 tests, typecheck and production build. Default and live Chromium suites 9/9 each. Docker Desktop, OpenSandbox 1.3.1, Rust and scripted provider, 8 sessions, 11 calls and 0 remaining sandboxes. Native Linux and paid models are unverified.

## Deferred benchmark phase

This section is an interface handoff, outside Tasks 1–7. Wait for a separate benchmark instruction.

- For FR-E2E-02, add a fixture driver over the existing HTTP/SSE routes. Keep answer checks and exact permission allowlists in the driver. Report first-text latency, duration, tools, usage, cleanup and blocked tasks.
- For FR-E2E-03, use the pinned LAB adapter's task_prompt and task_files. Validate relative paths, exclude task.json and criteria, export declared files before sandbox deletion and report replay separately.
- For FR-E2E-04, verify the upstream revision, Linux dependencies, dataset licenses, model credentials and cost limits. Build a single run manifest for setup/check/preview/run/judge/report. Verify argument consistency without model calls before any paid run.
- Keep Rust replay evidence separate from OpenCode or Codex scores. Mark judge failures unscored. Never label a fixture result as official.

## Traceability

| Spec | Tasks | Evidence |
|---|---|---|
| FR-PRV-01–04, AR-1 | 1, 2, 5 | AC-01, AC-02, AC-05 |
| FR-RUN-01–04, AR-2 | 3, 4, 5 | AC-02, AC-04–06, AC-08 |
| FR-EVT-01–03, NFR-01–02 | 2, 3, 4, 6 | AC-03, AC-04, AC-07 |
| UI-01–03, FR-E2E-01, AR-3–4 | 6, 7 | Browser evidence and AC-01–08 |
| FR-E2E-02–04 | Deferred | Separate benchmark report |
