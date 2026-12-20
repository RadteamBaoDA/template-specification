# Task 7 — fix round 1 findings (review base 3d6f2c8, head 44bc4c4)

Spec: SPEC-ACHLSVC-001 §7.2 (design.md:432 "A scan problem never changes the check verdict. A run can be `verified` and still `secret_blocked` for download."), AR-1, D-5 (no network).

## Important
I-1 `app/achl/checker.ts:42` + `tests/achl/checker.test.ts:130-132`: `scan_failed` turns the verdict into `unavailable`/CHECK_UNAVAILABLE — contradicts §7.2. Fix: `evaluate` ignores `scan` entirely; invert the test to assert the verdict is unchanged by any scan status.

I-2 (+ automated security HIGH) verdict forgery. `checker.ts:22` `parseCheckerStdout` takes the LAST stdout line; `code.tests` (node --test on snapshot code) and `web.action` run untrusted snapshot code at the same uid as run-checks.mjs and can write/forge stdout via /proc/<ppid>/fd/1, or kill the runner and print one forged line. RULING (privilege separation, checks.mjs stays pinned/unmodified):
  - Run `node /opt/checker/run-checks.mjs` as root (uid 0) in the checker sandbox. It reads input.json, extracts the tar, and runs the scan FIRST (before any untrusted code executes).
  - Then it spawns a small runner (`/opt/checker/checks-runner.mjs`, new file, imports checks.mjs and calls runPublicChecks) with `{uid: 1000, gid: 1000, detached: true}` (own process group), stdin ignored, stdout piped. `/check/input.json`, the tar, and run-checks.mjs's own files must not be writable by uid 1000; `/check/out` is chowned to 1000 so checks can run there.
  - Accept the runner's result only if: runner exited with code 0 (not by signal) AND its stdout contains exactly one non-empty line that parses as the expected schema. Otherwise → all required checks `unavailable` (never pass).
  - After the runner exits (or on the 120 s budget), kill its whole process group and every remaining uid-1000 process (e.g. `process.kill(-pgid, "SIGKILL")` then a sweep) before printing.
  - run-checks.mjs (root) prints exactly one JSON line; `parseCheckerStdout` on the host requires exactly one non-empty stdout line (more or fewer → throw → unavailable).
  - Record in the report the residual risk (same-uid ptrace of the runner if the sandbox runtime permits ptrace) — do not try to solve it.
  Tests: a hostile fixture whose test file spawns a detached grandchild that appends a forged passing JSON line → verdict is not pass; a runner killed by signal → unavailable; two stdout lines → throw. Local fake sandbox tests may skip the uid drop when not running as root (Windows/non-root host) but must still exercise the one-line/exit-code rules.

I-3 `checker.ts:3-4,8,21-32` AR-1 not enforced: `parseCheckerStdout` returns `results[].detail` (output-derived text) to the BE. Fix: strip at the trust boundary — keep only `checkId`, `verdict` (validated enum pass|fail|unavailable) and `errorCode`. Narrow the `scan` type to Task 9's ScanResult shape {status enum; files[{path; status; findings[{type; count; ranges; lang}]}]; versions}; add a doc comment that scan data is user-facing only (never outbox, logs, buckets or learner).

SEC-MED (automated security MEDIUM) `app/sandbox.ts` createCheckerSandbox: no explicit network isolation. Fix: create the checker sandbox with an explicit deny-all network policy if the OpenSandbox SDK 1.3.1 supports it (check the SDK types in node_modules), and run the same egress/management probe the agent sandboxes use (`PROBE_SCRIPT`, sandbox.ts:355-360) before running checks; fail closed (throw → unavailable) if any target is reachable. Test with the fake SDK: probe success path and probe-reachable → throws.

## Promoted minors (RULING: cheap, correctness/fail-closed)
M-1 `Dockerfile.checker:21-24`: add `ENV PATH=/opt/checker/venv/bin:$PATH`; run-checks.mjs default scan interpreter becomes plain `python3` (matches ruling) and Task 9's in-image unittest uses the venv.
M-2 `run-checks.mjs:89`: a scan JSON whose `status` is outside clean|pii_warn|secret_blocked|scan_failed (or not an object) → `{status:"scan_failed"}`.
M-3 `checker.ts:61`: `evaluate(output, [])` → unavailable, never pass.
M-4 `checker.ts:40`: dedupe `requiredChecks`; if checker output has duplicate entries for a checkId, treat that check as unavailable.
M-6 Add a success-path lifecycle test with the fake SDK: files written, run command, uid (root for run-checks), no `envs`/proxy env, sandbox killed; and the 120 s abort path. Add hostile-tar cases for GNU `L` long name, pax `path=../x`, and ustar prefix traversal.
