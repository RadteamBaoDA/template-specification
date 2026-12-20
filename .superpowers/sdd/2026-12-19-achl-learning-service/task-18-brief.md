### Task 18: Compose wiring, sweep and traffic jobs, live loop and acceptance map

**Files:**
- Create: `scripts/achl-sweep.ts`, `scripts/achl-traffic.ts`, `scripts/achl-live-loop.ts`, `docs/achl-ac-map.md`, `tests/achl/privacy.test.ts`
- Modify: `deploy/docker-compose.yml`, `.env.example`, `README.md`, `package.json` (scripts `achl:sweep`, `achl:traffic`, `achl:live`)

**Interfaces:**
- Compose:
  - Service `learner` (profile `learn`): build `../learner`, `network_mode: host`, volume `learner-data:/data`, env `AGENT_LEARNER_URL=http://127.0.0.1:${AGENT_LEARNER_PORT}`, `AGENT_LEARNER_TOKEN` and `ACHL_THRESHOLD_PROFILE`. No app data volume, no docker socket, no provider keys.
  - Build targets `agent-achl` and `checker` (profile `build`).
  - The `app` service gets env `ACHL_ENABLED`, `AGENT_LEARNER_PORT`, `AGENT_LEARNER_TOKEN`, `ACHL_THRESHOLD_PROFILE`, `ACHL_SANDBOX_IMAGE` and `ACHL_CHECKER_IMAGE`.
- `achl-sweep.ts`: runs the stable release on every approved dev fixture through `OneShot.runFixture` with `origin=sweep`, on the learning slot.
- `achl-traffic.ts`: posts fixture tasks through `POST /api/achl/runs` with `origin=synthetic_traffic`, labelled in admin.
- `achl-live-loop.ts`: the live gate of [D] §12. It prints a pass/fail line per step and exits non-zero on the first failure. The steps:
  1. One run per family reaches a receipt.
  2. A seeded `OFFICE_COVERAGE` trigger under the `local` profile.
  3. A study is leased.
  4. The cheap arm produces an R1 release.
  5. The canary starts automatically.
  6. A forced rollback.
  7. If the cheap arm fails, an editor R2 candidate waits in review.
  8. The audit shows every step.
  9. The proxy log maps every model request to a `providers` row.

- [ ] **Step 1: Write the failing test** `tests/achl/privacy.test.ts` (AC-06).
  - Setup: run a scripted user run in which the marker `ZZ-PRIVATE-7781` appears in the prompt, an upload name, upload content, tool output and an error string. Then drain the projector, run triggers, and run one scripted study through the internal API with a fake learner.
  - Assert: the marker is absent from every `achl_*` table except `achl_file` (the user's own file row) and `sessions/events` (the user's own transcript). It is also absent from the outbox, gaps, buckets, feedback counters, the internal API responses and captured log lines.
- [ ] **Step 2: Run** `npx vitest run tests/achl/privacy.test.ts`. Expected: FAIL until wired, then PASS after Steps 3–4.
- [ ] **Step 3: Implement** the compose changes, the scripts and the `.env.example` keys. In the README, cover:
  - building the images (`scripts/build-image.sh --achl`, the checker build);
  - enabling ACHL;
  - setting the editor role and budget (Q-1);
  - the threshold profiles;
  - the emergency switch;
  - the measured scan precision and recall from Task 9;
  - the statement that every release is `internal_only` and no official score is claimed.
- [ ] **Step 4: Write `docs/achl-ac-map.md`.**
  - List every [A] AC-01..28 with the test that proves it, or "out of scope for the sample" plus the reason. For example, official L3 coverage maps to D-8.
  - Keep the results of the five Rust suites and `achl_lifecycle` from Task 15.
  - Keep mocked, local-profile and internal-only evidence in separate columns.
- [ ] **Step 5: Verify.**

  ```powershell
  npm.cmd run typecheck; npx vitest run; npm.cmd --prefix web test; npm.cmd run e2e
  py -3.12 -m unittest deploy/test_achl_bridge.py deploy/checker/test_scan.py
  docker compose -f deploy/docker-compose.yml --profile learn run --rm learner python -m pytest -q /app/tests
  ```

  Expected: all green. The live loop `npm.cmd run achl:live` needs OpenSandbox, a configured provider, an editor role and a budget (Q-1). Run it only when those are set, and record its output in `docs/achl-ac-map.md`. Until then, mark it blocked on Q-1 and do not claim it passed.
- [ ] **Step 6: Commit** `feat(achl): compose wiring, sweep and traffic jobs, AC map`.
