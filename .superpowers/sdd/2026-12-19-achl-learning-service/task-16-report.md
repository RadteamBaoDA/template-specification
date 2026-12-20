# Task 16 report: learner service on unmodified Harness² 6868817

Status: DONE_WITH_CONCERNS. Branch `achl/t16`, worktree `.worktrees/achl-t16`, base `2c70f9f`.

## Implemented (all under `sample-code/learner/`)
- `pyproject.toml`: requires-python `>=3.12,<3.14`; harness2 git pin (metadata only; the image does not install from it).
- `Dockerfile`: `python:3.12-slim`, uid 1001, ENTRYPOINT `python -m achl_learner.worker`. Stage `src` takes harness2 from `--build-context harness2` and fails the build unless `git rev-parse HEAD` == `6868817518876de8fd170c6a8354daca273b6191`. It then pip-installs that copy. A build-time check fails if opencode, bun, claude, codex or gcloud is on PATH. The image copies only the Task 16 test files, not `test_qualify.py`, which needs the repo fixtures.
- `achl_learner/convert.py` (stdlib): `tree_to_draft`, `kind_of`, `experience_to_lesson`.
- `achl_learner/preflight.py` (stdlib): `check(env=None, which=None)`, `PreflightError`. Reports names only, never values.
- `achl_learner/fcntl_shim.py`: `install()`. Not used by any current test (see concerns).
- `achl_learner/beclient.py`: `BeClient` over urllib, one method per Task 12 route. 900 s timeout for rollouts and editor sessions.
- `achl_learner/adapter.py`: `AchlFixtureAdapter`, duck-typed [H] `BenchmarkAdapter`. `execute` is idempotent per run_id via a `done` marker. It writes `deliverables/`, `trajectory.md`, `outcome.json` (only `status` and `failedChecks`), and sums `chargeUsd`.
- `achl_learner/substrate.py`: `RustAgentSubstrate` (`name="rust"`, `surface()` per brief, `materialise`, `read_trajectory`, `preflight`).
- `achl_learner/prompt_surface.py`: registers the `rust` prompt surface with harness2's prompt builder (see concerns).
- `achl_learner/proposer.py`: `BeProposer(spec, *, be, study_id)`. Tars the context (rejects leak globs), calls the editor session, untars the tree to `context/harness` for stage labels, and returns text only for `select.`/`experience.`. BE 402/412 and other BE errors raise `ProposerError`.
- `achl_learner/worker.py`: `run_cycle`, `run_study`, `main` (preflight first, 30 s poll). Steps 4 to 11 as in the brief.
- `achl_learner/study_arms.py`: `ARM_ORDER` only.
- Tests: `tests/{fake_be.py, fixtures_study.py, test_convert.py, test_adapter_proposer.py, test_preflight.py, test_h2_demo.py}`.

## TDD evidence
RED (host, convert.py moved aside):
```
py -3.12 -m pytest -q learner/tests/test_convert.py learner/tests/test_preflight.py
E   ModuleNotFoundError: No module named 'achl_learner.convert'
!!!! Interrupted: 1 error during collection !!!!
```
Note: the implementation was written before the tests, so this is a RED from a missing module, not a red-per-assertion run. The container failures during integration were real and are described below.

GREEN, container:
```
MSYS_NO_PATHCONV=1 docker run --rm --entrypoint python achl-learner:local -m pytest -q -p no:cacheprovider /app/tests
..............   14 passed in 5.18s
```
GREEN, host:
```
py -3.12 -m pytest -q learner/tests/test_convert.py learner/tests/test_preflight.py   -> 4 passed
py -3.12 -m pytest -q learner/tests/test_qualify.py                                   -> 34 passed, 13 subtests passed
```
`test_adapter_proposer.py` does not collect on the host, since harness2 is not installed there. That is expected for [H]-dependent tests.

Container tests include `test_h2_demo_unmodified` (passes: 2 tasks, 28 executions), `test_run_task_k1_agg_and_seq_through_fake_be` (status `ok`), and the worker cycles (unreproduced; reproduced to candidate to evaluation to done).

## Files changed
All new, under `sample-code/learner/`: `Dockerfile`, `pyproject.toml`, `achl_learner/{adapter,beclient,convert,fcntl_shim,preflight,prompt_surface,proposer,study_arms,substrate,worker}.py`, `tests/{fake_be,fixtures_study,test_adapter_proposer,test_convert,test_h2_demo,test_preflight}.py`. Nothing under `harness2/` or `rust-lightweight-agent/` was edited. `docker-compose.yml` was not touched.

## Deviations from the brief (deliberate)
1. **Container test command.** The image has ENTRYPOINT `python -m achl_learner.worker`. The brief's `docker run ... python -m pytest` would run the worker loop, so I used `--entrypoint python`.
2. **`autotrigger_file`.** The brief says `None`. harness2's `autotrigger` then writes to a `None` key, and `write_tree` materialises that as a file named `None`. I verified this in the container. I set `autotrigger_file="systemprompt.md"` and `trigger_line="- Skill \`{name}\`: {desc}."`.
3. **`rust` prompt surface.** harness2's prompt builder only knows `opencode` and `codex`, so `run_task` failed with "no prompt surface for 'rust'". I registered a `rust` entry in `prompts._SURFACE_TEXTS` from `prompt_surface.py`. This is a data-only registration at import time, not a harness2 source edit. The `inv` and `dom` texts are my own short templates.
4. **`substrate.execute`.** It raises `NotImplementedError`; the adapter drives rollouts. `read_trajectory` reads the file and truncates it, with no adapter delegation.
5. **`materialise(tree, dest)`** returns the draft.
6. **`score`.** It returns `{n_passed: 1|0, n_criteria: 1}` from `outcome.json`, and `None` when there is no outcome. Each rollout has one code, so there is no per-criterion count.

## Self-review findings
- No grader markers: `outcome.json` holds only `status` and `failedChecks`. Tested with `test_no_grader_markers_in_evidence`.
- Preflight rules match the brief exactly, and it reports variable names, never values.
- `execute` is idempotent per run_id: the second call makes no BE request. Tested.
- No API keys or secrets. The learner never opens SQLite.
- The worker logs exception type names only (AR-1).
- Fixed a tautological assertion in a worker test and replaced it with precise checks.
- Removed unused imports and renamed a cross-module private helper (`_slug` to `slug`).

## Concerns (for the controller)
1. **Assumed BE shapes.** These come from the Task 2 `FixtureTask` and the brief, not from Task 12 code. Please verify when Task 12 lands:
   - `GET /internal/achl/fixtures` returns a JSON list with `id`, `split`, `group`, `prompt`, `inputs`, `requiredChecks`.
   - Parent release items are `{id, kind, text}`.
   - `treeTarB64` is a tar of the harness files at archive root, and `contextTarB64` is a tar of the context dir.
   - `candidates` also carries `manifest` and `diff`, in addition to the contract's `items`, `lesson`, `evaluationId`, `evidence` and `suiteResults`. The BE needs `diff` to reject code.
2. **Policy values.** `POLICY.version` (`achl-local-1`), `minBenefit=0.0` and the L0/L1/L2 mapping are my choices. The BE should own them. The L2 bootstrap is computed over holdout fixtures only, so with few holdout groups it holds by design.
3. **`parentDigest` == `liveParentDigest`.** The learner cannot see the live digest, so the staleness check is delegated to the BE recheck.
4. **Candidate with code or unknown diff.** The worker treats it as no candidate and does not POST it. The BE never sees that rejection.
5. **Step 5 arms.** Nothing runs until Task 15 adds `study_arms.run`. The loop calls it with a single dict `{arm, studyId, devFixtureIds, code, adapter}`, which is my guess at the signature.
6. **Budget gating.** The seq run is gated on `remaining >= 2 * agg_cost`. The k=2 run is not implemented.
7. **Unused module.** `fcntl_shim.py` is not used by any current test. Host adapter tests cannot run on Windows without harness2 installed, so it may matter later.
8. **Commit trailer.** The brief says `Co-Authored-By: Claude Opus 5.5`. The attribution reminder in this session says Haiku 5.5, which matches the model running this task. I used the Haiku line.

## Files
- Report: `D:/Project/AIProject/template-specification/.worktrees/achl/.superpowers/sdd/2026-12-19-achl-learning-service/task-16-report.md`

## Fix round 1

RED (host, PYTHONPATH=harness2 clone): 12 failed / 10 passed across test_convert, test_adapter_proposer, test_worker. GREEN: host `test_convert+test_preflight+test_adapter_proposer+test_worker` 23 passed; `test_qualify.py` 34 passed; container image rebuilt, `/app/tests` 27 passed.

- I-1: `validate_tree` rejects `code`/`unknown` ("not packaged (R3, rejected)"); test_adapter_proposer updated (scripts/, plugin/, sub_agents/ rejected).
- I-2: `tree_to_draft` manifest is `{}` when `tool_guidance.md` is absent (BE inherits). test_absent_tool_guidance_omits_tool_lists.
- I-3: `worker._domain` wraps `run_domain` in redirect_stdout/stderr to os.devnull. test_domain_run_writes_nothing_to_stdout_or_stderr.
- I-4: Dockerfile also requires `git status --porcelain --untracked-files=all` empty. Needed `-c core.autocrlf=true`: the Windows clone has CRLF files that a Linux git reports as 133 modified (first attempt failed the build). Content changes still count as dirty.
- Item ids: `convert.sha256_hex`, `tree_to_draft(dir, parent)` keeps parent id when sha unchanged, else `<name>-<sha8>`; items carry `sha256` (hex of utf-8 text, as BE packages.ts). `adapter.parent_map`, `adapter.draft()`; execute and worker use it. Tests in test_convert and test_adapter_proposer (base round-trips, edited skill gets new id).
- M-1: proposer maps leak-glob ValueError, OSError (URLError/timeout) to ProposerError, no path in message. M-2: FakeBE `errors={path: status}`; 402/412 test, leak-glob test renamed, network test.
- M-3: markers imported from `harness2.core.context.GRADER_VERDICT_MARKERS`.
- M-5: `worker._gates()`: negativeControls = baseline reproduced fixtures; L0 from code/unknown filter; L2 from `validate_tree`; parentDigest = adapter.rollout_parent (digest baseline rollouts ran on), liveParentDigest = lease reply digest. test_evidence_gates_follow_their_inputs. Caveat: no live-parent read endpoint exists, so live == lease reply; BE rechecks.
- M-6: `kind_of(rel, text)` classes `/scripts/`, executable extensions and `#!` files as code.
- M-8: `_untar` caps 2000 members / 8 MiB, rejects sym/hardlinks, TarError mapped. Tests: oversize, links, member count.
- M-10: arm contract `study_arms.run(req) -> {"resolved", "tree", "lesson"} | None`; resolved skips step 6. Tests both branches (test_worker.py, added to Dockerfile COPY).

## Fix round 2

1. I-2 `_lists` (convert.py): starts from `{}`, sets only keys whose `active:`/`deferred:` line exists. Tests: `test_base_draft_inherits_parent_tools` (adapter.draft(base_harness())["manifest"] == {}), `test_lists_only_when_line_present`.
2. Resumed parent digest (adapter.py `execute`): `rollout_parent` set before the `done` cache check when `harness_dir is None`. Test: `test_cached_baseline_still_records_rollout_parent`.
3. New item ids (convert.py `_item_id`): every non-unchanged item (new or changed) gets `-<sha8>`. Test: `test_new_item_id_does_not_collide_with_parent_id`; `test_convert_maps_components` updated (new skill id is now `doc-review-<sha8>`).
4. Malformed treeTarB64 (proposer.py): `b64decode(validate=True)`, `ValueError` mapped with TarError to ProposerError. Test: `test_malformed_base64_is_proposer_error`.
5. Dockerfile: HEAD==pin check kept (fails closed); wheel now installed from `git archive <pin> | tar -x` into /opt/harness2; porcelain check dropped.

RED (host, before fix): 5 failed (the 5 new tests). GREEN host: `pytest learner/tests` -> 63 passed, 3 failed (test_h2_demo: Windows has no `fcntl`, pre-existing, container-only); `pytest learner/tests/test_qualify.py` -> 34 passed. Container build OK; `docker run ... pytest -q /app/tests` -> 32 passed.
