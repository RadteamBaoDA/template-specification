# Task 18 review: compose wiring, sweep/traffic/live-loop, privacy test, learner cheap arm, AC map

Reviewer: read-only. Branch `achl/t18`, range `4532db2..4433e9b` (34 files, +1173/−21).
Paths below are relative to `sample-code/`.

What I re-ran (not the full suites):
- `npx vitest run tests/achl/privacy.test.ts tests/achl/sweep.test.ts tests/achl/boot-jobs.test.ts tests/achl/live-loop.test.ts`: 4 files, 5 tests pass.
- `python -m pytest learner/tests -q --ignore=learner/tests/test_h2_demo.py` (host, PYTHONPATH learner;harness2): **71 passed**, 13 subtests. This includes the host-only `test_qualify.py` and the new `test_study_arms.py`.
- `docker compose -f deploy/docker-compose.yml --profile e2e config` with `OPEN_SANDBOX_API_KEY=x` and an empty `AGENT_LEARNER_TOKEN`: **fails**, `required variable AGENT_LEARNER_TOKEN is missing a value` (see I-1).

## Spec / brief compliance

| Requirement | | Note |
|---|---|---|
| Compose `learner`: profile `learn`, build `../learner`, `network_mode: host`, `learner-data:/data` | ✅ | `deploy/docker-compose.yml:184-203` |
| Learner: no app data volume, no docker socket, no provider keys | ✅ | Confirmed in the rendered config. Its only env is `AGENT_LEARNER_URL`, `AGENT_LEARNER_TOKEN`, `ACHL_THRESHOLD_PROFILE` and `ACHL_LEARNER_ROOT` |
| Learner env names exactly as the brief | ✅ | Adds `ACHL_LEARNER_ROOT=/data` (harmless) |
| Build targets `agent-achl`, `checker` (profile `build`) | ✅ | `Dockerfile.achl` and `Dockerfile.checker` exist; the context paths resolve |
| `app` gets the six ACHL env vars | ✅ | `:170-176` |
| Compose stays usable with ACHL off | ❌ | I-1: the `:?` on the learner token breaks every profile |
| `.env.example` keys | ✅ | But the empty `AGENT_LEARNER_TOKEN=` it ships trips I-1 |
| `package.json` `achl:sweep/traffic/live` | ✅ | |
| Boot: projector every 5 s | ✅ | `app/main.ts:218`; `boot-jobs.test.ts` |
| Boot: retention `enforce` scheduled (boot and hourly) | ✅ | `main.ts:219-230`. It also skips while the runtime switch is off |
| Boot: timers stopped on close | ✅ | `main.ts:265-267` |
| Boot: nothing starts when ACHL_ENABLED=0 | ✅ | It sits inside `achlDb && envEnabled`; tested |
| Boot: `wireGrantUsage` kept | ✅ | `main.ts:231` |
| Sweep writes origin `sweep`, on the learning slot, stable release × approved dev fixtures | ✅ | `app/achl/sweep.ts`. `runFixture` uses `acquire(learning_slot)` |
| Triggers count `sweep`; study rollouts stay `eval` | ✅ | `triggers.ts:71,77` (`origin <> 'eval'`), `internal-api.ts` rollouts `origin: "eval"`, `sweep.test.ts` |
| Spec deviation (design §5/§11 say `origin=eval`) noted in the ac-map | ✅ | "Spec deviations and rulings" P-2 |
| Sweep script safe to run | ❌ | I-2: it double-writes a live DB |
| Traffic: `POST /api/achl/runs` `origin=synthetic_traffic`, labelled in admin | ✅ | `routes.ts:121` enum check (422 otherwise); `runsByOrigin` plus an admin badge. The canary counts `user` and `synthetic_traffic` (`rollout.ts:117`) |
| `run_arm` consumes `MAX_EDIT_RETRIES` and `K2_CHARGES` | ✅ | `range(MAX_EDIT_RETRIES + 1)`; `charges_for()` returns `K2_CHARGES` for K2 arms, which then return `None`. Tested |
| `single_workflow` switches to the family's other approved workflow | ✅ | It removes the parent skill dirs and writes the alternate. `parent_map` keeps the catalog id, so the BE diff becomes `workflow_choice` + `approved_fragment` + `context_bounds`, which is R1 |
| `visible_vs_deferred` narrows the tools | ✅ | It writes `tool_guidance.md`; `convert._lists` parses it into the manifest, giving `visibility_reduction` = **R0** (see M-1) |
| Lease reply `alternateItems {id, kind, sha256, text}` | ✅ (deviation accepted) | See the adjudication below |
| Lease heartbeat skipped, claimed "every request extends the lease" | ✅ verified | `internal-api.ts:169-181`: `liveStudy()` calls `touch()` on every study-scoped request. There are extra `touch()` calls after a rollout (`:564`) and after an editor session (`:598`). `PATCH {heartbeat}` exists (`:433-435`). A lapse only lets the *same* learner take the study over via `POST /studies` (`startable`/`lapsed`, `:348-358`). Nothing expires a lapsed live study, so with one learner the gap is harmless |
| M-8: download path for an admin-released blocked output, plus a test | ✅ (thin test) | `downloadState` → `download` for `secret_blocked`/`scan_failed`. The backend `canDownload` honours `released_by`; the admin release endpoint already existed. There is no route-level "released → 200" test (M-4) |
| README contents per the brief | ✅ | Images, enabling, editor role and budget (Q-1), profiles, emergency switch, `internal_only` / no official score. Scan figures match `task-9-report.md` (PII 200/200 per rule × lang, precision 1.0000 on 600 negatives, secrets 160/160, entropy grid 150/150 with 0/300). The FP ceilings (9.8 % / 10.2 %) match `progress.md:122`; hex hashes are noted as blocked |
| Live items marked blocked on Q-1, never passed; `achl:live` exits 2 with BLOCKED | ✅ | `achl-live-loop.ts:170-178`. The ac-map "Live gate" table covers all 9 steps, the execd-loopback probe and the T7 items, all blocked |
| `achl-live-loop.ts` prints PASS/FAIL per step and stops at the first failure | ✅ | `runSteps` is tested. Step 4 has a defect (M-1) |
| Privacy test (AC-06) covers the listed surfaces, a real marker in every channel, not vacuous | ⚠ partial | I-3 |
| ac-map: every AC-01..28 mapped | ✅ | I spot-checked about 45 cited test names; all exist (one is filed under the wrong file, M-5) |
| ac-map: mocked / local-profile / internal-only columns kept apart | ✅ | No local-profile or live passes are claimed |
| ac-map: T15 counts kept with the 3beae1f caveat | ✅ | |
| Worker env rename (`AGENT_LEARNER_URL/TOKEN` with fallback) consistent with compose and the BE | ✅ | The BE reads `AGENT_LEARNER_TOKEN` (`config.ts:132`); compose sets both; `be_from_env` is tested. The default root `/data` is owned by uid 1001 in the Dockerfile |

### Adjudication: `alternateItems` carries the approved catalog text

**Accepted. This does not breach AR-1.**
- AR-1 and AC-06 are about *user/run* content: prompts, outputs, paths, tool arguments, error strings and their hashes. Design §9 (`…design.md:510`) says the learner never receives cell internals, scope, run ids, receipts or user data. Approved catalog text is none of these. It is operator-curated seed content.
- The learner already receives the same class of content. `parentRelease.items` (`internal-api.ts:218-232`) returns `{id, kind, text, sha256}` for the parent's approved items. Fixture rollouts also return full synthetic trajectories and deliverables (design §5 ②).
- The text is bound to its sha256 and verified. It is read from the content-addressed store `dataDir/catalog/<sha256>` (`releases.ts:571 storeFragment`) and offered only if `sha(text) === c.sha256` (`internal-api.ts:243-245`).
- Non-approved or revoked items cannot leak in. Only `SEED_CATALOG` skills of the same family whose `achl_catalog_item.status === 'approved'` are offered, and only those the parent does not already carry. If the learner alters the text, `convert._item_id` gives it a new id, so it becomes novel text (R2). `createRelease` re-checks the catalog sha per id (`releases.ts:259-262`) and `resolveItems` rejects revoked ids. So a stale or tampered alternate can never become an R1 release.
- Residual: there is no negative test for a revoked or pending alternate (M-3).

## Findings

### Critical
None.

### Important

**I-1. With ACHL off, every compose invocation now fails unless `AGENT_LEARNER_TOKEN` is set.** `deploy/docker-compose.yml:201` uses `${AGENT_LEARNER_TOKEN:?set AGENT_LEARNER_TOKEN}`. Compose interpolates every service, including profile-gated ones, so `docker compose --profile e2e run --rm e2e` and `--profile app up` now refuse to start with an empty token. I confirmed this with `docker compose … --profile e2e config`. The `.env.example` it ships (`AGENT_LEARNER_TOKEN=`, `ACHL_ENABLED=0`) reproduces the failure. That contradicts "off by default" and regresses the live E2E path, which the report hides by saying "valid when … AGENT_LEARNER_TOKEN are set". Fix: use `${AGENT_LEARNER_TOKEN:-}` for the learner. The worker already fails fast without a token, and the BE refuses short tokens. Alternatively, keep `:?` but document that the token is mandatory for every profile. Re-run `config` for the `e2e` and `app` profiles with an empty token.

**I-2. `npm run achl:sweep` against a running app corrupts live state before it fails.** `scripts/achl-sweep.ts:17` calls `startServers(settings)` on the same `dbPath`. Before any `listen` error can surface (EADDRINUSE arrives asynchronously, as an unhandled server `'error'`), it does three things:
- `void lifecycle.recover()` synchronously runs `runs.finish(… "interrupted")` for **every unfinished session of the live app** (`app/runs.ts:391-400`, `main.ts:209`) and starts their cleanup;
- `UPDATE learning_slot SET holder = NULL` (`main.ts:216`) releases the live app's learning-slot holder, so two processes can run learning work concurrently;
- it starts a second rollout timer, projector and retention job on the same DB.

The only guard is a comment and a README sentence that contradicts itself (`README.md:261`: "With the app running, … `npm run achl:sweep` … (stop the app first …)"). Under compose the natural invocation, `docker compose exec app npm run achl:sweep`, hits exactly this. Fix, smallest option: before `startServers`, probe `baseUrl()` (or bind-test `mgmtPort`/`proxyPort`) and refuse with exit 1 if anything answers. Better: run the sweep inside the app (an admin-triggered or scheduled job, as design §5 ③ "scheduled"). Also fix the README sentence and say how to run it under compose (`docker compose run --rm app npm run achl:sweep` with the app stopped).

**I-3. `privacy.test.ts` leaves several of the surfaces it claims to cover unexercised.** The marker channels are real: the prompt via `params.task` → message, the upload name and content, the tool output event, and the checker `Error` string. The `achl_audit` injection shows the table scan can fail. But:
- (a) The user runs use the `jobbench_professional` cell, while triggers, the lease and the rollout use `workbuddy_office` with **hand-inserted** buckets (`privacy.test.ts:114-121`). So no internal-API reply (`triggers`, lease, rollout, fixtures) is derived from the marker-bearing runs, and the "internal API responses" assertion cannot detect a leak from user data.
- (b) Feedback counters: no vote is cast, so `achl_feedback` and `achl_feedback_daily` are empty.
- (c) `achl_gap`: nothing forces a gap row, so it is very likely empty.
- (d) There is no non-empty assertion for `achl_outbox`, `achl_bucket` or `achl_assignment` from the marker runs, so a future change that stops projecting them would make those checks vacuous silently.
- (e) AC-06 ([A] `…design.en.md:347`) also requires no **content hash** and inspection of **caches**. The test checks only the literal marker, not the sha256 of the uploaded and output bytes, and does not scan `dataDir` (packages and catalog) outside the user file store.

Fix:
- run the marker runs on the studied cell (`workbuddy_office`) and seed the remaining trigger volume on the *same* cell;
- `POST /runs/:id/feedback` on the marker run;
- force one gap, e.g. a projection failure or an unprojected expiry;
- assert `COUNT(*) > 0` for outbox, bucket, feedback_daily and gap before the absence checks;
- also assert that the sha256 of the upload and output bytes is absent from every non-file table, every reply and the logs;
- grep `dataDir` outside `files/` for the marker.

### Minor

**M-1. Live-loop step 4 false-fails when the first cheap arm wins.** `scripts/achl-live-loop.ts:116` waits for `risk_class = 'R1'` only. The worker runs `visible_vs_deferred` first (`study_arms.ARM_ORDER`), and its edit classifies as `visibility_reduction`, which is **R0** (`releases.ts:49-53`). R0 is admitted to the canary like R1 (`rollout.ts:290`). The ac-map step-4 wording has the same assumption. Fix: `risk_class IN ('R0','R1')` and print the class.

**M-2. Live-loop step 9 is close to a tautology.** `achl-live-loop.ts:156-160` joins `sessions.provider_id` to `providers`, but every session gets its provider at reservation. Eval rollouts and editor sessions create no `sessions` rows, so study traffic is not checked at all. Today's code cannot back the brief's "proxy log maps every model request". This is already raised as an owner decision; either add a per-grant request counter in `proxy.ts` (purpose plus `providerId`) or reword the gate in the design.

**M-3. No negative test for `alternateItems`.** `tests/achl/internal-api.test.ts:215` covers only the happy path. Add a case where the alternate is `revoked` (or pending), or where its blob is missing or corrupt, and assert it is not offered.

**M-4. M-8 has no route-level proof.** `canDownload` (unit), the admin release endpoint and `downloadState` are each tested, but nothing shows `GET /api/achl/files/:id` going from 403 to 200 after `POST /admin/files/:id/release`. Add that to `tests/achl/routes.test.ts` near `:144`.

**M-5. ac-map inaccuracies** (`docs/achl-ac-map.md`):
- The AC-06 row says the learner receives "only ids, numbers and fixture text". It now also receives approved catalog text.
- AC-15 cites `oneshot` "user run while editor session holds learning slot", but that test lives in `internal-api.test.ts`.
- The "Learner … runs in the container: 41 passed" note does not cover `test_qualify.py`, which is host-only and is cited for AC-10, 11 and 19–22. Record the host run: 71 passed with test_h2_demo excluded, re-run by me.

**M-6. `achl:live` and `achl:traffic` open the DB before checking anything.** `achl-live-loop.ts:168` and `achl-traffic.ts:16` call `openAchlDb`, which creates the file and the ACHL schema. On a machine with no DB, a "BLOCKED" run therefore leaves an ACHL schema behind. A later boot with `ACHL_ENABLED=0` then sees `hasAchlSchema` and mounts the read-only admin router. Fix: check `settings.achlEnabled` and `existsSync(dbPath)` first, and report BLOCKED without opening.

**M-7. Dead lines in the test fixture.** `learner/tests/fixtures_study.py:19,23` sets `"parentRelease_tools": None` and then deletes it. Set `STUDY["parentRelease"]["tools"]` inline.

## Items I cannot verify
- Every live-loop step, the checker execd-loopback probe and the T7 OpenSandbox items (writeFiles owner, commands.run uid/gid, `sandbox.ts:120` newline join). They are blocked on Q-1, and the ac-map correctly says not run.
- Whether `visible_vs_deferred`'s substring test (`t in seen` over `trajectory.md`) works on real Rust trajectories. If a trajectory echoes the tool list or schemas, every tool looks "used" and the arm never fires. The fake BE trajectories prove only the logic.
- The container learner run (41 passed), the e2e counts, `test_scan.py` in the checker venv, and the Rust suites and `achl_lifecycle` from the `3beae1f~1` archive. I took these from the report.
- The audit reason strings that live-loop step 8 expects (`study_create`, `CANARY_ADMITTED`, `EMERGENCY_ROLLBACK`, `DECISION_*`). Each exists in code, but I did not confirm that a canary rollback through `/rollback` writes `EMERGENCY_ROLLBACK` to `achl_audit` end to end.

## Verdict
**CHANGES REQUIRED.** Fix I-1 (compose regression), I-2 (sweep against a live DB) and I-3 (non-vacuous privacy coverage). The minors can ride along. The `alternateItems` text deviation and the skipped heartbeat are accepted.

## Re-review r1

Scope: fix commit `e438a60` (range `6b8a817..e438a60`, 12 files, +194/−50). Read-only. Paths are relative to `sample-code/`.

What I re-ran:
- Each of these files alone with `npx vitest run tests/achl/<f>.test.ts`: `privacy` 1/1, `sweep-script` 1/1, `live-loop` 2/2, `internal-api` 43/43, `routes` 18/18. All pass.
- `docker compose -f deploy/docker-compose.yml --profile {e2e,app,learn} config` with `OPEN_SANDBOX_API_KEY=x` and an empty `AGENT_LEARNER_TOKEN`: all three return **rc=0**. In the rendered config, `app` has `network_mode: host`.
- I did not re-run the full vitest suite, typecheck, the web tests or pytest. Those counts come from the report.

### Prior findings

| ID | Status | Note |
|---|---|---|
| I-1 | ✅ fixed | `docker-compose.yml:201` is now `${AGENT_LEARNER_TOKEN:-}`. Compose `config` is green for e2e, app and learn with an empty token. The worker still fails fast without a token and the BE still refuses short ones, so no guard was lost |
| I-2 | ✅ fixed (probe is sufficient). See the adjudication below | `scripts/achl-sweep.ts:13-29`. `sweep-script.test.ts` sees a real RED (no guard: the DB file gets created, or EADDRINUSE). It asserts exit 1, `app_running`, and that no DB file is created. The README sentence is corrected. One minor issue: N-1 |
| I-3 | ✅ fixed | See the (a)-(e) check below |
| M-1 | ✅ fixed | Step 4 accepts `IN ('R0','R1')` and prints the class. The ac-map is reworded |
| M-2 | ✅ accepted as an owner decision (carried as N-2, wording only) | See the adjudication below |
| M-3 | ✅ fixed, non-vacuous | `internal-api.ts:236-251` offers an item only if its status is `approved` (`:242`), its blob reads (`:244`, try/catch) and `sha(text) === c.sha256` (`:245`). The test first asserts the item **is** offered. Then corrupting the blob breaks the sha check, deleting it breaks the read (without the catch, the 200 assertion fails), and `revoked` / `pending` break the status check. Removing any one of the three guards fails one assertion, and re-leasing after a lapse recomputes the list each time. No RED was run, but each mutation is covered |
| M-4 | ✅ fixed, non-vacuous | The route goes 403, then `POST …/release` returns 200, then GET returns 200 with the bytes, for both `secret_blocked` and `scan_failed`. If `canDownload` ignored `released_by`, `after.status` would be 403 and the test would fail. If the release endpoint accepted a clean file, the 404 assertion would fail |
| M-5 | ✅ fixed | The AC-06 row notes the catalog text. AC-15 now cites `internal-api` (`internal-api.test.ts:369` exists). Host pytest 71 is recorded. The T15 counts and the 3beae1f caveat are kept, and live items stay "blocked on Q-1" |
| M-6 | ✅ fixed | `achl-live-loop.ts` and `achl-traffic.ts:15` check `achlEnabled` and `existsSync(dbPath)` before `openAchlDb`. The new live-loop case fails on the old code, because `openAchlDb` creates the file and `existsSync` would be true. The traffic guard has no test; it is the same two-line shape as the live-loop guard, so I accept it untested |
| M-7 | ✅ fixed | `fixtures_study.py` sets `tools` inline |

### I-2 adjudication: is the port probe enough?

**Yes, for every realistic invocation.**
- **Same host and port.** The management listener always binds `127.0.0.1:${mgmtPort}` (`main.ts:211`). The probe connects to exactly that address, with the same `loadSettings(env)` as the app, so it reads the same `AGENT_MGMT_PORT`. Management and the proxy live in one process, so a management hit alone proves a live stack.
- **`docker compose run --rm app npm run achl:sweep`.** `app` is `network_mode: host` (rendered config), and `compose run` keeps the service's network mode. The one-off container therefore shares the VM host netns and its `127.0.0.1:8787` is the live app's: the probe refuses. `docker compose exec app …` runs in the same netns, so it refuses too. A host-side `npm run achl:sweep` on Windows against a compose app uses a different netns **and** a different DB (named volume `app-data`), so there is no shared-DB hazard there. A shared DB across netns would need a hand-made bind mount; that is not a supported invocation.
- **TOCTOU, forward direction.** The gap between the probe resolving and `recover()` / the `learning_slot` reset (`main.ts:210,216`) is one synchronous turn. A race needs a second stack booting within the same few milliseconds, which does not happen with an operator-run script.
- **Reverse direction (outside this fix, observation only).** If someone starts the app while a sweep runs, the app's own `startServers` resets `learning_slot` before its `listen` fails with EADDRINUSE. Nothing handles the server `'error'`, so the process crashes on the next tick. That clears the sweep's holder row, but no other process is alive to take the slot. `recover()` touches only `sessions` rows, and fixture runs create none. So no concurrent learning work and no interrupted runs follow. No extra guard is needed. If the owner wants both directions closed at the root, the single shared-function fix is to run `recover()` and the slot reset in `startServers` only after the management `listen` succeeds. A DB marker row is **not** needed.

### I-3 check, (a)-(e)
- (a) ✅ The marker runs use `workbuddy_office`, and `assigned(okRun).cell === cell` is asserted. The hand-seeded trigger volume uses the same cell and the run's own release digest. Residual, accepted: the marker runs' own buckets fall on today, outside the complete-day trigger window, so the trigger reply's numbers come from the seeded rows. Replies carry only ids, numbers and catalog or fixture text. Those sources are the tables and `catalog/`, which are scanned directly and shown non-empty, so a leak through a reply would already show in a scanned table. Not a finding.
- (b) ✅ `recordFeedback(okRun, "down", "wrong_result")`. The module takes an enum vote and reason only, with no free text, so calling the function directly instead of the route is enough. `achl_feedback` and `achl_feedback_daily` are guarded `> 0`.
- (c) ✅ The gap is forced: the outbox row is backdated and left unprocessed, then `enforce` runs. `achl_gap > 0` is guarded.
- (d) ✅ `COUNT(*) > 0` guards cover outbox, bucket, feedback, feedback_daily, gap and receipt. `achl_bucket > 2` proves the projector added the marker runs' rows. One gap: `achl_assignment` is not in the guard list, but it is used non-empty a few lines earlier (`assigned(okRun).cell`).
- (e) ✅ The sha256 of the upload bytes and of the output bytes is checked against every non-file table, the replies and the logs, and the hex shape of each hash is asserted. Everything under `dataDir` outside `files/` (sqlite aside) is checked by content **and** by name, and that set is asserted non-empty.

### M-2 adjudication
**Accepted as an owner decision.** No small fix exists in the code. `achl_charge` has no `provider_id` (`db.ts:81-84`), and the proxy keeps no per-request record, so step 9 cannot be made to test what its name says without the proxy counter the original review described. It is also non-blocking: the step is blocked on Q-1 in any case, and the structural guarantee (`proxy.ts` serves only through `store.resolve(grant.providerId)`) is already recorded in the ac-map as "partial". The one cheap improvement is to rename the step so that a future PASS line does not overclaim (N-2).

### New findings (in the fix only)

**Critical:** none. **Important:** none.

**Minor**
- **N-1. The sweep's proxy-port probe targets the wrong host under compose.** `scripts/achl-sweep.ts:15,26` always connects to `127.0.0.1`, but the proxy binds `settings.proxyHost` (`main.ts:251`), which is `172.28.249.1` under compose (`docker-compose.yml:158`). The proxy half of the probe therefore always answers "free" there. This is harmless today, because the management probe on `127.0.0.1` catches the same process. But the error message and the README claim "management or proxy port". Fix: change `answers(port, host = "127.0.0.1")` and call `answers(settings.proxyPort, settings.proxyHost)`.
- **N-2. The live-loop step 9 name overclaims (M-2 carry-over).** At `scripts/achl-live-loop.ts:155`, rename the step to "every loop run names a registered provider; study spend is metered" (and the ac-map step 9 row with it), so the PASS line matches what is checked. This is optional and wording only.

### Verdict
**APPROVED.** I-1, I-2 and I-3 are fixed correctly, and no regression is seen in the files I re-ran. The M-3, M-4 and M-6 tests would fail on broken code. N-1 and N-2 are minor and can ride along with a later task.
