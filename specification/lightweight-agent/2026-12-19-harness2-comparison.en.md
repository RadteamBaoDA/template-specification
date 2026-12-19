# Harness² and the Rust lightweight agent — source guide and evaluation design

| Field | Value |
|---|---|
| Document ID | SPEC-LAGENT-001-H2 |
| Version | 1.1 (draft) |
| Date | 2026-12-19 |
| Audience | Agent client, worker, evaluation and platform engineers |
| Language | English is normative. Vietnamese translation pending owner approval |
| Status | Source study and proposed experiments. No runtime change approved |
| Change note | 1.1 (2026-12-19). Compare operational capabilities, record focused tests and select Rust client integration points. 1.0 (2026-12-19). Trace recursion, compare the Rust client and define validation across five workload families |

## 0. Conventions and recommendation

**Keep the Rust executor. Start by testing a short task contract, a small tool set and an independent check of the actual output.** Run recursive harness search offline on failures that recur across tasks. A single upstream step already schedules four complete executions. Spending that budget on every request needs evidence of better outcomes.

[H] identifies the [Harness² release](https://github.com/google-research/harness2/tree/6868817518876de8fd170c6a8354daca273b6191) at `6868817`. [R] identifies [rust-lightweight-agent](../../rust-lightweight-agent/) in this workspace at `fa77ce7`. Paths below are relative to those roots. Sections 1–4 describe the sources. Sections 5–8 are **(author's call)**. RFC 2119 MUST and SHOULD apply only to the proposed experiment. A rollout is one full attempt at a task, potentially many model calls.

## 1. Read the two loops separately

[R] `src/cli.rs::run_stdin_rpc` routes JSONL through `drive_rpc_session`. `src/harness.rs::Harness::prompt` processes submission hooks and prompt expansion. Follow `run_with_loop` into `src/agent/turn.rs`. The model streams a message, the host handles tool calls, results return to context and the loop continues or ends. A stop hook can request further work. The session holds conversation state. A successful terminal event alone cannot establish that a workbook opens or a patch fixes the bug.

[H] wraps **whole executions**. The solver produces work, the improver edits the environment that guides the solver, the selector chooses an existing output, and the reflector records what changed. A separate judge measures the result. Weights stay fixed.

```mermaid
flowchart TD
  T[Task and permitted inputs] --> B[k reference runs]
  L[Earlier same-domain experience] --> P
  B --> P[Propose general and domain edits]
  P --> V[Validate each harness tree]
  V --> X[Probe on the same task in fresh workspaces]
  X --> C[Compose from behavioral differences]
  B --> C
  C --> F[Execute composed harness]
  F -->|sequential next step with history| P
  F --> S[Select among k composed outputs]
  S --> A[Freeze chosen run and tree]
  A --> R[Reflect on observed effects]
  R --> N[Library for later tasks]
  A --> J[Separate grading and report]
```

### 1.1 Follow a task through the implementation

| Step | Source entry in [H] | Behavior worth preserving |
|---|---|---|
| Bind the task | `harness2/core/spec.py`, `BenchmarkAdapter`, `RunView` | Adapter owns task enumeration, domain, prompt, files, execution, deliverable extraction and scoring. RunView separates execution success and delivery, carries time and cost, and has no score. |
| Schedule | `harness2/core/schedule.py`, `run_sweep → run_domain → run_task` | Within a domain tasks are ordered. Independent domains can overlap. Reference executions can be shared across modes. Resume reconstructs earlier experience. |
| Propose | `harness2/core/recursion.py`, `_run_stage`, plus `core/context.py` and `core/prompts.py` under `harness2/` | INV seeks a transferable change, DOM uses domain cues. Editors see permitted files and execution evidence. They produce a modified harness tree and notes. |
| Validate | `harness2/core/tree.py`, `autotrigger`, `validate` and adapter validation | Repair missing skill triggers where possible, check structure and limits, reject grader verdicts. An invalid proposal gets one retry then inherits the current tree. Track unchanged trees separately from successful edits. |
| Probe and compose | `harness2/core/recursion.py`, both mode bodies | Run the modified trees on the original task. Compare trajectories and products against the reference. Compose a tree and execute it again. A plausible proposal alone supplies no evidence. |
| Adopt | `harness2/core/selection.py::selection_pool`, `assign_ids`, `schedule.py::_run_one_mode` | Pool contains only agg1…aggK or c1…cK. No reference, probes or abstention. At k=1 selection is trivial. Larger pools use shuffled anonymous labels. Sequential selection can pick an earlier composition. |
| Remember | `harness2/core/selection.py::reflect_adoption`, `harness2/core/library.py` | With successful selection and usable experience, store the adopted tree, rationale and lesson. Inspect INDEX.md and harnesses/&lt;task&gt;/EXPERIENCE.md. Scope by run, mode and domain. A lesson describes observed effects and can still be wrong. |
| Measure | `harness2/core/judge.py::judge_one`, `harness2/core/report.py` | Grade after adoption. Keep unscored cases distinct from a valid score of zero. |

### 1.2 Compute and an example

| Mode | Reference | Probes | Compositions | Dependency |
|---|---:|---:|---:|---|
| Parallel | k | 2k | k | Each composition sees the shared evidence pool |
| Sequential | k | 2k | k | Each round probes one INV and one DOM from the current tree, passes composition and history forward |

One mode schedules **4k rollouts + 3k improvement stages** before selection and reflection. Two modes sharing references schedule **7k rollouts** per task. Model turns, retries, rendering and grading add cost. Rust parallel tool batches operate inside one rollout. They cannot substitute for independent experiments.

**Observed demo.** [H] `harness2/demo.py` uses a scripted editor. On ledger-1 the base helper sums positive amounts only, returning 105.25. Removing that condition includes −20.10 and produces 85.15. Ledger-2 changes from 35.50 to 20.25. With both modes and k=2, the local run recorded 2 tasks done, 0 failed, 28 executions, 32 editor calls and one prior library entry per mode before ledger-2. This checks orchestration. The editor already knows the repair.

Native Windows failed at `fcntl.flock` in `schedule.py::_write_summary`. A process-local test replaced that lock with a one-byte `msvcrt.locking` lock and converted Path values to POSIX strings in `core.tree` for relative file keys. Lock substitution alone left the selector without a matching answer. The clone was unchanged. Linux locking, concurrent resume and model quality remain unverified.

## 2. What the harness can change

[H] `harness2/substrate/opencode.py::OPENCODE_SURFACE` caps the four always-on files together at **24,000 characters**. This is a validation ceiling, not a model token budget. `compose_prompt` advertises optional capabilities for WorkBuddy. JobBench uses workspace AGENTS.md and OpenCode resources. Codex has its own surface in `harness2/substrate/codex.py`. Check the installer for the selected executor before assuming any component is active.

| Harness² component | Current [R] mechanism and boundary | Proposed transfer |
|---|---|---|
| systemprompt.md | `src/agent/prompt.rs` assembles sections, `src/agent/instructions.rs` discovers project context | Put output path, constraints and completion check first |
| guardrails.md | `src/harness.rs::hooked_authorize` and workspace trust enforce host decisions | Keep non-negotiable rules outside editable prose |
| LongTermMEMORY.md | `src/session.rs` persists and compacts a session | Retrieve one reviewed lesson for a matching task and model |
| tool_descriptions/tool_guidance.md | `src/tools/mod.rs` registers tool schemas and tool_search | Start with required tools and one short usage example for difficult arguments |
| sub_agents/ | `src/agent/subagents.rs`, `run_delegated_subagent` in `src/harness.rs` | Disable by default in the small-model trial, measure a separate reviewer arm |
| skills/ | `src/agent/skills.rs` and Harness discovery limit advertised descriptions | Load one matching workflow on demand |
| scripts/ | `src/tools/shell.rs` and `src/mcp_client.rs` can reach installed helpers | Ship versioned converters and validators in the image |
| plugin/ | `src/agent/hooks.rs` and Harness Stop handling provide lifecycle hooks | Keep validation in the worker. No direct execution of generated plugins |

[R] `src/harness.rs` defines 200 default main turns and 25 delegated turns, context breakdown, automatic compaction and provider switching. These are separate from a total experiment budget. [R] `benchmarks/run-benchmark.mjs` uses scripted provider responses for runtime measurements. Those measurements cannot establish quality on professional tasks. No integrated Propose–Probe–Compose scheduler or five-family grading path was found in the inspected client.

## 3. Run the reference implementation

Use a disposable Linux environment, Python 3.12 and uv. Run from the pinned clone in a separate writable experiment copy. The first block needs no model credentials.

```bash
uv venv --python 3.12 .venv
source .venv/bin/activate
uv pip install -e '.[render]'
harness2-demo --output runs/demo --k 2
cat runs/demo/demo.json
```

For real runs add Node 20+, Google Cloud CLI, Pandoc and Poppler for LAB, and Docker Engine for WorkBuddy. Copy `.env.example` to `.env`, configure `GOOGLE_CLOUD_PROJECT`, `HARNESS2_SOLVER_MODEL`, `HARNESS2_IMPROVER_MODEL` and `HARNESS2_JUDGE_MODEL`, then run `gcloud auth application-default login` for the documented Vertex route. Shell variables override the file. The public WorkBuddy setup generates routes for a google-vertex/gemini… solver and bare gemini… judge. Rerun setup when either changes. A local Rust endpoint requires integration work.

**Before downloading WorkBuddy**, review the [Tencent territorial license](https://github.com/Tencent/workbuddy-bench/blob/main/LICENSE). Separate installation access from rollout access. The release leaves executor networking open and disables the Codex sandbox. Isolate solver and editor from credentials, host mounts, Docker socket, rubric files, grader logs and solution repositories. Enforce egress outside the agent, allowing only required services. Block public benchmark mirrors including Hugging Face and GitHub raw content. Keep the grader on a separate route.

```bash
# Install only the suites in scope and permitted for this environment.
harness2-setup jb
harness2-setup lab
docker info
harness2-setup wb

# Bash. Preview one task per domain for each family.
for bench in jb lab; do
  harness2-check --bench "$bench"
  harness2 --bench "$bench" --k 1 --mode parallel --max-tasks 1 --dry-run
done
for subset in office web code; do
  harness2-check --bench wb --subset "$subset"
  harness2 --bench wb --subset "$subset" --k 1 --mode parallel --max-tasks 1 --dry-run
done
```

For a paid pilot choose one installed domain from dry-run. Keep the run identity fixed. Example adapted from [H] `docs/BENCHMARKS.md` and `docs/EXPERIMENTS.md`.

```bash
export HARNESS2_RUNS_DIR="$PWD/runs/lab-pilot-01"
key=(--bench lab --k 1 --mode parallel)
harness2 "${key[@]}" --only-domains antitrust-competition --max-tasks 1
harness2-judge "${key[@]}" --bases
harness2-judge "${key[@]}"
harness2-report "${key[@]}"
```

Use `--bench jb` or `--bench wb --subset web` with a corresponding domain for another pilot. Keep subset, substrate (default OpenCode, `--substrate cx` for Codex), mode, k and seed identical through grading. Inspect task `summary.json`, chosen run directory and artifacts before comparing `base_judged.json` with `judged.json`. The report covers refined outputs only. Repeat the same command to resume. Start a fresh root for changed models or task selection. For complete coverage remove pilot limits and enumerate every installed task in each family.

## 4. Five workload contracts

The first two columns describe [H] `docs/BENCHMARKS.md` and `harness2/benchmarks/{jobbench,lab,workbuddy}.py`. The last column proposes solver-visible checks **(author's call)**. A check can detect a broken artifact without certifying its substantive quality.

| Family and library domain | Actual grading boundary | Rust workflow and independent preflight |
|---|---|---|
| JobBench professional work, occupation | Task materials and requested professional products. Upstream weighted rubric, isolated from the improver. Record the dataset revision in dataset/main/.harness2-download.json. | Inventory input files and required outputs. Extract tables with source coordinates, calculate with typed helpers, reconcile totals and reopen each requested file. Flag a missing attachment or a unit mismatch. |
| LAB legal work, practice area | `_task_json` removes criteria. Use the data room and task instructions. Report Partial and All-pass separately. | Index documents by stable ID, page and clause. Retrieve exact passages for each issue, draft with pinpoint references and check quoted text against the source. Flag missing support and conflicting amendments for human review. |
| WorkBuddy office, category | Documents and spreadsheets on disk, rubric grading | Use a format-aware writer. Reopen files, recalculate formulas in a compatible engine, inspect broken references, render and check clipped content. Record missing render capability separately. |
| WorkBuddy web, category | Working page or application, LLM judge | Build and serve in the isolated workspace. Run browser actions for requested flows, inspect console errors and screenshots at requested sizes. `src/tools/web_fetch.rs` retrieves content. Browser execution needs an additional runner or MCP tool. |
| WorkBuddy code, role | Diff against a real repository, rule-based grading | Reproduce the symptom, locate the responsible code, edit, run relevant public tests and review the diff. Detect changes outside the requested scope. Keep hidden tests outside the solver workspace. |

Each WorkBuddy rollout uses a fresh benchmark container. Read the verifier's `score.json` only on the evaluation side. `score_from_payload` checks reward, overall, test_pass_rate, then the passed/total ratio. Missing results stay unscored. Do not pool these scores with legal All-pass or professional rubric points.

[H] README reports maximum gains of 4.5 points on JobBench, 11.8 percentage points on LAB Partial and 11.5 points on WorkBuddy across configurations involving GLM-5 and Gemini 3.5 Flash. These maxima provide no per-subset guarantee or measured effect for a small Rust-hosted model.

### 4.1 Which implementation should the Rust client use?

**Decision criteria (author's call).** Preserve correct outputs, permissions and recoverability first. Among alternatives meeting those constraints, prefer higher held-out quality under the same compute ceiling, then lower p95 latency, peak memory and maintenance cost. Until comparable runs exist, the decisions below express architectural fit. Harness² delegates execution to OpenCode or Codex. Their capabilities cannot be attributed to the Python optimizer alone.

| Capability | [R] operational behavior | [H] operational behavior | Choice for the Rust client and reason |
|---|---|---|---|
| Distribution and interaction | Native CLI, JSONL, streaming, cancellation and reconnect | Linux research runner, external executor and separate setup per suite | **Rust** for interactive delivery. Keep the experiment installation off client machines. |
| Prompt and skill loading | Trusted instruction discovery, skill metadata and prompt assembly | Editable tree with structural checks, triggers and a character cap | **Rust loader + H validation ideas**. Check skill references before activation and use model-specific token limits. |
| Tool visibility | Explicit allowlist, deferred schemas and tool_search | Editor changes tool guidance and scripts, executor supplies actual tools | **Rust**. Try the current flags before adding a router. Small models may fail to discover hidden tools. Measure missed calls alongside saved tokens. |
| Planning and delegation | update_plan and bounded delegate_agent within a run | INV and DOM probe different harnesses on the same task | **Rust** for task steps. Use **H** for comparing strategies offline. Parallel probes duplicate work and require independent workspaces. |
| Context pressure | Compaction, truncation, usage and context inspection | Materialized trajectories, candidate products and full adopted trees | **Rust** for active context. Keep **H** evidence on disk with excerpts and stable references. Loading whole trajectories risks crowding out the task. |
| Authorization and extension | Host permissions, trust, hooks and wrapper configuration | Editable scripts and plugins, unrestricted network by default | **Rust with explicit restrictions**. Run reviewed helpers in isolation. Neither default configuration alone enforces the required boundary. |
| Retry and completion | Provider retries and up to three blocking Stop continuations | One correction for invalid proposals, then inherit the current tree | **Rust** for a targeted repair. **H** for validating edits. Neither retry mechanism proves an output meets the task. Add an independent checker. |
| Selection and rollback | No general comparison of alternative deliverables found | Anonymous finals-only selection excludes the base | **New worker decision**. Keep an immutable original, recheck the repair and allow rollback. Use H selection only for faithful reproduction. |
| Recovery after interruption | Session store and reconnect restore conversation or events | Input and harness fingerprints guard experiment reuse | **Both**. Reattach through Rust. For artifact reuse require matching prompt, files, model, policy and harness. Reject missing identity on the product path even where H accepts older records. |
| Experience | Session history and project instructions | Per-domain adopted trees and evidence-backed lessons | **H concept, Rust consumption**. Review offline, isolate tenant data, inject a short matching lesson. Test negative transfer on another domain. |
| Measurement | Scripted RPC workload and runtime tests | Task adapters, isolated judging and base-versus-selected results | **H** for outcome quality and **Rust** for runtime telemetry. Keep model costs, failed tasks and ungraded cases visible. |
| Continuous improvement | Existing runtime can execute a configured workflow | Propose, probe, compose and reflect across tasks | **H offline**. Promote a versioned workflow only after held-out gains. Retain the previous version for rollback. |

**What the evidence supports.** [R] benchmarks/BENCHMARK.md records 9.17 ms RPC readiness and 7.23 MiB idle working set in its Windows study against a TypeScript reference with a mock provider. These historical values exclude real inference and do not measure Harness². [H] quality gains in §4 use different executors and models. Neither establishes a direct speed or accuracy winner.

### 4.2 Focused checks on this checkout

| Environment | Result | Interpretation |
|---|---|---|
| Windows, [R] cargo test --locked --offline with seven selected integration suites | 86 passed. hooks 8, interactions_permissions 23, plan 6, session_store 11, skills_instructions 31, tool_execution 6, trace_manifest 1 | Reuse these mechanisms. The Stop test covers the three-continuation cap. These tests do not evaluate generated products. |
| Windows, [H] test_stage_retry, test_task_input_identity, test_baseline_judge | Native runs encountered path separator and fcntl issues. With the process-local adaptations in §1.2, 1 + 14 + 5 tests passed | Evidence for retry, input identity and valid-zero handling under adaptation. No claim of native Windows compatibility. |
| Windows, [H] test_proposer_failures and test_proposer_session_errors | Both suites failed on native Windows. Observed fixture process launch error WinError 193 and unexpected exception statuses | Rerun these suites on supported Linux before trusting editor failure recovery. The Windows errors cannot rank model quality. |

[Evidence paths] [R] src/tools/mod.rs (with_deferred_tools, deferred_names), src/harness.rs (follow_up), src/agent/hooks.rs (MAX_STOP_CONTINUATIONS), tests/hooks.rs and tests/session_store.rs. [H] harness2/core/schedule.py (_task_inputs, _resume), harness2/core/runmark.py and tests/test_task_input_identity.py.

### 4.3 First deployment experiment (author's call)

1. With the same model and tool permissions, compare existing Rust defaults, explicit task-specific tools, and the same allowed tools with deferred schemas. Capture get_context_breakdown before the first turn, actual provider usage, tool discovery failures, delivered outputs and latency. Keep essential tools immediately visible if discovery regresses.
2. Add one reviewed skill and one output check per family from §4. On a failed check, try one repair on a copy. Count extra inference and regressions separately. A Stop hook may request follow-up. A worker owns the final acceptance decision even when the hook is skipped or exhausted.
3. For recurring errors, use [H] on development tasks to compare edited workflows with the best single-pass Rust configuration and a repeated-base control. Ship only the reviewed change. If no gain survives §6.1, keep the simpler configuration for that family.

## 5. Integration design (author's call)

### 5.1 Keep orchestration outside the client

```mermaid
sequenceDiagram
    participant W as Evaluation worker
    participant A as Rust run --rpc
    participant T as Isolated tools
    participant V as Artifact checker
    participant J as Private judge
    W->>A: Fresh workspace, scoped tools, model and task contract
    A->>T: Read, transform, write
    T-->>A: Bounded observations
    A-->>W: Events, usage and terminal state
    W->>V: Snapshot and public requirements
    V-->>W: Check IDs and evidence locations
    opt Recoverable failure and remaining budget
      W->>A: One targeted repair on a copy
      A-->>W: Revised output
      W->>V: Recheck all requirements
      V-->>W: New findings
    end
    W->>J: Frozen chosen output only
    J-->>W: Evaluation store only
```

**FR-H2-01.** The evaluation worker MUST enumerate the upstream task list per family and pin the dataset revision, domain, task ID, input hashes, image, model revision, harness digest, seed and policy. Each independent rollout MUST get a fresh workspace, user configuration directory and session. Copy only allowed task files. Preserve input hashes and collect the requested deliverables from the adapter's expected location.

**FR-H2-02.** Start the existing binary in `run --rpc` with explicit `--cwd`, `--agent-dir`, `--tools`, `--max-turns`, `--context-window`, `--max-tokens` and model settings. Disable untrusted instructions, skills and MCP discovery or stage only reviewed resources. Explicitly configure permissions because local run defaults to bypass. Use external isolation even with permissions enabled. Send one JSONL request such as the following.

```json
{"id":"ledger-1-base","type":"prompt","message":"Read ledger.csv. Sum signed amounts. Write answer.txt with Total and two decimal places. Reopen the file and check the sum."}
```

Correlate the RPC response and wait for the terminal agent event. Record tool failures, cancellation, length limits, usage and whether output exists. An acknowledgement alone MUST NOT count as completion. Treat a lost stream as incomplete and quarantine partial writes. Use [R] `src/cli.rs`, `src/wss_stream.rs` and `benchmarks/run-benchmark.mjs` for protocol fixtures.

**FR-H2-03.** For an upstream comparison, add a separate experimental executor binding in a writable fork. Map validated components to Rust prompt sections, reviewed skill files and allowlisted helper IDs. Preserve adapter discovery, expected output layout, trajectory extraction and grading. JobBench and LAB need their launch paths adapted. WorkBuddy needs a Rust-capable runner inside its container and compatible model routing. First round-trip a known fixture per family through extraction and grading. Label unsupported components and any grading deviations. A provider URL swap alone cannot implement this binding.

### 5.2 Small-model policy

**FR-H2-04.** Before solving, reserve output and observation space. Compute available input as model context minus output reserve, observation reserve and safety margin. Count system text, tool schemas, task and attachments with the model tokenizer where available. If too large, drop optional examples and experience, then retrieve relevant input slices with stable source IDs. Keep the task, safety rules and required output contract intact. If still too large, return a capacity failure. Recheck after compaction.

**FR-H2-05.** Start with one selected workflow and no delegation. Make the next step explicit through a small checklist of inputs, required actions, deliverables and checks. Use deterministic helpers for arithmetic, conversion, rendering and tests. Bound tool results to an excerpt plus a path or source span. On repeated identical failures with unchanged inputs, stop retrying that action and report the blocker. Count helper and child costs in the same task budget.

**FR-H2-06.** Freeze the first output. If a public check fails, supply the check ID, observed value, expected constraint and location for at most one repair. Accept the repair only if it fixes a failure, introduces no new failures and satisfies all mandatory checks. Otherwise preserve the first snapshot and flag unresolved failures for review. Never auto-publish a failing artifact. For the reference arm preserve upstream finals-only selection exactly. The repair arm is a distinct experiment.

**FR-H2-07.** Run offline proposals only on development data. Store the failure cue, changed component, observed before/after evidence and provenance. Reject executable edits, new privileges, raw client data and grader material. Review and version a lesson before reuse. Scope by tenant, family, domain, model revision and workflow version. Retrieve at most one matching lesson, log its ID and allow rollback by digest. Keep the held-out library frozen.

**NFR-01.** Enforce aggregate wall time, model token and tool limits across solver, retries, editor, selector, reflection and children. Set limits before each comparison. Stop new work when exhausted, cancel outstanding processes and record the reason. Charge judge cost separately.


## 6. Reuse map, delivery and acceptance

| Phase | REUSE | CHANGE | NEW and exit evidence |
|---|---|---|---|
| 0. Baseline | Rust RPC, usage, existing suite adapters | Launch and artifact staging in experiment copy | Task manifest and one graded fixture per family with a negative control |
| 1. Single pass | Prompt sections, skills, tool registry, session limits | Narrow visible tools and context per family | Five checkers or reviewed external tools, failures localized to source or artifact |
| 2. Repair | Same executor and original snapshot | Feed back public findings once | Paired quality and cost report with rollback checks |
| 3. Offline search | Reference recursion, judge and reporting semantics | Bind Rust and restrict editable components | Frozen lesson set, leakage audit and held-out comparison |

### 6.1 Experiment matrix

1. Inventory every task, stratify by domain, split by source or related task group before learning and record exclusions. Use [H] `scripts/split_tasks.py` as a starting point. Audit near duplicates across splits. Run the full suite separately for coverage, keeping development scores out of held-out claims.
2. Choose at least two tool-capable small checkpoints, for example one 3–4B and one 7–8B model if available. Record exact weights, quantization, inference server, chat template, context, sampling, hardware and tool-call parser. Test a valid tool call, malformed arguments and tool-result continuation before admission. Keep solver and improver on the same checkpoint for the primary comparison. Report stronger-editor runs separately.
3. Compare A current Rust, B scoped workflow, C B plus checked repair, D C plus a frozen reviewed lesson, and E reference-style recursion with k=1 then k=2 in each mode. For E report any Rust surface restrictions and a separate untouched upstream control where supported. Run a repeated-base control with the same compute ceiling and public selector to estimate the effect of extra attempts. Never pick the best by oracle score.
4. Pair by task and seed. Hold inputs, judge version, tool access ceiling, network, environment and total budgets fixed. Report both quality under a common ceiling and full cost of uncapped reference configurations if measured. For online library growth use a separate ordered stream with identical task order and cold starts. Keep this result separate from frozen holdout.
5. For each family report assigned, attempted, delivered, graded, unscored and failed counts by reason. Coverage = graded / assigned. On jointly graded tasks average repeated seeds per task, then compute mean paired difference and a 95% paired bootstrap interval resampling tasks within domain. Report LAB Partial and All-pass separately. Compare k references by their task mean. Include p50/p95 latency, input/output tokens, peak memory, cost per assigned task, invalid calls, repair rate and regressions. Report a sensitivity analysis counting missing results at score bounds separately from official scores.
6. Claim improvement across all five only when each predeclared primary metric improves with a positive lower confidence bound, coverage does not fall, no isolation failure occurs and the agreed cost and latency limits hold. Use simultaneous intervals for the five claims, for example 99% individual intervals for a Bonferroni family bound of 95%. Use LAB Partial as primary and report All-pass regressions explicitly. Otherwise report results by family as improved, regressed or inconclusive. No measured threshold or winner exists yet.

### 6.2 Acceptance tests

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | Two ledger tasks and both modes at k=2 | Run the deterministic demo from an empty root | 28 executions, both tasks complete and task two sees one earlier entry per mode |
| AC-02 | A fake rubric marker only in private grader files | Capture solver, editor, selector and reflection inputs | Marker absent from all inputs and library entries, denied access recorded |
| AC-03 | A missing professional attachment, unsupported legal quote, broken formula, dead web control and failing code test | Run the respective public checkers | Each returns a specific finding and location, a corrected fixture clears it |
| AC-04 | A valid original and a worse composed output at k=1 | Compare reference and production policies | Reference adopts its sole final, production preserves the valid original |
| AC-05 | Exhausted task budget or disconnected executor | Attempt repair and resume | No new work on exhausted budget, no partial output promoted, no duplicate lesson |
| AC-06 | One valid zero and one unavailable verifier result | Aggregate grades | One scored zero, one unscored, coverage 1/2 |
| AC-07 | Different tenants or a held-out task | Retrieve experience and attempt a write | No cross-tenant read, no held-out write and no change to the frozen digest |

## 7. Risks, decisions and open points

- **D-1.** Keep Python benchmark tooling outside the shipped Rust binary. Reuse the worker isolation model of SPEC-AGSBX-001 where available. Disable experimental adaptation by default.
- **D-2.** Prefer single-pass checks first. Full recursion multiplies inference, while a stronger editor can hide solver weaknesses. Compare both costs and quality before enabling it.
- **AR-1.** Never feed hidden grader output back into repair, selection or memory. Never install a task-generated script, hook or plugin into a shared client.
- **Q-1.** Which checkpoints, devices, context windows and per-family service limits define acceptable small-model operation? Freeze these before paid evaluation.
- **Q-2.** Which WorkBuddy use rights, judge routes and document conversion services are available? Mark blocked families explicitly.
- **Left to the builder.** Choose the container launcher, supported renderers and evidence retention period under platform policy. Prove artifact and scoring compatibility before interpreting quality differences.

## 8. Reference map and evidence limits

- [H source](https://github.com/google-research/harness2/tree/6868817518876de8fd170c6a8354daca273b6191/harness2) · [Setup](https://github.com/google-research/harness2/blob/6868817518876de8fd170c6a8354daca273b6191/docs/SETUP.md) · [Benchmark guides](https://github.com/google-research/harness2/blob/6868817518876de8fd170c6a8354daca273b6191/docs/BENCHMARKS.md) · [Experiment guide](https://github.com/google-research/harness2/blob/6868817518876de8fd170c6a8354daca273b6191/docs/EXPERIMENTS.md).
- [R architecture](../../rust-lightweight-agent/ARCHITECTURE.md) · [Harness](../../rust-lightweight-agent/src/harness.rs) · [Turn loop](../../rust-lightweight-agent/src/agent/turn.rs) · [CLI](../../rust-lightweight-agent/src/cli.rs) · [Runtime benchmark](../../rust-lightweight-agent/benchmarks/BENCHMARK.md).
- Upstream suites linked by [H] · [JobBench](https://github.com/Job-Bench/job-bench-eval) · [LAB](https://github.com/harveyai/harvey-labs) · [WorkBuddy](https://github.com/Tencent/workbuddy-bench).
- Evidence covers pinned source inspection and the adapted deterministic demo only. Docker Engine was unavailable. No benchmark datasets were installed, no live model or judge was invoked and no Rust adapter or product change was implemented.
