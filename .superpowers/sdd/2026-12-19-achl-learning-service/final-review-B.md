# Final review B: learner, web, compose, docs (3beae1f..a44486f)

Reviewer: Opus 5.5, read-only. Scope: `sample-code/learner/**`, `sample-code/web/**`, `deploy/docker-compose.yml`, `README.md` §11, `docs/achl-ac-map.md`, `package.json` scripts, `.env.example`. Seams read: `app/achl/internal-api.ts`, `routes.ts`, `admin.ts`, `budget.ts`, `oneshot.ts` (slot and charge), `triggers.ts` (admitStudy). Harness² read at the pin `6868817` with `git show`.

Re-run here: learner `pytest` (host, `test_h2_demo.py` excluded) 71 passed; web `npm test` 30 passed.

## Strengths

- **The adapter is faithful to Harness² at the pin.** `AchlFixtureAdapter` implements every member of `BenchmarkAdapter` (`spec.py:201`). `run_domain` is called unmodified, and its per-task `except Exception` (`schedule.py:795`) is what makes a BE 402 inside recursion end that task instead of the study, as the T16 note assumed. `Namespace.task_dir` and the `summary.json` `selections` shape match what `_adopted` reads. `BeProposer` honours the `Reply.workspace` contract that `recursion.py:213-220` consumes. Selection and experience labels (`select.`, `experience.`) are the real ones (`selection.py:333,482`). The `rust` prompt surface is added as data, and no Harness² source is edited.
- **The pin is enforced and fails closed.** The Dockerfile checks HEAD equals the pin, then installs from `git archive <pin>` into a clean directory, so ignored `build/` and `*.egg-info` cannot reach the wheel. Harness² declares no dependencies at the pin, so no litellm or bridge extras are installed. A build-time PATH check refuses opencode, bun, claude, codex and gcloud. `preflight.check()` names forbidden variables without printing their values.
- **AR-1 on the learner side holds.** The learner sees opaque study keys, a cell ref, fixture ids, fixture content, approved catalog text and numbers. It never sees scope, run ids or receipts (`RolloutResult` carries none). `run_domain` output is sent to devnull, and a test plants text on both streams to check this. The main loop prints only the exception type. `BeError` keeps the body on the object and never prints it. Nothing in the code logs the token.
- **Untar is safe.** It accepts uncompressed tar only (`r:`). It caps the member count and the declared bytes, rejects symlinks and hard links before extracting, extracts with `filter="data"`, and validates base64 strictly. A context file that matches the leak glob is refused before the tar is sent.
- **The contract driver fails closed.** A failing job answers `{"error":"JOB_FAILED"}` with no message. `decide_evidence` collapses unknown external statuses to `EXTERNAL_UNKNOWN`, which matches the BE's `knownReason`.
- **`run(input)` uses the same budget comparison as the BE.** `run()` treats `budgetUsd > 0` as budget left, which mirrors `guardBudget`'s refusal at `remaining <= 0`. `run_arm` stops at `budgetUsd - spent <= 0` and never runs the K2 arms.
- **The web verified-run path is well built.** No `innerHTML` is used, and all checker or BE text is rendered as React text. Checker prose is never shown verbatim (`limitationText`). Downloads go through fetch and a blob with `x-conversation-id`, and the card binds to `result.conversationId`, so a remount still downloads. `downloadState` lets an admin-released blocked file reach the BE, which decides. The Admin view shows ids, enums and numbers only, starts locked, stays locked until the probe says ACHL is on, and puts every write inside a disabled fieldset.
- **The compose posture matches the brief.** The learner runs in profile `learn` with `network_mode: host`. It mounts only `learner-data:/data`, has no docker socket and no provider key, and runs as uid 1001. Tokens use `:-`, so the stack still starts with ACHL off.
- **The ac-map is honest.** Every live item is "blocked on Q-1, not run, not passed", D-8 is stated, and the skipped e2e test is reported as partial. About 20 cited test names were spot-checked and all exist; only an arrow glyph differs (see M-6).

## Issues

### Critical

None.

### Important

**I-1. The learner's HTTP timeout is shorter than one BE request in the worst case, and Harness² sends two at once.** At `learner/achl_learner/beclient.py:7`, `LONG_TIMEOUT = 900` s. A BE rollout or editor session can take that long by itself: `TOTAL_MS` is 15 min (`app/runs.ts:15`), and startup, the checker and the cleanup retries inside the slot add to it. Harness² also runs its phases two at a time (`config.PHASE_WIDTH = 2`; `recursion.py:380,420`, `_roll_many`, `schedule.py:518`). The BE serialises those requests in `OneShot.serial`, and `QUEUE_CAP = 2` admits both. The second request therefore waits for the first, then runs. Its socket read times out at 900 s while the BE goes on running and charging.
- Why it matters: the study budget pays for work the learner throws away. Inside `run_domain`, the stage or rollout is recorded dead, so a candidate is lost without notice. In the reproduction or holdout steps the whole study is marked `failed` (see M-2).
- The ac-map also says "the worker is single-threaded" (`docs/achl-ac-map.md:87`), which is false at the pin.
- Fix: set `LONG_TIMEOUT` to at least `QUEUE_CAP × (TOTAL_MS + startup + checker + cleanup)`, about 2100–2400 s. Each finished request touches the lease, so the 30-minute lease still holds. Correct the ac-map sentence.

**I-2. The learner does not hold drafts to the BE package shape (exactly one prompt and one skill).** The BE refuses any other shape with `422 invalid_draft` (`internal-api.ts:302`). The learner never tells Harness² about this rule:
- `RUST_SURFACE_MD` (`learner/achl_learner/prompt_surface.py:8-15`) does not mention it.
- The DOM dimension text says "a skill is the default home for domain knowledge".
- `AchlFixtureAdapter.validate_tree` (`adapter.py:175-189`) checks paths only.

So any recursion candidate that adds a skill next to the existing one passes `_accept_tree` and then fails at rollout with 422. Harness² records that rollout as dead, and selection falls back to the base.
- Why it matters: the paid editor path, which is the only learning path once the cheap arms fail, mostly produces candidates that cannot run. The editor is never given the "previous attempt rejected" feedback that would fix the problem in place.
- Fix: in `validate_tree`, raise `ValueError` unless the tree has exactly one `skills/*/SKILL.md` and a `systemprompt.md`. `recursion._accept_tree` then feeds the message back to the editor. Add one sentence to `RUST_SURFACE_MD` ("exactly one skill: edit or replace it, never add a second"). Add one test.

**I-3. Trigger starvation (carried T16 M-4), with a concrete way to trigger it.** At `learner/achl_learner/worker.py:24-29`, `run_cycle` only ever studies `triggers[0]`. A 409 or 402 from `create_study` returns `"skipped"`, and the next cycle picks the same trigger. The BE's `startable` filter does not cover every reason `admitStudy` can refuse.
- Example: the README says a deployment keeps its creation profile. `findTriggers` uses `settings.thresholdProfile`, while `admitStudy` uses the deployment's profile (`triggers.ts:171-173`). After an operator switches from `production` to `local`, the first trigger gets `409 BELOW_SCOPED_THRESHOLD` on every cycle, and no other cell is ever studied.
- Why it matters: learning stops with no error. The log shows only `cycle: skipped`.
- Fix: in `run_cycle`, try triggers in order until one does not return `"skipped"`. Add a test with two triggers where the first is refused. Must-fix: the fix is three lines.

**I-4. A newcomer cannot complete README §11 "Enable it".** At `README.md:258`, step 2 says "qualify its route (an `achl_route` row)". No admin endpoint, UI control or script creates that row; only the test launcher does it, with raw SQL (`scripts/e2e.ts:219`). The README never mentions `achl_route_price`, and nothing sets it either (`setRoutePrice` has no caller).
- Without a price, `chargeOf` returns `null` (`oneshot.ts:627-632`). The first study rollout records an unknown charge. `remaining()` then returns `null` (`budget.ts:93-94`), and every later request answers `402`. The study fails at reproduction, so even with Q-1 met the loop cannot move.
- Why it matters: the README's own enable sequence ends in an unexplained 402 or 412.
- Fix: document the two inserts, for qualification and price, as an operator step, using the shape `e2e.ts:219` already uses. Better, add `PUT /admin/routes/:providerId` covering qualification and price. Add "a priced route" to the live-loop preconditions (part A's file). If neither is done, list it under "Known limits" as blocked.

### Minor

**M-1. The lesson is passed through without normalisation (carried T12 M-10).** At `worker.py:146,159,209`, the Harness² experience dict goes to the BE as is. It can carry an extra `edits` key, and its `confidence` can be `""` when the model writes a bare `confidence:` (`selection.py:493-500`). The BE refuses an empty confidence with `400 invalid_lesson`, so the holdout rollout raises and the study is marked failed. `convert.experience_to_lesson` exists but is unused. Fix: build the lesson as `{k: v for k in (cue, lesson, evidence, confidence) if v}` before setting `adapter.lesson`.

**M-2. Any exception marks the study `failed`.** At `worker.py:37-43`, a URLError, a timeout, `503 learning_slot_busy`, `429 study_queue_full` or a `402` part-way through all close the study as `failed`. A failed natural study suppresses its trigger until `window_end` moves (one day). Fix: on a transient error, let the lease lapse without patching, so the next cycle re-leases the same study and reuses the cached runs. On 402, patch `done`.

**M-3. `visible_vs_deferred` decides tool use by substring over the whole trajectory.** At `study_arms.py:358-359`, observation text matches the real Rust tool names: `ls` in "xlsx" or "tools", `read` in "already", `edit` in "credit". Unused tools therefore read as used, and the cheapest arm defers less than designed or nothing at all. The tests use synthetic names (`run`, `browse`), so they miss this. Fix: collect names with `re.findall(r"^\[ACTION\] (\S+)", text, re.M)` (the format at `oneshot.ts:1024`), compare by equality, and add a test with `read, write, edit, grep, find, ls`.

**M-4. The parent's lesson is dropped from every candidate.** `_parent_tree` and `_parent_items` (`adapter.py:32-51`) ignore `kind: "lesson"` items in `parentRelease.items`. The worker only sets `adapter.lesson` from the adopted candidate, so once a learned lesson is promoted, the next candidate removes it without any signal. The holdout comparison bounds the harm. Fix: default `adapter.lesson` to the parent's lesson (parse its `cue:`/`lesson:` text with `experience_to_lesson`), or record the drop as a decision.

**M-5. The selector role does nothing.** The Admin UI offers it (`web/src/Admin.tsx:234-237`), and the README says "every model call (solver, editor, selector)" (`README.md:240`). However, the learner sends selection through the editor session (`selector_prop=prop`, as the plan prescribes), and no BE code reads `roleProvider(db, "selector")`. An operator who sets a selector sees no effect. Fix: drop "selector" from the UI and README, or note that it is reserved and unused.

**M-6. Code and docs have drifted.**
- `worker.py:118-120` says `run_arm` is "absent until then (Task 18)", and the `getattr` fallback is now dead code.
- The ac-map cites `->` in test names where the tests use `→`, so a grep for the cited name finds nothing.
- `learner/achl_learner/fcntl_shim.py` is unused (carried T16 M-9).
- `ACHL_THRESHOLD_PROFILE` is passed to the learner (`docker-compose.yml:202`) but never read.

**M-7. README and compose nits.**
- `docker compose --profile learn up -d learner` (`README.md:257`) and the container test command (`:289`) need `OPEN_SANDBOX_API_KEY` set, because the `:?` in the `app` and `e2e` services aborts interpolation for every profile. The build line shows `=x`, but these two do not.
- The token length is given as "40+ chars" (`:249`) in one place and "at least 32" (`:257`) in another.
- A relative `HARNESS2_DIR` resolves against `deploy/`, and the clone must be checked out at the pin, because the Dockerfile requires HEAD to equal the pin. The README says neither.
- An empty `AGENT_LEARNER_TOKEN` makes the learner crash with `KeyError: 'ACHL_LEARNER_TOKEN'`, which names the legacy variable.

**M-8. Learner container hardening.** Add `cap_drop: [ALL]`, `security_opt: [no-new-privileges:true]` and `read_only: true` with a tmpfs for `/tmp` to the `learner` service. The runtime image also ships `pytest` and the tests, and `python:3.12-slim` is unpinned. The RUN step `git archive … | tar -x` has no `pipefail`. That is fail-closed in practice (the HEAD check comes first and `pip install` of an empty dir fails), but `set -o pipefail` costs nothing.

**M-9. The learner volume grows without bound.** Each study's `/data/studies/<studyId>` holds fixture deliverables and trajectories, and nothing prunes it. It holds no user data, but the disk fills. Fix: remove the study directory when the outcome is `done`, `unreproduced` or `no-candidate`.

**M-10. The Admin view does not list releases waiting in review.** To approve an R2 candidate, an operator must copy its digest out of the audit table. The cells table also leaves out the `stable` and `candidate` digests, although `/cells` returns them (`Admin.tsx:150-189`). Fix: show both digests in the cells table. A "releases in review" list can come later.

**M-11. `BeProposer` loses cost on error.** At `proposer.py:253-256`, `ProposerError` is raised without `cost_usd`. When a request times out after the BE has charged it, the learner's `spent()` undercounts. The BE remains the authority (402), so the only harm is extra 402s.

## Ledger triage (scope B)

| Ledger item | Verdict | Note |
|---|---|---|
| T16 M-4 trigger starvation | **must-fix** | I-3: a three-line loop. The profile switch makes it reachable |
| T12 M-10 empty lesson confidence → 400 | fix in the wave (cheap) | M-1, learner-side one-liner. Acceptable to carry if the wave is frozen |
| Note→T12/T18 lease heartbeats (skipped, lease extended per request) | acceptable-to-carry **if I-1 is fixed** | With `LONG_TIMEOUT` at 900 s the premise "each request completes" does not hold. Correct the ac-map "single-threaded" claim |
| Note→T12/T18 budget inside `run_domain` only via BE 402 | acceptable | Verified: `run_domain` catches per task (`schedule.py:795`) |
| T16 M-7 generic `PROMPT_WORK` | carry | Quality only |
| T16 M-9 `fcntl_shim` unused | carry (delete) | M-6 |
| T16 M-11 seq gate `agg_cost > 0` | carry | Heuristic; BE 402 bounds it |
| T16 proposer bare ValueError catch | carry | Cosmetic |
| T16 gates near-constant by construction | carry | Accepted. The BE rechecks gates and holdout pairs |
| T16 `prompt_surface` uses private `_SURFACE_TEXTS` | carry | Safe because the pin is enforced (Dockerfile and pyproject) |
| T14 minors (malformed input raises, bootstrap reason not appended, test cannot fail, status "" → EXTERNAL_UNKNOWN) | carry | All fail closed: `JOB_FAILED`, or the study is failed |
| Ruling I-2 absent `tool_guidance.md` → inherit | verified | `convert.tree_to_draft` omits the lists, and `parseTools` inherits |
| Ruling: item-id round trip | verified | `_item_id` keeps the parent or alternate id when the sha matches |
| Ruling: `study_arms.run` vs `run_arm` | verified | Leaves a stale comment (M-6) |
| Ruling 252 latest-attempt-wins holdout | acceptable from the learner side | The learner derives L1 from its own pairs, and the BE side is part A |
| T17 Note→T18 M-8 released blocked output download | resolved | `downloadState` plus the route test (T18 M-4) |
| T17 R1-M1 probe-failure notice wording | carry | "ACHL is disabled" also shows when the probe fails for another reason. It fails closed |
| T17 R1-N1 stale comment | carry | — |
| T18 I-1 compose `:?` token | resolved | `:-` for the learner token. `OPEN_SANDBOX_API_KEY :?` remains (M-7) |
| T18 M-2 / N-2 live-loop step 9 | carry (owner) | Scripts are part A. The ac-map row wording follows N-2 |
| T18 N-1 sweep proxy probe host | carry | Part A script |
| OWNER OPEN POINT 3beae1f compile / `pdf_extract` | out of scope | Stated in the ac-map |
| OWNER OPEN POINT cell identity has no pinned solver | carry (owner) | Relevant to I-4: one qualified route is the only working setup |

## Declined to judge

- **Input files are not scan-gated before a verified run** (a `secret_blocked` attachment can be sent as `fileIds`). The design scans outputs (D-12) and treats inputs as the user's own. The BE route is part A.
- **The template choice stays selected after a verified run.** The e2e "follow-up" step shows that this is intended conversation behaviour.
- **Learned skill ids grow `-<sha8>` suffixes across generations.** This is cosmetic, and the id scheme was a T16 ruling.
- **The learner's host network can reach `127.0.0.1:8787` and the proxy.** `network_mode: host` is required by the brief, and both endpoints need credentials the learner does not hold.
- **No Admin control for the emergency switch, and Pause/Rollback are locked while ACHL is off.** The API is documented. With ACHL off no verified run is served, so a canary has no effect. This was accepted at T17.
- **The fixed `Content-Disposition` filename header in `routes.ts`.** BE, part A.
- **The bootstrap/minBenefit statistics and the `seq` gate heuristic.** These are plan-prescribed parameters, not code defects.
- **Whether `docker compose` reads `.env` from `sample-code/` or `deploy/`.** This predates the branch (§5), and the §11 commands pass the variables inline.
- **The ac-map's container count (41).** It cannot be re-run here (no Docker in this review). The host count, 71, was reproduced.
- **The scripts `achl:sweep`, `achl:traffic` and `achl:live` themselves.** Part A. Only their `package.json` entries were checked, and they exist.

## Recommendations

1. Fix I-1 to I-4 in one wave. I-1, I-2 and I-3 are each a few lines plus one test. I-4 is a README step, plus an admin route if the owner wants one.
2. Ride along with the wave: M-1 (lesson normalisation), M-3 (`[ACTION]` parsing), M-6 (stale comment, ac-map sentence, delete the shim) and M-7 (README nits). They are cheap and they make the live loop more likely to pass once Q-1 lands.
3. Add a FakeBE test where `editor-sessions` returns a tree with two skills. Once I-2 is fixed, assert that the stage retries with the rejection text.
4. When Q-1 is unblocked, run the live loop with `LONG_TIMEOUT` set from the BE constants (export them in the lease reply, or set them in the env) rather than hard-coded.

## Assessment

**Ready to merge: With fixes.** Fix I-1 to I-4 first; the Minors can be carried.

Counts: Critical 0, Important 4, Minor 11.
