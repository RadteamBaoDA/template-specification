### Task 16: Learner service on unmodified Harness²

**Files:**
- Create:
  - `learner/pyproject.toml`, `learner/Dockerfile`
  - `learner/achl_learner/{beclient,adapter,substrate,proposer,convert,worker,preflight,fcntl_shim}.py`
  - `learner/tests/{fake_be.py,test_convert.py,test_adapter_proposer.py,test_preflight.py,test_h2_demo.py}`

**Interfaces:**
- `pyproject.toml`:
  - `requires-python = ">=3.12,<3.14"`.
  - Dependencies: `harness2 @ git+https://github.com/google-research/harness2@6868817518876de8fd170c6a8354daca273b6191`. No other runtime dependencies. Dev: `pytest`.
  - If the image build has no network, `Dockerfile` installs from the build context `harness2=../../harness2`, after a step that fails unless `git rev-parse HEAD` equals `6868817518876de8fd170c6a8354daca273b6191`.
- `Dockerfile`:
  - `python:3.12-slim`, non-root uid 1001, no docker socket.
  - `ENTRYPOINT ["python","-m","achl_learner.worker"]`.
  - A build-time check fails if `opencode`, `bun`, `claude`, `codex` or `gcloud` is on PATH.
- `preflight.check() -> None` raises `PreflightError` if:
  - any of `opencode`, `bun`, `claude`, `codex` or `gcloud` resolves with `shutil.which`, or
  - any env var matching `^(OPENAI|ANTHROPIC|DEEPSEEK|ZAI|GOOGLE|AZURE_OPENAI)_API_KEY$`, `GOOGLE_APPLICATION_CREDENTIALS`, `VERTEX_*`, `CLOUDSDK_*` or `LITELLM_*` is set.

  It runs first in `worker.main()`.
- `fcntl_shim.install()`: on non-POSIX systems it puts a no-op `fcntl` into `sys.modules` (`LOCK_EX`, `LOCK_UN`, `flock`). It is used only by host-side tests. The container never needs it.
- `beclient.BeClient(base_url, token)` has one method per internal route of Task 12. It uses `urllib.request` with a 900 s timeout for rollouts and editor sessions.
- `adapter.AchlFixtureAdapter(be: BeClient, study: dict, root: Path)` is duck-typed to [H] `BenchmarkAdapter`:
  - `spec`: a `BenchSpec`:
    - `name="achl"`, `runs_root=root/"runs"`, `install_mode="workspace_config"`.
    - `prompts=BenchPrompts(work=<family task phrase with no "benchmark/evaluation/grader/rubric/score">)`.
    - `channels={"proposer": ChannelSpec("opencode","be/editor"), "selector": ChannelSpec("opencode","be/editor")}`. The placeholder kind is required by [H]; `BeProposer` ignores it.
    - `leak_globs=("expected*", "reference*")`.
  - `substrate`: `RustAgentSubstrate()`.
  - `tasks(split)`: fixture IDs. `domain_of`: the family.
  - `task_prompt` and `task_files` (a dir written from the fixture inputs).
  - `base_harness()`: a tree from the parent release items.
  - `execute(task_id, harness_dir, run_id, timeout=None) -> Path`. It is idempotent per `run_id` (if `root/executions/<run_id>/done` exists, return it). It converts `harness_dir` with `convert.tree_to_draft`, calls `be.rollout`, and writes `deliverables/`, `trajectory.md` and `verdicts.json`.
    - The verdict file is named `outcome.json` and holds only the keys `status` and `failedChecks`. No verdict text may contain an [H] grader marker (`pass_rate`, `passed_count`, `deterministic_eval_*` and the like).
  - `delivered`, `trajectory`, `deliverable_text`, `deliverable_files`.
  - `validate_tree(tree)`: raises `ValueError` for any path outside the convertible set of [D] §6.2.
  - `score(run_dir, task_id) -> dict | None`: `{"n_passed": k, "n_criteria": n}`, or `None` when the result is ungraded or unavailable.
- `substrate.RustAgentSubstrate`:
  - `name = "rust"`.
  - `surface()`: a `SurfaceSpec` with `always_on=("systemprompt.md","tool_descriptions/tool_guidance.md")`, `always_on_max=24000`, `skill_dir="skills"`, `skill_name_rule="must_match"`, `autotrigger_file=None`, `subagent_requires_mode=False`, `plugin_dir=None`, `hooks_file=None` and `reject_empty_always_on=False`.
  - `materialise(tree, dest)` writes the draft.
  - `execute` and `read_trajectory` delegate to the adapter.
- `proposer.BeProposer(Proposer)`:
  - Construction: `BeProposer(spec, be=be, study_id=…)`.
  - It overrides `call(self, mission, context_dir, label, *, system="", timeout=None, max_attempts=None, harvest=None) -> Reply`.
  - It tars `context_dir` (rejecting leak globs) and calls `be.editor_session`.
    - For `label.startswith("select.")` or `"experience."`, it returns `Reply(label, text, ok=True, workspace=None)`.
    - For a stage label (`inv1.a1`, `c1.a1` and so on), it untars the returned tree into `Path(context_dir)/"harness"` and returns `Reply(label, text, ok=True, workspace=Path(context_dir)/"harness", cost_usd=charge or 0.0)`.
  - It appends each reply to `self._calls`.
  - A BE 402/412 raises `ProposerError`.
- `convert.py`, stdlib only:
  - `tree_to_draft(tree_dir) -> {"items": [...], "manifest": {...}, "diff": [...]}`. It follows the mapping in [D] §6.2.
    - `skills/<x>/SKILL.md` becomes a skill.
    - `systemprompt.md` becomes a prompt.
    - `tool_guidance.md` lines `active: a,b` and `deferred: c` give the narrowing lists.
    - `scripts/`, `plugin/` and `sub_agents/` give a diff entry `{kind: "code"}`.
    - Unknown paths give `{kind: "unknown"}`.
  - `experience_to_lesson(experience_md) -> dict | None`. It returns `cue`, `lesson`, `evidence` and `confidence` from the [H] `EXPERIENCE.md`.
- `worker.main()` loop, polling every 30 s:
  1. `preflight`.
  2. `triggers`.
  3. Lease the study.
  4. Reproduce with baseline rollouts on dev fixtures. If not reproduced, PATCH `unreproduced`.
  5. Run the cheap arms in `study_arms.ARM_ORDER` as release drafts through `rollouts`.
  6. If unresolved and the budget allows, call [H] `run_domain(family, dev_ids, 1, adapter=…, prop=BeProposer, selector_prop=<same>, runs_root=…, library_root=root/"library"/cellRef, modes=("agg",))`. Mode `seq` or k = 2 runs only if `remaining(budget)` covers it ([A] FR-LRN-05). An [H] abstention or an invalid tree means "no candidate", and the baseline stays.
  7. Take the adopted tree of the last task and the library lessons.
  8. Run holdout rollouts for baseline and candidate.
  9. Call `qualify.decide_evidence` with the external status `UNSUPPORTED_DOMAIN` registered by policy.
  10. POST the evaluation and the candidate.
  11. PATCH `done`.

- [ ] **Step 1: Write the failing tests** (`fake_be.py` is an `http.server` implementing the internal routes with scripted replies):
  - `test_convert_maps_components`, `test_convert_marks_scripts_as_code`.
  - `test_preflight_rejects_tools_and_keys`.
  - `test_execute_idempotent_by_run_id`, `test_no_grader_markers_in_evidence`.
  - `test_beproposer_stage_returns_workspace`.
  - `test_run_task_k1_agg_and_seq_through_fake_be`: [H] `run_task` with the real adapter and a scripted `BeProposer` completes with status `ok` for one fixture.
  - `test_h2_demo_unmodified`: runs `harness2-demo --output <tmp> --k 2` and asserts 2 tasks and 28 executions.
- [ ] **Step 2: Run** `docker compose -f deploy/docker-compose.yml --profile learn run --rm learner python -m pytest -q /app/tests`. Expected: FAIL. The [H] tests need Linux; `test_convert` and `test_preflight` also run on the host with `py -3.12 -m pytest learner/tests/test_convert.py learner/tests/test_preflight.py`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same commands. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): learner service on unmodified Harness² 6868817`.

