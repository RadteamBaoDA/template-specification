# Task 6 report
Status: DONE_WITH_CONCERNS. Branch achl/t6 (worktree achl-t6), one commit `feat(achl): sandbox bridge, ACHL image and TLS bridge client`.

Files: deploy/achl-bridge.py, deploy/test_achl_bridge.py, deploy/testdata/fake_agent.py, deploy/Dockerfile.achl, app/achl/bridge-client.ts, tests/achl/bridge-client.test.ts, app/sandbox.ts (provisionAchl, AchlProvisionOptions, SdkWriteEntry.data widened to string|Uint8Array), scripts/build-image.sh (--achl), tests/sandbox.test.ts (+2 tests), stubs `provisionAchl` in tests/lifecycle.test.ts FakeSandbox and tests/scripted-agent.ts (interface now requires it).

TDD: Python RED = 7 errors with bridge absent (file moved aside), GREEN = 7 pass (symlink case skipped on Windows, passes on Linux in the image: 7/7 OK). TS: bridge-client 4 pass; full `npx vitest run` 12 files / 218 tests pass; typecheck clean. Note: implementation was drafted before the RED run (RED was produced by temporarily removing the bridge), not strictly test-first.

Docker (available): built agent-sample-achl:local (on agent-sample-rust:local) and agent-sample-achl-bench:local (on bench); `python3 /opt/achl/achl-bridge.py --self-test` exit 0; file is root:root 555; the Python suite passes inside the image. I did not run `scripts/build-image.sh --achl` end to end (it rebuilds the Rust image); I ran the equivalent two docker builds.

Design notes / concerns:
- `--lock-permissions` is wss-serve only; `run` rejects it as an unknown flag (cli.rs parse_run). Editor mode therefore uses `--permission-mode ask --project-trust always` (non-bypass) without it.
- Bridge extra CLI args: --listen --tls-cert --tls-key --token-file --achl-dir --workspace (defaults 0.0.0.0:8080, /achl, /workspace); prints `listening <port>`. provisionAchl passes only the first four.
- provisionAchl: creates all ancestor dirs of file paths (root 755 under /achl/package, agent 700 elsewhere); /achl is agent-owned 700 so the bridge can delete env.json. Paths must be absolute with no `..`. The probe reuses cfg proxy/management settings.
- Replay buffer capped at 64 MiB in memory; resume older than the buffer gives error `replay_gap`. Newest connection replaces the old one.
- Client: ackedSeq is resume watermark; separate dedupe by highest seen seq. Auto-reconnect (5 tries, 200 ms). Pending requests reject on connection loss. `rpc()`, `kill()`, `close()` added beyond the brief. Client never logs frames; error messages carry only fixed codes.
- The first TLS-side failure of `connect` reports "bridge TLS connect failed" (no details).
- Wrong-token detection on the client is by socket close (reconnect loop then ends in an "reconnect failed" error event); no explicit auth-failed signal exists in the wire format.

## Fix round 1
Process note: fixes were implemented before the new tests were run to red for most items (tests written right after; not strict test-first).

1. Editor write: `EDITOR_FLAGS` now `--permission-mode auto-edit`. Test: `CommandLineTest.test_editor_flags` (asserts auto-edit, no `ask`).
2. Project trust: editor drops `--project-trust always`, adds `--untrusted --no-mcp`; achl mode adds `--no-mcp` (brief silent on MCP). Command line built by new `Bridge.command(mode)`. Tests: `test_editor_flags`, `test_achl_flags_no_mcp`.
3. Reconnect: wire change — bridge sends `{"kind":"auth_ok"}` right after token check (before replay/replay_gap). Client `open()` resolves only on auth_ok (10 s timeout; any other first frame destroys). `replay_gap` is fatal (`fatal()`: reject pending/snapshot, terminal error, no reconnect). Lifetime reconnect cap 10 (never reset), 5 consecutive tries per outage. Tests: py `test_auth_ok_first_frame`; TS `bad token: connect rejects promptly, no reconnect storm`, `replay_gap is fatal…`, `reconnects are capped across the client lifetime`.
4. Hostile frames: (a) snapshot chunk index must equal count, total ≤ 50 MiB+256 KiB else snapshot rejects (`snapshot chunks must be contiguous`, `snapshot accumulation is capped`); (b) `not_running` error rejects oldest pending (`rpc-scoped not_running error rejects the pending request`); (c) queue bound 10 000 → terminal error + close (`event queue overflow is terminal`). Extras: null/array frames and non-integer seq no longer throw inside the socket handler (`null child lines are ignored; null/array frames surface as a stream error, not a crash`); handler exceptions are fatal-wrapped.
5. /achl ownership: provisionAchl makes `/achl` and all dirs under it root 755, all files under `/achl/` root 444; env.json now at `/home/agent/.achl-secret/env.json` (dir agent 700); bridge `--secret-dir` (default that path) reads+unlinks it. Test: `SandboxClient.provisionAchl › makes /achl root-owned…`.
6. `leaseExpiresAt` must be finite number > now, checked before env.json read/Popen; error frame `{"kind":"error","code":"bad_lease"}` (existing refusal convention, not a `refused` frame). Test: `test_bad_lease_refused_before_env_read` (also asserts env.json untouched).
7. `ACHL_BRIDGE_AGENT_CMD` honoured only with `ACHL_BRIDGE_TEST=1` (`agent_cmd_override`). Test: `test_agent_cmd_hook_needs_test_flag`; existing py and TS bridge tests set the flag.
8. provisionAchl paths limited to `/achl/`, `/home/agent/.achl-secret/`, `/workspace/`. Test: `rejects relative, traversing or out-of-prefix file paths`.
9. Removed tracked `deploy/__pycache__/*.pyc`; `sample-code/.gitignore` += `__pycache__/`.

Commands: `npx vitest run` (sample-code) → 13 files / 226 tests pass; `npm run typecheck` clean; `py -3.12 -m unittest discover -s sample-code/deploy -p "test_achl_bridge.py"` → 12 tests OK (1 skipped: symlink on Windows). Docker: built `agent-sample-achl:local` via `docker build -f Dockerfile.achl --build-context agent-base=docker-image://agent-sample-rust:local` (not `build-image.sh --achl`, same as round 0); `python3 /opt/achl/achl-bridge.py --self-test` → ok, exit 0. Python suite not re-run inside the image this round.
Note: caller of provisionAchl (later task) must put env.json at `/home/agent/.achl-secret/env.json`.

## Fix round 2

**C1** `deploy/achl-bridge.py` `Bridge.command("achl")`: removed `--no-mcp`; argv is now exactly `run --rpc --achl-assignment … --achl-package … --cwd /workspace` (the binary forces no-MCP/untrusted itself). Editor argv unchanged. Tests: `test_achl_flags_no_mcp` replaced by `test_achl_argv_is_exact_allowlist`; new `test_real_binary_accepts_achl_argv` / `test_real_binary_accepts_editor_argv` run the real debug binary (ACHL_RUST_BIN or default path; skip if absent) and assert no "forbidden in ACHL mode"/unknown-flag. RED: exact-argv test failed on the extra `--no-mcp`; real-binary test failed with `Flag --no-mcp is forbidden in ACHL mode`. GREEN after fix (binary present locally, so they ran).

**M1** `app/achl/bridge-client.ts`: `this.sock` now assigned at `auth_ok`, not `secureConnect`, so a write in the pre-auth window throws "bridge not connected" and rejects instead of hanging. Test: `tests/achl/bridge-client-hostile.test.ts` "request written after secureConnect but before auth_ok on a failing reconnect settles" (RED: "hung"; GREEN: "rejected").

Commands: `npx vitest run` → 13 files / 227 pass; `npm run typecheck` clean; `py -3.12 -m unittest discover -s sample-code/deploy -p test_achl_bridge.py` → 14 OK (1 skipped: symlinks on Windows). Docker: rebuilt `agent-sample-achl:local`; `python3 /opt/achl/achl-bridge.py --self-test` → `ok`, exit 0.
