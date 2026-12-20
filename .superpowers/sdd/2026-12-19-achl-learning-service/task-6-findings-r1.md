# Task 6 — fix round 1 findings (review base 76573b0, head 4a0a58f)

Fix each item. Rulings by controller are binding (spec SPEC-ACHLSVC-001 D-6: editor = file tools only, no shell).

## Important
1. Editor mode cannot write files. In `run --rpc` with `--permission-mode ask`, write/edit return PermissionDecision::Ask and wait forever for `interaction_response`, which the bridge refuses. RULING: editor flags use `--permission-mode auto-edit` (non-bypass, allows edit/write). Add a bridge test asserting the editor command line carries `--permission-mode auto-edit` (and not `ask`).
2. `--project-trust always` lets the uploaded workspace load `.mcp.json` stdio servers, custom agents (delegate tool), skills, prompts, AGENTS.md — breaks D-6. RULING: editor flags drop `--project-trust always` and add `--untrusted --no-mcp` (both exist in rust-lightweight-agent/src/cli.rs:125-129). Apply `--no-mcp` to achl mode too unless the brief requires MCP there (check brief; if brief is silent, add `--no-mcp` to achl mode as well). Test asserting flags present.
3. `bridge-client.ts:85-135` reconnect loops forever on auth failure / `replay_gap`: `open()` resolves at TLS secureConnect before auth is checked; each successful open resets the 5-try counter. Fix: session counts as "up" only after first valid frame (or add an explicit `{"kind":"auth_ok"}` frame from the bridge after token check — wire change allowed, update both sides + tests); treat `replay_gap` as fatal (reject pending, emit terminal error, stop reconnecting); cap total reconnects per client, not per gap. Test: wrong token → connect()/first call rejects within bounded time, no reconnect storm.
4. BridgeClient must treat every frame as hostile (bridge shares uid 1000 with the agent child):
   (a) `snapshot_chunk` accumulation unbounded, no index check (`bridge-client.ts:186-187`): cap total at 50 MiB + one chunk, reject non-contiguous index → reject the snapshot promise.
   (b) rpc-scoped `{"kind":"error"}` (e.g. `not_running`) only goes to event queue; pending prompt()/getState() never settles: route rpc-scoped errors to the oldest pending request and reject it.
   (c) `this.queue` unbounded: bound it (e.g. 10_000 frames); on overflow emit terminal error and close.
   Tests for each.

## Security (automated security-guidance, HIGH)
5. `/achl` is agent-owned 700, so the agent can rename/replace `/achl/package` or assignment despite root 444 files. RULING: `/achl` and every ancestor of `/achl/package` root-owned 755; `assignment.json` and package files root-owned 0444. `env.json` (grant) must NOT be readable by the child: it cannot live in a root-owned dir if the bridge (uid 1000) must unlink it before spawn — put it in a separate agent-owned 0700 dir outside `/achl` (e.g. `/home/agent/.achl-secret/env.json`); bridge reads + unlinks it before Popen (existing finally logic stays). Update provisionAchl, bridge paths, and the provisionAchl tests asserting ownership/modes.

## Promoted minors (RULING: security-relevant, same lines touched, cheap)
6. `achl-bridge.py:651` validate `leaseExpiresAt` (finite number, in the future) BEFORE reading env.json / Popen; invalid → `refused` frame, no child.
7. `ACHL_BRIDGE_AGENT_CMD` test hook honoured in production (`achl-bridge.py:763`): only honour it when a test-only flag/env (e.g. `ACHL_BRIDGE_TEST=1`) is set; the image never sets it.
8. `sandbox.ts:406-410` provisionAchl file paths: restrict to `/achl/` and `/workspace/` prefixes (plus the secret dir from item 5); reject others.
9. Delete committed `sample-code/deploy/__pycache__/*.pyc`; add `__pycache__/` to `sample-code/.gitignore` (create if absent).

## Ruled, no change
- Bridge and agent child share uid 1000; child can read bridge token/key. RULING: keep (plan-mandated uid 1000); mitigated by item 4 (BE treats frames hostile) and T8 receipt fences. Cost if wrong: forged frames reach BE validation, which rejects them.
