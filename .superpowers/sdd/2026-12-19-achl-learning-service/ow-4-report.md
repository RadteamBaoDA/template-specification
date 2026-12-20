# OW4 report — live e2e, checker isolation, runnable live loop (branch achl/ow4, worktree .worktrees/achl-ow4)

Status: DONE_WITH_CONCERNS. Commits: 5d8deb4 (checker isolation + checker-live script), 724b5ee (live loop --local, live fixes, docs).

## Docker footprint (all mine, all removed)
Compose project `achl-ow4` (`-p achl-ow4`): containers opensandbox-server, sandbox-network, sandbox-firewall, e2e-run-*, app, learner, scripted-provider; volumes achl-ow4_{opensandbox-state,app-data,learner-data}; network agent-sample-sandbox (fixed name). Removed with `down -v`, then `--profile fw-off run --rm sandbox-firewall-off`. Images I built (new tags only): agent-sample-app:ow4, agent-sample-checker:ow4, agent-sample-achl:ow4. No existing tag overwritten, no prune.
Note: other, non-mine stacks (`deploy-*`, `rustquality-*`, bench containers) were running at times on the same fixed ports/network; I waited for `deploy-*` to finish before starting. My stack was the only one when each step ran.

## 1. Default e2e (test doubles) — PASS
- `npm run e2e`: 10 passed, 1 skipped (verified-run test skipped without E2E_ACHL_SCRIPTED).
- `E2E_ACHL_SCRIPTED=1 npm run e2e`: 10 passed, 1 skipped (achl.spec verified-run test runs, ACHL-off test skipped). Together all 11 tests run.

## 2. Live sandbox e2e — PASS
`docker compose -p achl-ow4 --profile e2e run --rm e2e` (two runs): preflight ok (opensandbox, docker, image, openssl, env), `10 passed, 1 skipped`, launcher evidence: 0 remaining sandboxes. Needed: `APP_IMAGE` override in compose (so a worktree image can be used without touching `agent-sample-app:local`) and an image build from the worktree.

## 3. Owner point 7 — execd reachable: YES; mitigated; fail-closed probe kept
Live positive control (`scripts/checker-live.ts`, 3 consecutive runs):
```
PASS A. execd reachable from uid 1000 without the mitigation (positive control): exit=4 reachable:127.0.0.1:44772
PASS B. execd blocked from uid 1000 in the empty netns (control listener ok): exit=0 blocked
PASS C. createCheckerSandbox (isolation) returns a trusted checker result: {"results":[{"checkId":"prof.artifacts","verdict":"pass","errorCode":null}],"limitations":[],"scan":"clean"}
```
Capabilities in the checker sandbox: CapEff 0xeb (CHOWN, DAC_OVERRIDE, FOWNER, KILL, SETGID, SETUID). `unshare -n` as root: not permitted; iptables: not installed and no NET_ADMIN. Server only grants SYS_ADMIN (+ seccomp/apparmor unconfined) via the creation extension `bootstrap.execd.isolation`. With it, `unshare -n` works as root, but a root-owned netns has no way to bring lo up (needs NET_ADMIN in the owning userns), so I used a user+network namespace as uid 1000: `setpriv --reuid=1000 --regid=1000 --clear-groups unshare -Urn -- sh /opt/checker/netns-exec.sh <cmd>` (netns-exec.sh brings lo up via python ioctl, then `setpriv --no-new-privs --bounding-set=-all --inh-caps=-all`). Verified in docker: no caps, lo works. Node 22 cannot resolve a main script inside that userns (MODULE_NOT_FOUND) so the runner is started with `node -e 'import(<file url>)'`.
Code: `app/sandbox.ts` (create extension, `isolation` flag, probe through NETNS_PREFIX, `--netns` arg), `deploy/checker/run-checks.mjs`, `deploy/checker/netns-exec.sh`, settings `ACHL_CHECKER_ISOLATION` (default on), `ACHL_CHECKER_NETWORK_POLICY=off`. Second live finding: the server rejects `networkPolicy` on a docker user-defined network (`SANDBOX::INVALID_PARAMETER`), so the checker could not be created at all before; now configurable. Tests: checker.test.ts 58 pass (+2: isolation path, reachable execd still fails closed).
Trade-off (documented): checker container runs unconfined seccomp/apparmor; its root only runs run-checks, untrusted code is uid 1000 with no caps and no_new_privs.
Not verified: execd on non-loopback interfaces of the checker; SDK secureAccess (k8s only). A B2 check (cap bits of the wrapped process through the SDK) was dropped: `cat /proc/self/status` through execd gave exit 1/127 for reasons I did not chase; caps were verified directly in docker instead.

## 4. Owner point 8 — `achl:live --local` — steps 1-6, 8, 9 PASS; step 7 not run
Stack: opensandbox-server + app (ACHL_ENABLED=1, local profile) + learner (compose `learn`, image achl-learner:local) + scripted-provider (compose profile `local`, new). Command: `docker compose --profile app exec -T app npx tsx scripts/achl-live-loop.ts --local`.
```
SEED provider 5f8b6586-... -> http://127.0.0.1:8799/v1
SEED route qualified, priced 3/15 USD per Mtok
SEED editor role assigned
SEED learning budget 1 USD
PASS 1 one run per family reaches a receipt: 5 families
PASS 2 OFFICE_COVERAGE trigger seeded under the local profile: 10/3/5% thresholds met
PASS 3 a study is leased: study leased
PASS 4 the cheap arm produces an R0 or R1 release: R1 release created
PASS 5 the canary starts automatically: candidate deployed at the first stage
PASS 6 a forced rollback: canary_reverted
PASS 8 the audit shows every step: lease, decision, canary and rollback audited
PASS 9 every model request maps to a providers row: 91 metered charges, all on registered providers
```
Step 7 only runs on a step-4 failure, so the editor path was NOT exercised. Study spend 0.1443 USD of 1. Receipts at the end: verified OK 14, incomplete OFFICE_COVERAGE 13 (baseline rollouts), incomplete CHECK_UNAVAILABLE 4 (non-office families: the scripted solver only handles office). Step 1 therefore proves a receipt exists per family, not that every family's checks pass.
Without `--local` and without Q-1 settings it still exits 2 `BLOCKED on Q-1` (test). N-9b: an unpriced sole qualified route is now reported as blocked (test). 3 new live-loop tests.
Live defects found and fixed (each blocked every verified run; unit tests with fakes could not see them):
1. `Dockerfile.achl` ended `USER agent`, so execd ran as uid 1000: `createDirectories /achl` → "permission denied". Now `USER root` (agent still runs as uid 1000 via commands.run). Built as agent-sample-achl:ow4.
2. `app/main.ts` gave the one-shot runner the plain-agent sandbox client (AGENT_SANDBOX_IMAGE, no /opt/achl bridge); it now uses ACHL_SANDBOX_IMAGE.
3. The first scripted-provider crash (JSON parse of a "File not found" tool result) showed fixture rollouts mount inputs at /workspace/<name> while user runs use /workspace/in/<name>; the solver double tries both.
Scripted provider (`tests/scripted-provider.ts`, `scripts/scripted-provider-serve.ts`): deterministic office solver (read source-sheets.json → write workbook.json; claims the derived Summary tab unless the system prompt contains the reconcile skill text), so baseline fails OFFICE_COVERAGE and the single_workflow arm (swap to approved alternate skill) cures it. 2 new tests. No editor/judge scripting: plain default scenario only (not needed by the cheap arm).
Other findings: `CAPACITY` hides the underlying provisioning error (made debugging hard; not changed, out of scope). A time-bomb test (`rollout` "isolation violation fences immediately", fixed NOW 2026-12-20T00:00Z + 1 h vs real clock) failed on the run date; fixed to use `Date.now()`.

## 5. N-9a counts (docs/achl-ac-map.md updated, plus live results and the execd finding)
- `npx vitest run`: 35 files, 685 tests pass. `npx tsc --noEmit`: clean.
- learner (`PYTHONPATH="learner;harness2" python -m pytest learner/tests -q --ignore=learner/tests/test_h2_demo.py`): 81 passed, 13 subtests.
- web `npx vitest run`: 3 files, 30 tests pass.

## Concerns
- Step 7 (editor R2) and the editor/judge model paths are not exercised live; the scripted provider has no editor/judge behaviour.
- Non-office families' checks end CHECK_UNAVAILABLE/failed with the scripted solver (receipts exist).
- Checker sandbox runs seccomp/apparmor-unconfined (needed for the userns); documented trade-off. Sandbox firewall/`networkPolicy=off` relies on host firewall for egress.
- Concurrent docker use by other stacks on the same fixed network/ports/8080 is possible in this environment; I ran only after theirs ended.
- I did not touch rust-lightweight-agent; existing agent-sample-rust:local already contains the ACHL flags.

## Fix round 1 (Ruling OW4 r1)

Merged `feat/achl-learning-service` first (conflict only in `achl-live-loop.ts` `main()`: kept feat's priced-routes check + `--local`; N-9b regex now `a priced provider with a qualified route`). No docker, no e2e, no live run.

| Finding | Status |
|---|---|
| I-1 nested userns | `netns-exec.sh` writes `0` to `/proc/sys/user/max_user_namespaces` after lo-up and before the cap drop, `|| exit 1`. Comments (sandbox.ts, README, ac-map) now say the extension drops seccomp/apparmor AND adds SYS_ADMIN. **Live proof pending (owner).** |
| I-2 sys.path hijack | wrapper: `cd /`, `/usr/bin/python3 -I -S -c`, `exec /usr/bin/setpriv`; argv uses `/usr/bin/setpriv`, `/usr/bin/unshare`, `/bin/sh`. Landed together with I-1. |
| I-3 scan | `runScan(outDir, netns)`: with `--netns` the scan runs via `scanCommand` = `netnsPrefix(1001)` + python (no uid option). |
| I-4 probe | isolation also runs the unwrapped probe as uid 1000 against egress targets (not execd); non-zero fails closed (`container egress probe failed`). |
| I-5 `--local` | `seedLocal` GETs routes/budget first and refuses (zero writes) on another qualified route or a different budget; `main` refuses if the editor role is on another provider; `buildSteps(..., only)` pins to the seeded provider. README stop = `down -v`. |
| I-6 root execd | `Dockerfile.achl` back to `USER agent`, `/achl` created at build (`install -d -o agent`); provisioning writes `/achl` as owner agent (dirs 755, files 444). Residual (agent can alter `/achl` in its own run) documented in README + Dockerfile as owner open point. |
| M-1 | `tests/achl/oneshot-image.test.ts` (one-shot client built with `achlImage`). |
| M-2 | isolation default true everywhere (`?? true` in sandbox.ts, main.ts, checker-live.ts); `config.test.ts` covers both flags. |
| M-3 | `as never` replaced by `Parameters<typeof Sandbox.create>[0] & { extensions? }` (sandbox.ts, checker-live.ts). |
| M-4 | scripted provider logs length only. |
| M-5, M-6 | ac-map rows/header corrected; counts updated. |
| M-7 | `netnsPrefix(uid)` exported from run-checks.mjs; test pins `NETNS_PREFIX` (sandbox.ts) equal to it. |
| Spec gap step 7 | parked → owner's real-model e2e via OW7 (no change). |

Tests added/changed: checker.test.ts (+I-4, I-1/I-2 wrapper-order + argv sync, I-3 scan argv), sandbox.test.ts (agent-owned /achl), live-loop.test.ts (+I-5, N-9b wording/providers row), config.test.ts (+M-2), oneshot-image.test.ts (new). Commands: `cd sample-code && npx vitest run` → 36 files, 719 tests pass; `npx tsc --noEmit` clean.

### Owner-run proofs (from `sample-code/`, inside the compose e2e namespace, on rebuilt `agent-sample-checker` (node:24) and `agent-sample-achl` images)
1. `docker compose --profile e2e run --rm --entrypoint npx e2e tsx scripts/checker-live.ts` — expected: `PASS A` (exit=4 reachable:127.0.0.1:44772), `PASS B` (exit=0 blocked), `PASS D0` (nested_ok outside wrapper), `PASS D1` (`unshare -U` fails inside the wrapper), `PASS D2` (planted socket.py not imported, `ran` printed), `PASS C` (trusted result, scan not scan_failed). **Risk:** if D1/B/C all fail with the wrapper exiting 1, the `max_user_namespaces` write is not permitted (e.g. `/proc/sys` read-only in the container) — then the fail-closed result is "every check unavailable"; fallback needs a seccomp helper (owner open point), do not unconfine further.
2. I-4: with `ACHL_CHECKER_NETWORK_POLICY=off` and the sandbox-firewall stopped, a checker run must fail with `container egress probe failed: reachable:<target>`.
3. Peer reach of a checker's execd from another sandbox on `br-agent-sample` (`<checker-ip>:44772` must be blocked) — review's cannot-verify item; not covered by a script.
4. I-6: `docker compose --profile app up` + `npm run e2e -- --live-sandbox` with `E2E_ACHL_SCRIPTED=1`: provisioning must work with execd as `agent` (`createDirectories /achl` on the build-time dir; if it errors "exists", the SDK mkdir is not idempotent — then drop `/achl` from `dirs` when it is the root).
5. `docker compose ... exec -T app npx tsx scripts/achl-live-loop.ts --local` after `down -v`; a second run on the same stack must be idempotent; with a real qualified route present it must exit 1 `FAIL 0 seed --local`.

## Fix round 2

- **N-1**: `deploy/checker/netns-exec.sh` no longer writes `/proc/sys/user/max_user_namespaces`. The pre-drop `python3 -I -S` step (now a heredoc, stdlib ctypes only) also installs a seccomp filter: `prctl(PR_SET_NO_NEW_PRIVS)` then `PR_SET_SECCOMP/FILTER`. It checks `seccomp_data.arch`: x86_64 and aarch64 have their own syscall numbers, and any other arch is KILLed in the filter. The python step itself exits 1 before installing if `uname -m` is neither. EPERM for unshare/setns/mount/pivot_root/umount2/open_tree/move_mount/fsopen/fsmount and for clone with CLONE_NEWUSER (args[0]); ENOSYS for clone3 (glibc falls back to clone); everything else allowed. No new capability, no further unconfining. Nothing in the checker needs userns or clone3 without fallback (no chromium/puppeteer in Dockerfile.checker or the checks; python3 from apt includes _ctypes).
- **N-2**: checker-live D1 prints `inside` first and requires it. Added D3 (node worker thread) and D3b (python thread) probes inside the wrapper. Header, README and ac-map wording updated; a wrapper that merely exits 1 now shows FAIL.
- **N-3**: stale "root-owned /achl" comments fixed (sandbox.ts, achl-bridge.py).
- **m-2**: seedLocal refuses on any `live-qualified|mocked|mocked_ok` route of another provider, and identifies the double by name AND baseUrl.
- **m-3**: tests for the `main --local` editor-role refusal (exit 1, no fetch), the `buildSteps` `only` pin (`pricedRoutes` now exported), and the `runScan` wiring (extracted pure `scanSpawn` in run-checks.mjs; uid/gid stripped only when wrapped). The seccomp static test pins: no non-comment `max_user_namespaces`, no_new_privs before the filter, both AUDIT_ARCH values, CLONE_NEWUSER mask, ENOSYS, unknown arch killed, fail-closed arch guard, seccomp install before `exec setpriv`.
- Not done: the BPF-building code was not executed. There is no python on this Windows host, and the filter's behaviour is owner proof D1/D3/D3b. `bash -n` is clean.
- Owner: run `checker-live.ts` first; D1 (with `inside`), D3 and D3b are the proofs.
- Verification: `npx tsc --noEmit -p .` clean; `npx vitest run` 36 files / 723 tests pass.

## Fix round 3

`sample-code/deploy/checker/netns-exec.sh` rewritten: program held in `PY=$(cat <<'PY' ...)` and run as `exec /usr/bin/python3 -I -S -c "$PY" "$@"`, so python itself installs the filter and `os.execv`s `/usr/bin/setpriv` (filter inherited; stdin untouched). Order: argv non-empty → lo up → arch check → NNP → filter → self-check `libc.unshare(0x10000000)` must be -1 → execv. Added x86_64 x32 guard (`JGE 0x40000000 → eperm`), denied fsconfig 431/fspick 433/mount_setattr 442/open_tree_attr 467, prctl argtypes + `addressof(fprog)` with fprog/buf kept alive. Static test in `tests/achl/checker.test.ts` re-pinned. `scripts/checker-live.ts` D1/D3/D3b already cover nested/thread probes; unchanged.

Docker smoke (raw):
```
thread ok
thread_rc=0
unshare: unshare failed: Operation not permitted
nested_rc=1
mount: /tmp: permission denied.
mount_rc=32
worker 0
node_rc=0
hi
stdin_rc=0
lo ok
CapEff:	0000000000000000
NoNewPrivs:	1
Seccomp:	2
```
tsc clean. vitest: plain `vitest run` errors "failed to find the current suite" (environmental, also on single files); `--pool=vmThreads` run: 36 files / 723 tests pass.
