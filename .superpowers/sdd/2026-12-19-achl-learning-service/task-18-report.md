# Task 18 report: compose wiring, sweep and traffic jobs, live loop, acceptance map

Branch `achl/t18` (worktree `.worktrees/achl-t18`), base `4532db2`, one commit `4433e9b`. Not merged, not pushed.
Status: **DONE_WITH_CONCERNS** (live loop blocked on Q-1, known agent.test.ts failure, see Concerns).

## Carried notes

1. **Boot wiring** (`app/main.ts`). `startProjector(achlDb)` (5 s) and an hourly `enforceRetention` (also once at boot) start inside the `achlDb && envEnabled` block, so `ACHL_ENABLED=0` starts neither. The retention sweep also skips while `settings.achlEnabled` is false (runtime emergency switch, persisted or admin-set). Both stop in `close()`. `wireGrantUsage` untouched. `startServers` now also returns `achl: { db, oneshot } | null` for the sweep script. Test `boot-jobs.test.ts` (intervals 5000 and `RETENTION_MS` exist when on, absent when off, cleared on close). Written after the wiring, not test-first.
2. **Sweep origin** (P-2). `app/achl/sweep.ts` `runSweep` runs each family's stable release over its approved dev fixtures through `OneShot.runFixture({origin: "sweep"})` on the learning slot. Triggers already count `origin <> 'eval'`, so `sweep` counts and study rollouts (`eval`) do not. `sweep.test.ts` verifies the buckets (`eval` 1, `sweep` 1) and the trigger predicate. `scripts/achl-sweep.ts` starts its own stack (the proxy must be reachable by the sandboxes), so the app must be stopped first. Deviation recorded in the ac-map.
   Traffic: `POST /api/achl/runs` now accepts `origin: "synthetic_traffic"` (any other value is `422 invalid_origin`), passed through `UserRunInput` to the assignment. Admin `GET /cells` gains `runsByOrigin`; the admin UI shows a "synthetic traffic: N runs" badge. Tests in `routes.test.ts` and `rollout.test.ts`.
3. **Learner cheap arm** (`study_arms.run_arm`). `single_workflow` swaps the parent's skill for the family's other approved skill (keeps the catalog id so the BE sees an approved ref, via `adapter.parent_map`); `visible_vs_deferred` keeps active only the tools that appear in the failing baseline trajectories and defers the rest (a retry defers half). `repair_arm` and `recursive_k1` return None (they bill `K2_CHARGES`; `charges_for(arm)` consumes the constant). The retry loop runs `MAX_EDIT_RETRIES + 1` attempts. Resolved means every reproduced dev fixture passes with the candidate tree. No budget returns None. `study_arms.run(input)` is unchanged and the module still imports without harness2 (contract tests green).
   BE lease reply (`internal-api.ts`): `alternateItems` (approved catalog skills of the family not in the parent) and `parentRelease.tools {active, deferred}`. **Deviation:** `alternateItems` carries `{id, kind, sha256, text}`, not only ids and digests, because the learner has to write the skill file; the text is approved catalog content, the same class as `parentRelease.items`. Test in `internal-api.test.ts`.
4. **Lease heartbeat**: not implemented, by analysis. The BE lease is 30 minutes, and every request on a live study (rollout, editor session, evaluation, candidate, patch) extends it (`touch` in `liveStudy`, again after a rollout). The worker is sequential and `run_domain` is made of such requests. The only gap is a request waiting more than 30 minutes for the slot, bounded by `QUEUE_CAP = 2`.
5. **M-8**: `downloadState` returns `"download"` for `secret_blocked` and `scan_failed` (the backend answers `403 scan_blocked` unless an admin released the file; the card shows the refusal). `pending` stays disabled. Test in `web/src/achl.test.ts`.
6. **README** section 11: images (`build-image.sh --achl`, checker build, learner build), enabling, editor role and budget (Q-1) with the admin PUT routes, threshold profiles, emergency switch, `internal_only` and no official score, scan precision and recall from `task-9-report.md` (PII recall 200/200 per rule and language, precision 1.0000 on 600 hard negatives, secret recall 160/160, entropy grid), checksum ceilings (epoch-ms about 9.8 % `credit_card`, 12-digit IDs about 10.2 % `jp_my_number`), hex hashes blocked, `include_usage` may 400 on strict providers.
7. **Live verification**: unavailable. `docker ps` empty, nothing answers on `127.0.0.1:8080`, no database or provider row. `scripts/achl-live-loop.ts` is written and typechecks (`npm run achl:live`; a `runSteps` test covers stop-at-first-failure and the step-7 fallback). With preconditions missing it prints `BLOCKED on Q-1: missing ...` and exits 2. The ac-map marks the live loop, the execd-loopback probe and the T7 live items (writeFiles owner, commands.run uid/gid, logs.stdout newline join at `sandbox.ts:120`) as blocked, never passed.
8. **Environment**: `agent.test.ts` deadline test fails in the full suite (known, untouched). Rust cargo tests not run (3beae1f compile break). `test_h2_demo.py` ran in the container (41 passed).

Also: compose gained `learner` (profile `learn`, host network, `learner-data:/data`, no socket or keys), `agent-achl` and `checker` (profile `build`), and the ACHL env on `app`. The worker read `ACHL_BE_URL` and `ACHL_LEARNER_TOKEN` but the brief names `AGENT_LEARNER_URL`/`AGENT_LEARNER_TOKEN`, so `be_from_env` prefers the compose names (old names still work) and the default root is `/data` (Dockerfile creates it owned by uid 1001). `.env.example` has the ACHL keys. The brief's learner command `... run --rm learner python -m pytest` does not work as written (the image entrypoint is the worker); `--entrypoint python` is needed and is in the README.

## TDD evidence

- `privacy.test.ts` (AC-06): the BE already satisfied the property, so it passed at once; there was nothing to wire. To show it is not vacuous I injected the marker into `achl_audit` and the test failed with `achl_audit: expected ... not to contain 'ZZ-PRIVATE-7781'`, then reverted the injection and it passed.
- M-8: the changed `downloadState` test failed (`expected 'disabled' to be 'download'`), then passed after the fix.
- `test_study_arms.py`: 5 failed with `AttributeError: module 'achl_learner.study_arms' has no attribute 'run_arm'`, then 35 learner tests passed after the implementation.
- The lease-reply test, traffic-origin test, sweep test and boot test were written next to the code.

## Step 5 results

| Command | Result |
|---|---|
| `npm run typecheck` | pass |
| `npx vitest run` | 31/32 files, 663/664 tests pass; the one failure is the known `tests/agent.test.ts` "denies an unanswered request at the deadline..." (no other intermittent failure) |
| `npm --prefix web test` | 3 files, 30 tests pass |
| `npm run e2e` | 10 passed, 1 skipped (`achl.spec.ts` verified-run test is skipped in default mode) |
| `python -m unittest deploy/test_achl_bridge.py deploy/checker/test_scan.py` | 37 OK, 18 skipped (checker venv packages absent on host Python; `py -3.12` replaced by `python`) |
| `docker compose --profile learn run --rm --entrypoint python learner -m pytest -q /app/tests` (image rebuilt with `docker compose --profile learn build learner`, `HARNESS2_DIR` set to the main checkout clone, placeholder `OPEN_SANDBOX_API_KEY`) | 41 passed |
| `npm run achl:live` | BLOCKED on Q-1, exit 2 (not a pass) |
| `docker compose ... config` | valid when `OPEN_SANDBOX_API_KEY` and `AGENT_LEARNER_TOKEN` are set |

## Files changed

New: `app/achl/sweep.ts`, `scripts/achl-sweep.ts`, `scripts/achl-traffic.ts`, `scripts/achl-lib.ts`, `scripts/achl-live-loop.ts`, `tests/achl/{privacy,boot-jobs,sweep,live-loop}.test.ts`, `learner/tests/test_study_arms.py`.
Modified: `app/main.ts`, `app/achl/{internal-api,oneshot,routes,admin}.ts`, `learner/achl_learner/{study_arms,adapter,worker}.py`, `learner/Dockerfile`, `learner/tests/{fake_be,fixtures_study,test_worker}.py`, `tests/achl/{internal-api,routes,rollout}.test.ts`, `web/src/{VerifiedRun.tsx,Admin.tsx,api.ts,achl.test.ts}`, `deploy/docker-compose.yml`, `.env.example`, `README.md`, `package.json`, `docs/achl-ac-map.md` (extended; Rust counts and caveat kept).

## Self-review

- AR-1: the lease reply adds only approved catalog text, ids, digests and fixed tool names. The traffic origin enum is fixed.
- The sweep and live loop are operator tools; the live loop writes only synthetic bucket rows (`origin synthetic_traffic`, `ON CONFLICT DO NOTHING`).
- The ac-map separates mocked, local-profile and internal-only columns; local-profile and live columns hold no passes.

## Concerns

1. **Live gate not run** (Q-1): OpenSandbox, provider, editor role, budget absent. Step 9 ("proxy log") has no per-request log to read in the code; the script checks sessions and metered charges against `providers` instead. The design wording may need a decision.
2. `alternateItems` includes text (see note 3); the owner may prefer a catalog fetch endpoint instead.
3. `achl:sweep` needs the app stopped (it owns its proxy). An admin-triggered sweep would avoid that but adds API surface.
4. AC-18 second event and AC-08 second partition are partial or out of scope (noted in the ac-map). AC-03/09/10 rest on the Rust contract suites; `achl_lifecycle` still comes from the `3beae1f~1` archive.
5. e2e `achl.spec.ts` verified-run test is skipped in default mode, so the chat UX gate is partial.
6. The `learner` compose build needs `HARNESS2_DIR` in worktrees (default `../../harness2` exists only in the main checkout).

## Round 1 (fix commit `fix(achl): wiring and privacy review round 1`)

Step 0: merged `feat/achl-learning-service` into `achl/t18` (clean, only `tests/agent.test.ts`).

| Finding | Change | Evidence |
|---|---|---|
| I-1 | `deploy/docker-compose.yml` learner token is `${AGENT_LEARNER_TOKEN:-}` | Docker 29.10.1 available. With `OPEN_SANDBOX_API_KEY=x` and an empty `AGENT_LEARNER_TOKEN`: `--profile e2e config` rc=0 and `--profile app config` rc=0 (the review saw rc=1 before) |
| I-2 | Smaller option: `scripts/achl-sweep.ts` probes `127.0.0.1` on the mgmt and proxy ports before `startServers` and exits 1 (`app_running`); `main(argv, env)` now takes an env. README rewritten: traffic runs with the app up, the sweep with the app stopped (`docker compose stop app`, then `docker compose run --rm app npm run achl:sweep`) | New `tests/achl/sweep-script.test.ts`: RED (main ignored env, loadSettings threw), GREEN after the guard; it also asserts the DB file is never created. Not done: the in-app scheduled/admin sweep job (too large; owner decision) |
| I-3 | `privacy.test.ts` rewritten: marker runs on `workbuddy_office` (assignment cell asserted equal to the studied cell) with trigger volume on the same cell; `recordFeedback` on the marker run; one forced gap (backdated unprocessed outbox row, then `enforce`); `COUNT(*) > 0` guards for outbox, bucket (> the 2 hand-inserted), feedback, feedback_daily, gap, receipt; sha256 of upload and output bytes absent from every non-file table, replies and logs; `dataDir` outside `files/` (sqlite excluded, non-empty asserted) carries neither marker nor hashes, by content or by name | Mutation runs (temp copies, removed): hash planted in `achl_gap` fails; marker file planted in `catalog/` fails; dropping the feedback call fails the `achl_feedback_daily` guard; dropping the gap run fails. **No leak found** in any owning module |
| M-1 | live-loop step 4 accepts `risk_class IN ('R0','R1')` and prints the class; ac-map step 4 reworded | typecheck |
| M-2 | Not changed (owner decision per the review); ac-map keeps the "no per-request proxy log" note | n/a |
| M-3 | `internal-api` test "never offers an alternate that is revoked, pending, or whose blob is missing or corrupt" (re-lease after lapse) | passes; offered once, then `[]` for corrupt, missing, revoked, pending |
| M-4 | `routes` test: admin release turns 403 into 200 for `secret_blocked` and `scan_failed`, 404 for a clean file | passes |
| M-5 | ac-map: AC-06 row (catalog text noted, new privacy coverage), AC-15 `oneshot` -> `internal-api`, host pytest 71 recorded, counts updated; T15 counts and the 3beae1f caveat kept; live items still "blocked on Q-1" | doc |
| M-6 | `achl:live` returns BLOCKED (2) and `achl:traffic` returns 1 before `openAchlDb` when ACHL is off or the DB file is absent | new `live-loop.test.ts` case: exit 2 and no file created |
| M-7 | `learner/tests/fixtures_study.py` dead `parentRelease_tools` lines removed | pytest |

Not run as true RED: the M-3/M-4/M-6 tests exercise behaviour that already held or that I reasoned was broken before (M-6: `openAchlDb` creates the file); I did not revert the code to watch them fail.

Final counts: `npx vitest run` 33 files, 668 tests passed; `npm run typecheck` clean; `npm.cmd --prefix web test` 3 files, 30 passed; learner pytest 71 passed, 13 subtests (`test_h2_demo.py` excluded).
