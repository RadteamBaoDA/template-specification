### Task 6: Sandbox bridge, ACHL image and bridge client

**Files:**
- Create: `deploy/achl-bridge.py`, `deploy/test_achl_bridge.py`, `deploy/Dockerfile.achl`, `app/achl/bridge-client.ts`, `tests/achl/bridge-client.test.ts`
- Modify: `app/sandbox.ts` (add `provisionAchl`), `scripts/build-image.sh` (`--achl` builds `agent-sample-achl:local` and the bench variant)

**Interfaces:**
- **Bridge wire format.** TLS on `0.0.0.0:8080`, one JSON object per line.
  - BE → bridge:
    - `{"op":"auth","token":"…","resumeAfter":0}`. This must be the first frame. A wrong token closes the connection.
    - `{"op":"launch","mode":"achl"|"editor","leaseExpiresAt":<unix secs>}`.
    - `{"op":"rpc","command":{…}}`. Only `type` ∈ `prompt|get_state|get_context_breakdown|abort` is forwarded. Anything else gets `{"kind":"refused","type":…}`.
    - `{"op":"snapshot","dir":"/workspace/out"}`.
    - `{"op":"kill"}`.
  - Bridge → BE:
    - `{"seq":n,"kind":"stdout","line":"…"}` and `{"seq":n,"kind":"exit","code":c}`. Seq is contiguous from 1, and a buffered replay follows `resumeAfter`.
    - `{"kind":"snapshot_chunk","index":i,"data":"<b64 ≤ 256 KiB>"}`, then `{"kind":"snapshot_end","sha256":"…","bytes":n}`.
    - `{"kind":"error","code":"…"}`.
- **Bridge launch.**
  - `achl` mode: `rust-lightweight-agent run --rpc --achl-assignment /achl/assignment.json --achl-package /achl/package --cwd /workspace`.
  - `editor` mode: `rust-lightweight-agent run --rpc --tools read,write,edit,ls,find,grep --cwd /workspace` plus the existing locked non-bypass permission flags of `sandbox.ts`.
  - The child env is only `PATH`, `HOME`, and either `ACHL_GRANT` (achl) or `OPENAI_BASE_URL`, `OPENAI_API_KEY` and `AGENT_MODEL` (editor), all read from `/achl/env.json`, which the bridge deletes after reading.
  - The snapshot is a tar of `dir` with symlinks and paths outside `/workspace` refused, capped at 50 MiB.
  - The child is kept across a disconnect and killed at `leaseExpiresAt`.
- `SandboxClient.provisionAchl(id, opts: {files: Array<{path: string; data: string | Buffer; mode: number}>; signal}): Promise<RunSandbox>`.
  - It reuses TLS generation, the token, the probe and `waitForWss`.
  - It writes the files with owner `agent`. `/achl/package/**` is mode 444 and owned by root. The bridge is started as `python3 /opt/achl/achl-bridge.py` with `uid: 1000`.
- `class BridgeClient`:
  - `connect(sb: RunSandbox, opts?: {socketFactory?}): Promise<void>`
  - `launch(mode, leaseExpiresAt): Promise<void>`
  - `prompt(id: string, message: string): Promise<void>`. It resolves on the `response` ACK with `success: true` and throws on `success: false`.
  - `getState(): Promise<{achlMetrics?: AchlMetrics; usage: {input; output}}>`
  - `abort(): void`
  - `snapshot(dir): Promise<{tar: Buffer; sha256: string}>`
  - `events(): AsyncGenerator<BridgeEvent>`
  - `ackedSeq: number`
- `BridgeEvent = {kind: "agent_event"; promptId: string | null; event: {type: string; …}} | {kind: "exit"; code}`. The client dedupes by seq, reconnects with `resumeAfter = ackedSeq`, and attributes non-terminal events to the in-flight prompt ID.
- `AchlMetrics = {turns; toolCalls; invalidCalls; retries; repairs; usageKnown}`.

- [ ] **Step 1: Write the failing Python test** `deploy/test_achl_bridge.py` (stdlib `unittest`). It uses self-signed certs from `tests/fixtures/certs/` and a fake child `deploy/testdata/fake_agent.py`, set through `ACHL_BRIDGE_AGENT_CMD`.
  - Cases: wrong token is closed; `shutdown` is refused; seq is contiguous; reconnect with `resumeAfter` replays only the missing lines; a snapshot with a symlink is refused; the env file is deleted after launch; lease expiry kills the child.
- [ ] **Step 2: Run** `py -3.12 -m unittest deploy/test_achl_bridge.py -v`. Expected: FAIL (no bridge).
- [ ] **Step 3: Implement** `achl-bridge.py` with `ssl`, `socketserver`, `subprocess`, `tarfile`, `threading` and `json` only.
- [ ] **Step 4: Write the failing TS tests** `bridge-client.test.ts` against a real bridge on localhost:
  - `duplicate seq after reconnect is ignored`.
  - `agent_end with promptId resolves the turn`.
  - `turn_error before agent_end is reported`.
  - `refused command surfaces as error`.
  - The tests skip when `py -3.12` is absent.
- [ ] **Step 5: Implement** `bridge-client.ts` on `tls.connect` with the run CA and servername. Never log frame contents.
- [ ] **Step 6: Run** both suites. Expected: PASS.
- [ ] **Step 7: Image check.** Run `bash scripts/build-image.sh --achl`, then `docker run --rm agent-sample-achl:local python3 /opt/achl/achl-bridge.py --self-test`. Expected: exit 0. `Dockerfile.achl` is `FROM agent-base` + `COPY deploy/achl-bridge.py /opt/achl/`, root-owned, mode 555.
- [ ] **Step 8: Commit** `feat(achl): sandbox bridge, ACHL image and TLS bridge client`.

