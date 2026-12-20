### Task 7: Checker sandbox running the pinned checks

**Files:**
- Create: `deploy/Dockerfile.checker`, `deploy/checker/run-checks.mjs`, `app/achl/checker.ts`, `tests/achl/checker.test.ts`
- Modify: `app/sandbox.ts` (add `createCheckerSandbox`)

**Interfaces:**
- `deploy/checker/run-checks.mjs`.
  - Input file `/check/input.json`: `{template, requiredChecks, env: {rendererAvailable?, serviceAvailable?}}`. The snapshot tar is at `/check/snapshot.tar`.
  - It extracts the tar into `/check/out` with no links, then calls `runPublicChecks({template, snapshotDir: "/check/out", requiredCheckIds, env})` from `/opt/checker/checks.mjs`.
  - That file is copied at image build from `rust-lightweight-agent/benchmarks/achl/checks.mjs` and recorded with its sha256 in `/opt/checker/VERSION`.
  - It prints one JSON line: `{schema: 1, checksVersion, results, limitations, scan: ScanResult | null}`. `scan` comes from Task 9.
- `CheckerSandbox.run(input: {snapshotTar: Buffer; template; requiredChecks; env?}, signal): Promise<CheckerOutput>`.
  - It creates the sandbox with image `settings.checkerImage`, no grant, no proxy env and entrypoint `sleep infinity`, then writes the files, runs `node /opt/checker/run-checks.mjs`, and kills the sandbox in `finally`.
  - The total timeout is 120 s.
- `checker.ts`:
  - `evaluate(output: CheckerOutput, requiredChecks: string[]): {verdict: "pass"|"fail"|"unavailable"; code: string; failed: Array<{checkId; errorCode}>; findings: string[]}`.
  - `code` is `OK`, or the first failed mandatory check in `CHECK_CODES` order mapped to its code, or `CHECK_UNAVAILABLE`.
  - `findings` are `checkId: errorCode` strings only. These are the only text a repair prompt may carry.

- [ ] **Step 1: Write the failing tests** with a fake `CheckerSandbox` that runs `run-checks.mjs` locally on a temp dir:
  - `office counterexample → OFFICE_COVERAGE`.
  - `unavailable renderer → CHECK_UNAVAILABLE, never pass`.
  - `first failed in catalog order wins` (prof.artifacts before prof.totals).
  - `findings carry no detail text`.
- [ ] **Step 2: Run** `npx vitest run tests/achl/checker.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** `Dockerfile.checker` is `FROM node:22-bookworm-slim` + `python3` + `python3-venv`. The venv installs pinned `detect-secrets==1.5.0` and `firecrawl-anydoc==<pin at build, recorded>` for Task 9. The image has no network at run time; the firewall policy is shared with the agent sandboxes.
- [ ] **Step 4: Run** the tests. Expected: PASS. Then build the image: `docker build -f deploy/Dockerfile.checker -t agent-sample-checker:local --build-context achl=../rust-lightweight-agent/benchmarks/achl .`
- [ ] **Step 5: Commit** `feat(achl): disposable checker sandbox with pinned checks`.

