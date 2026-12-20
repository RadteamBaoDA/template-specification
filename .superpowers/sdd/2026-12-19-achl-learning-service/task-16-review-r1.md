# Task 16 review r1 (2c70f9f..f150526)

## Spec compliance: ❌

Almost all of the brief is built. All 8 Task 12 routes are in `BeClient`. The adapter, proposer, substrate, preflight, convert and worker steps 1–11 are present. All tests the brief names exist. The task fails on one point that contradicts [D] §6.2 and the brief (I-1). Paths are relative to `sample-code/learner/` unless stated otherwise.

### Missing / misunderstood
- **I-1 (Important): `validate_tree` accepts `scripts/`, `plugin/` and `sub_agents/`.** See `achl_learner/adapter.py:153-158`. It only rejects kind `unknown`, and its error text even lists `scripts/`, `plugin/` and `sub_agents/` as allowed. The brief says to raise "for any path outside the convertible set of [D] §6.2". §6.2 says these paths are "Not packaged | R3, rejected".
  - The harness2 surface allows them too (`harness2/core/tree.py:103-108`: `skill_script`, `subagent`, `script`). That leaves `validate_tree` as the only gate.
  - Result 1: an editor tree with code passes `_accept_tree` (`recursion.py:134`). `execute` then sends `{items, manifest}` with the code silently dropped, so [H] scores and selects a different tree from the one the rollout ran.
  - Result 2: `worker.py` step 7 then throws the whole candidate away after the domain budget is spent. The editor never got the retry feedback that `validate_tree` exists to give.
  - `tests/test_adapter_proposer.py:54` asserts the wrong behaviour.
  - Fix: reject `kind in ("code", "unknown")` and update the message and test.

### Deviations checked and accepted
- **`autotrigger_file="systemprompt.md"` instead of `None`.** The report's claim is correct. `harness2/core/tree.py:51` types it as `str`, and `tree.py:207-210` does `tree[surface.autotrigger_file] = ...`, so `None` creates a `None` key. Routing trigger lines into the always-on prompt is the right call.
- **`prompt_surface.py` writes `prompts._SURFACE_TEXTS["rust"]`.**
  - It is needed: `prompts.py:664-671` has no public registry, and `_st` raises on unknown names.
  - No harness2 file changes, and the clone is clean at `6868817`.
  - The format keys `{deliverable}`, `{domain}` and `{levers}` match `prompts.py:840-844`.
  - It does rely on private internals, which is only safe because of the pin. The INV/DOM texts are the author's own, so the Rust surface's editor missions are not [H]'s wording. The controller should record this.
- **`substrate.execute` raises and `read_trajectory` does not delegate.** This is harmless: core only uses `substrate.name` and `substrate.surface` (`spec.py:191-197`, grep of `core/` and `cli/`).
- **Contract conformance.**
  - `execute(..., *, timeout=None)`, `trajectory(run_dir, *, obs_trunc)` and `score` match `spec.py:201-250`.
  - [H] only uses stage, `select.` and `experience.` labels (`selection.py:333,482`; `recursion.py:189-220`). Stage replies must carry `workspace`, and they do.
  - `sel["experience"]` is already a `{cue, lesson, evidence, confidence}` dict (`selection.py:498`), so passing it as `lesson` is fine. `convert.experience_to_lesson` is therefore unused in production (dead but brief-required).
- **`--entrypoint python` for container tests, k=2 not run, `study_arms.ARM_ORDER` only.** All acceptable under the controller's rulings. The k=2 gate is only "runs only if covered", so not running it is compliant.

## Code quality findings

### Important
- **I-2: an empty tool list is emitted when `tool_guidance.md` is absent.** `achl_learner/convert.py:40` defaults `manifest = {"active": [], "deferred": []}`.
  - In practice the file is always absent. The parent release reaches the learner as `{digest, items}` (Task 12 brief l.19). Tool lists are manifest fields (Task 3 `PackageManifest.active: string[]`), not items. So `base_harness()` never writes `tool_descriptions/tool_guidance.md`, and every draft rollout and candidate carries `active: []`.
  - §6.3 computes `tools = active ∩ permissions`. If the BE takes `[]` literally, every candidate rollout runs with no tools.
  - Fix: omit `active`/`deferred` (or use `None`) when the file is absent, so the BE inherits the parent's lists. Also confirm the semantics with Task 12 (⚠️).
- **I-3: [H] prints error strings and paths to the learner's stdout (AR-1).**
  - `worker.main` carefully logs only exception type names (`worker.py:191-193`). But `run_domain` prints `f"{type(exc).__name__}: {exc}"` per task (`harness2/core/schedule.py:791-800`), resume notes with exception text (`schedule.py:401-431,456`) and auto-triggered skill names (`recursion.py:124`).
  - `validate_tree`'s `ValueError` text holds editor-chosen paths, and that ends up in a log line.
  - AR-1 explicitly lists "path" and "error string" → "log line". The report's AR-1 claim is therefore not true at runtime.
  - Fix (no harness2 edit): wrap `run_domain` in `contextlib.redirect_stdout(io.StringIO())` and discard the output, or log only counts.
- **I-4: the Dockerfile pin check checks HEAD, not cleanliness.** At `Dockerfile:11-13`, a harness2 context at `6868817` with uncommitted or untracked edits passes and gets pip-installed. "Unmodified Harness²" is the headline guarantee of this task. Fix: add `&& test -z "$(git -c safe.directory='*' status --porcelain --untracked-files=all)"`. This is a plan gap: the brief only asked for the HEAD check.

### Minor
- **M-1: proposer errors that are not `ProposerError`.**
  - `proposer.py:23` raises `ValueError` for a leak-glob hit, not `ProposerError`. A deliverable the agent named `reference*.md` would abort `run_task` instead of counting as a failed call.
  - `URLError` and socket timeouts are not mapped either (`beclient.py:33-36`; `proposer.py:49` catches only `BeError`).
- **M-2: 402/412 → `ProposerError` is untested.** `test_beproposer_rejects_leak_globs_and_maps_refusal` (`tests/test_adapter_proposer.py:73`) does not exercise the refusal mapping its name promises, and `FakeBE` cannot return error statuses.
- **M-3: incomplete marker list in the test.** `tests/test_adapter_proposer.py:16` hand-copies a subset of the markers. Import `harness2.core.context.GRADER_VERDICT_MARKERS` instead; it also has `judge_scope_and_deterministic_status` and `Judge findings on the rendered result`.
- **M-4: trigger starvation.** `worker.py:28` always takes `triggers[0]`. If that trigger keeps answering 409/402 (`skipped`), every later trigger starves. Iterate until one study is admitted.
- **M-5: evidence gates fed with literals.** `worker.py:142,153` sets `negativeControlsPresent: True`, `L0: "PASS"` and `L2: "PASS"`, and `worker.py:152` sets `liveParentDigest = parentDigest`. That turns `decide_evidence` gates 4–5 into constants.
  - They can be defended as tied to reproduction (the baseline failed the code) and to the code/unknown filter, but derive them from those variables and comment the mapping.
  - The BE re-checks the live parent but, per the Task 12 brief, not negative controls.
- **M-6: executables under `skills/` classed as `unknown`.** `convert.kind_of` classes `skills/<x>/scripts/*` (allowed by the [H] surface as `skill_script`) as `unknown`, not `code`. §6.2 says "any executable" is R3.
- **M-7: generic work prompt.** `adapter.py:80` `PROMPT_WORK` is one generic phrase, while the brief asks for a family task phrase. It is clean of the banned words.
- **M-8: no size cap on untar.** `proposer.py:29-33` has no total-size or member-count cap. It does use `filter="data"`, which is good: it blocks absolute paths, `..`, links outside the tree and device files. The source is the internal BE, so this is low risk.
- **M-9: `fcntl_shim` unused.** No test uses it, although the brief says host-side tests do.
- **M-10: return value of the cheap arms ignored.** `worker.py:103` ignores what `arm_runner` returns, so when Task 15 lands a resolving arm cannot skip step 6. The brief says step 6 runs "if unresolved". The single-dict signature is also a guess (⚠️ for Task 15).
- **M-11: seq gate needs a non-zero agg cost.** `worker.py:119` runs seq only if `agg_cost > 0`, so a fully cached agg pass never allows seq.

### ⚠️ Not verifiable from this diff (Task 12 not landed)
- **Fixtures.** Fixture metadata must include `group` for holdout and `prompt`/`inputs` for dev. This is consistent with `app/achl/fixtures.ts:26-28`.
- **Archive layouts.** The editor `contextTarB64`/`treeTarB64` layout must match: [H] missions say "edit `context/harness/`", and the learner sends `context_dir` at the archive root.
- **Evaluation body.** Task 12 says `{…pinned identities, verdicts, costs, scoreStatus}`. The learner sends no solver or image identities.
- **Item ids lost on round-trip.** `office-base`→`systemprompt` and `workbook-enumerate@1`→`workbook-enumerate`. If the BE diffs by id, unchanged approved fragments classify as R2 instead of R1.
- **Policy version.** `POLICY.version="achl-local-1"` is owned by the learner, but the BE re-checks the policy version. A mismatch holds or rejects every candidate.
- **Lease heartbeats.** No heartbeat is ever sent during long `run_domain` runs, which are many 900 s rollouts. That matters if the learning-slot lease expires.
- **Budget.** The budget inside `run_domain` is enforced only by BE 402s. `run_domain` catches per-task exceptions (`schedule.py:794`), so an exhausted budget becomes "no candidate", not a failed study. Acceptable if intended.

## Done well
- `execute` is idempotent per `run_id`, with `done` written last.
- Deliverables and inputs pass through `normalize_rel`, which rejects `..` and absolute paths.
- `outcome.json` holds only `status` and `failedChecks`.
- Preflight matches the brief exactly and reports names, never values.
- The token never appears in logs, and `BeError` bodies are kept but never printed.
- The pin check fails closed (exit 1) if `.git` is missing.
- The worker test exercises the real `decide_evidence` path end to end.

## Quality verdict: Changes required
Fix I-1 to I-4 before merge, and ideally M-1, M-2 and M-5. I-2 needs a controller decision together with the Task 12 owner on what an absent tool list means.
