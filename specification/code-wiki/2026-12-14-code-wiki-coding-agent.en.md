# SRS — Code Wiki written by a coding agent

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-CA |
| Version | 0.1 (draft) |
| Date | 2026-12-14 |
| Audience | Product owner, BE, worker, platform and security engineers, implementation agents |
| Language | English is normative. Vietnamese translation pending owner approval |
| Status | Proposed opt-in generation mode for SPEC-CWIKI-001 v1.8. Disabled by default. Builds on SPEC-AGSBX-001 v1.0 |
| Change note | 0.1 (2026-12-14). First draft after the opencode experiment of §2 |

## 0. Conventions

MUST, SHOULD and MAY follow RFC 2119. Requirement IDs are local: `FR-<AREA>-nn`, `NFR-nn`, `UI-nn`, `AC-nn`, decisions `D-n`, open points `Q-n`, anti-requirements `AR-n`. CW = [Code Wiki](2026-12-09-code-wiki-design.en.md) (SPEC-CWIKI-001). SB = [Agentic Sandbox](../source-code-understanding/2026-12-07-agentic-sandbox-design.en.md) (SPEC-AGSBX-001). AG = [Sandboxed generation](2026-12-14-code-wiki-agentic-pipeline.en.md) (SPEC-CWIKI-001-AG). EVAL = [Evaluation](2026-12-13-code-wiki-evaluation.en.md) (SPEC-CWIKI-001-EVAL). SP = [Skill packs](2026-12-09-code-wiki-skill-packs.en.md). GA = [Generation algorithms](2026-12-09-code-wiki-generation-algorithms.en.md) (SPEC-CWIKI-001-GA). Proposals not backed by measurement are marked **(author's call)**. Claims not confirmed by reading source or by a run are marked **(unverified)**.

Terms. **Classic mode**: the CW pipeline S0–S11 (facts, summaries, plan, stateless writer calls, validation). **Agent mode**: this document. A coding agent (opencode, optionally Claude Code) runs once per repo and profile inside an SB sandbox. Its inputs are the snapshot, the code graph, skills and an instruction file, and it writes a folder of Markdown pages. The worker then validates the folder and publishes it through the CW publication path. **Bundle**: the agent's output folder.

## 1. Decision and scope

Add agent mode as a second, opt-in way to produce the CW **developer** profile (`wiki@1`). Keep the read side unchanged: pages land in the same `wiki_page`, `cw_chunks` and publication pointer, so chat, search, the read contract (CW §15) and exports do not know which mode wrote a page. Classic mode stays the default and the only mode for the functional profile until §2 shows otherwise.

| Existing constraint | Delta proposed here (owner approval required) |
|---|---|
| CW FR-GEN-70 forbids tool loops and conversation state | Agent mode is a declared exception for the writing step only. Validation, repair decisions, evaluation (L1/L2 judges) and publication stay worker-owned and stateless |
| CW D-6 defers agents | Lifted for agent mode only, behind the per-repo setting of FR-CA-01 |
| SB is interactive (sessions, chat UI, 30 min idle stop) | Add a **batch session kind**: no user chat, no idle phase, job deadline instead of idle stop. Same image, bridge, LLM proxy, egress and scanning |
| SB D-14 allows every agent action | Batch wiki sessions use the narrower permission set of FR-CA-12 |
| AG ports a constrained Rust agent | Agent mode competes with AG for the same goal. §2 compares agent mode with classic mode only: AG has no end-to-end result yet (its RA-10 and gates G1–G4 are open). Q-1 asks the owner which to pursue |

- AR-1. The agent never publishes, never writes PostgreSQL, OpenSearch or S3 directly, and never sees provider, database, Git or storage credentials.
- AR-2. No unsandboxed fallback. No internet. No shell, package install, build or test execution in a wiki session.
- AR-3. No page is published that failed validation (FR-CA-20) or that cites a range outside the pinned snapshot (CW AR-1).
- AR-4. A confidential or restricted workspace never uses a model that is not `locality: local` (CW FR-LLM-05). If no local model passes qualification (FR-CA-16), agent mode is unavailable for that workspace, with no silent switch to another model.

## 2. Evidence: experiment of 2026-12-14

One repo slice, the developer profile, run with both modes. This is a feasibility check and not acceptance evidence: EVAL FR-EVAL-42 asks for at least three generations per arm on unseen snapshots, and the API budget stopped this experiment after four agent runs (§2.3).

### 2.1 Setup

- Source: Umwelt-OS at `31d120c`, the audited slice of CW Appendix B.7 (`core/auth`, `modules/goals`, `modules/tasks`, `apps/web/src/modules/{account,goals,tasks}`, `apps/web/locales/en-us`). Human docs (`docs/`, `specs/`, root and nested `AGENTS.md`/`CLAUDE.md`, README, `.agents/`, `.claude/`) were removed from the agent's copy so it could learn only from code.
- Classic arm: run slice19 (engine v2, deepwiki-open fork `7c196bd`), Claude Haiku 5.5.
- Agent arms: opencode 1.18.27 CLI `opencode run`, models through OpenRouter. Tools: read, glob, grep, list and write. Bash and web were denied. The code graph was the gitnexus 1.6.12 MCP, standing in for the SB codegraph; the two are not proven equivalent **(unverified)**. Each run got an instruction file with the page plan and output contract (the same 10 content pages and H2 sections as slice19) and two skills (grounded writing, code-graph use). The coverage-checklist arm also got the checklist that FR-CA-06 `wiki-coverage` now specifies. Runs 1 and Gemma also loaded the operator's personal opencode skills, which were unrelated tool skills and were not used. Later runs isolated the home directory.
- A repeat of run 1 stopped after one page and could not be continued once the API budget ran out. It is not scored, but it counts in finding 3.
- Continuation harness: when the agent stopped before the contract was met, the operator re-prompted with `--continue` and the number of missing pages (FR-CA-14).
- Scoring: `check_citations.py --commit 31d120c` (lexical) and a C/W/V hand audit with the slice19 method (EVAL FR-EVAL-42; unit = sentence, table row or diagram edge). The slice19 audit was a human-led review. The agent audits were done by an independent Opus 5.5 reviewer, and every W was rechecked against source.
- Evidence: [references/agent-experiment/](references/agent-experiment/) (workspace template, bundles, citation reports, audits).

### 2.2 Results

| Measure | Classic slice19 (10 content pages) | Agent Haiku, run 1 | Agent Haiku + coverage checklist (stopped at 5/10) | Agent Gemma 4 26B A4B |
|---|---:|---:|---:|---:|
| Pages delivered / prompts needed | 10 / — | 10 / 1 | 5 / 2, budget exhausted | 10 / 7 |
| Pages with zero citations | 5 index pages | 0 | 0 | 10 (all fail CW AR-2) |
| Scored units n | 921 | 412 | 230 | 108 |
| Correct C | 90.2 % | 93.0 % | 97.8 % | 75.9 % |
| Contradicted W | 0.98 % (9) | 0.24 % (1) | 0.87 % (2) | 6.5 % (7) |
| Vague V | 8.8 % | 6.8 % | 1.3 % | 17.6 % |
| Citations: count, file valid, range valid | 922, 100 %, 100 % (15 pages) | 391, 100 %, 100 % | 262, 100 %, 100 % | 0 |
| Citations with a line range | 86.3 % | 100 % | 100 % | — |
| Backticked names supported (lexical) | 92.2 % | 96.3 % | not computed | — |
| Words | 13.8 K (15 pages) | 5.7 K | 3.6 K (5 pages) | 1.3 K |
| Wall time | 187 s | 444 s | about 6 min of agent work | 89 min over 7 prompts |
| Tokens | 101 calls, 241 K in, 51 K out | 5.16 M cache read, 0.33 M cache write, 63 K out, 41 K reasoning | 7.33 M cache read, 52 K out, 25 K reasoning | 1.55 M in, 5.67 M cache read, 7 K out |
| Cost (OpenRouter) | not metered | USD 0.69 | USD 1.17 | USD 0.41 |
| Engineering to reach this quality | about 15 tuning waves (L–Z5) | one instruction file, two skills | + one checklist | same as run 1 |

Same five component pages compared directly (core-auth, goals, tasks, web account, web goals):

| Run | n | C | W | V |
|---|---:|---:|---:|---:|
| Classic slice19 | 469 | 92.5 % | 0.85 % (4) | 6.6 % |
| Agent Haiku, run 1 | 184 | 98.9 % | 0 % | 1.1 % |
| Agent Haiku + coverage checklist | 230 | 97.8 % | 0.87 % (2) | 1.3 % |

### 2.3 Findings

1. **Accuracy with a capable model.** The agent wrote at most as many wrong statements as the tuned pipeline, with no tuning waves. The recurring classic W kinds (false exclusivity, inverted handler roles, misattributed calls, run meta, broken text) did not appear. The agent W were enumerations and inventories: "six fixed codes" (there is a seventh fallback), "13 route handlers" (there are 15), and an import claim made for two files that holds for one. Counts and inventories therefore need the targeted verify of FR-CA-20 step 5.
2. **Coverage is the main gap and responds to instructions.** Run 1 wrote about 45 % of the classic volume. It missed agent tools, seeding, schemas, guard tables and most web screens, but it added facts the classic wiki lacks: process topology, the real `Settings` table, error codes, the order of checks in each flow, and Redis key shapes. The coverage checklist raised units on the same pages by 25 % and covered agent tools, seeding and every web screen, with W still under 1 %. It also dropped some run-1 detail (error catalogue, key shapes). Neither agent run matched the classic volume.
3. **The agent stops early.** Three of four agent runs ended before meeting the contract: one asked the absent user whether to continue, one exited during a write, and Gemma ended its turn after reading the instructions. A continuation harness and a non-interactive auto-answer (SB §7.3) are mandatory (FR-CA-14).
4. **Small models fail.** Gemma 4 26B A4B, as a stand-in for the CW default local model class, needed 7 prompts and 89 minutes. It wrote no citation, and its W were invented features (task assignment, real-time updates, "geospatial", "hierarchical goals"). Agent mode is not usable with this model class, so confidential workspaces that are limited to local models stay on classic mode or AG (AR-4, FR-CA-16).
5. **Cost and context.** A capable model costs about USD 0.07–0.23 per page here, mostly in cheap cache reads, and needs a long context window: the conversation is resent every step. Classic mode is bounded by design and runs on 16 K–64 K windows (CW §9.8).
6. **Not yet shown:** repeatability (only one complete capable-model run), a second repo, the functional profile, and the SB codegraph instead of gitnexus. P0 (§13) covers these.

## 3. Architecture and request path

```mermaid
flowchart LR
    FE[Wiki settings and run monitor] -->|HTTPS, SSE| BE[BE run API]
    BE --> Q[(PostgreSQL run, job)]
    Q --> W[Worker]
    W -->|repo.import, graph input| SNAP[(Snapshot and graph)]
    W -->|repo.agent_write| SBX[SB batch sandbox: opencode]
    SBX -->|/agent/llm/v1| PX[BE LLM proxy]
    PX --> LLM[Model via LiteLLM]
    SBX -->|bundle upload, scanned| S3[(S3 staging)]
    S3 --> V[Worker: repo.agent_validate]
    V -->|re-prompt with problems| SBX
    V --> P[repo.publish, unchanged]
    P --> OS[(OpenSearch cw_chunks)]
    P --> Q
    P --> E[repo.evaluate, unchanged]
```

- FR-CA-01. Setting `generation.mode` per repo and profile: `classic` (default) or `agent`. Only a workspace admin can change it. `agent` is accepted only for profiles listed in `generation.agent_profiles` (default `[wiki@1]`) and only when a qualified model exists for the workspace classification (FR-CA-16). The run stores the resolved mode at admission (CW FR-RUN-03 semantics).
- FR-CA-02. Jobs in agent mode: `run.admit` → `repo.import` → `repo.detect` (packs and presets, used to pick skills) → `repo.agent_plan` (cpu: page plan, §4.2) → `repo.agent_write` (sandbox) → `repo.agent_validate` → `repo.publish` → `repo.evaluate` → `run.finalize`. Summaries, System Brief and LLM planning are not run. `repo.facts` (cpu) runs only to feed the coverage check of FR-CA-21. The jobs reuse CW FR-JOB leases, fan-in, cancellation, retries and one-active-run rules.
- FR-CA-03. `repo.agent_write` provisions one SB sandbox per (run, repo, profile) through the SB host scheduler, and reuses SB placement, quotas, orphan reaping and egress (SB §6). Batch sessions count against a separate deployment batch cap (default 1) and MUST NOT evict an interactive session (AG FR-ISO-03).

## 4. Inputs given to the agent

### 4.1 Workspace layout in the sandbox

| Path | Content | Mode |
|---|---|---|
| `/workspace/src/` | Redacted snapshot of the repo at the run commit (CW FR-IN-01 redacted copy). Human documentation folders listed in `generation.agent_exclude` (default `docs/`, `specs/`, `**/AGENTS.md`, `**/CLAUDE.md`, `.agents/`, `.claude/`) are removed **(author's call)** | read-only (SB FR-IMG-10) |
| codegraph index | Index of the same snapshot, served by `codegraph serve --mcp` (SB FR-IMG-03). The builder MUST confirm that it answers callers, callees, imports and routes (see Q-3) | read-only |
| `/workspace/skills/` | Platform skills of FR-CA-06 plus the `skill_md` of each detected pack (SP §2, CW §19 `pack.skill_md`) | read-only |
| `~/.config/opencode/AGENTS.md` | Instruction file of FR-CA-05 | written by the bridge |
| `/workspace/out/wiki/` | Bundle | the only writable path |

- FR-CA-04. The bundle never leaves the sandbox except through the bridge upload of FR-CA-14. Nothing under `/workspace/src` is exported (SB FR-IMG-10).

### 4.2 Page plan

- FR-CA-05. The worker builds the page plan before the agent starts. Page keys, titles and required H2 sections come from the profile outline slots and the detected components, using the template titles of the CW planner fallback (CW §8, FR-GEN-28) with no LLM call **(author's call)**. Topic pages (CW pass A) are out of scope for this release. The worker writes the plan, the scope folders and the output contract (§5) into the instruction file, followed by the SB platform rules (SB §7.3). The agent MUST NOT add, rename or drop pages in this release. A plan that the agent cannot fill shows up as a failed page, never as a silent omission. Fixed keys keep navigation, incremental update and evaluation joins stable.

### 4.3 Skills

- FR-CA-06. Platform skills, versioned with the image:

| Skill | Content (from the experiment, §2) |
|---|---|
| `wiki-grounded-writing` | Citation format and placement, cite only lines read in the session, the truth rules (subject, exclusivity proof, exact identifiers, complete counts), no meta text, no filler, verification pass |
| `wiki-codegraph` | Which code-graph tool answers which question, "a missing edge is not proof of absence" |
| `wiki-coverage` | Read every non-test file of a component before writing it. Per page type, the items that must be covered (routes, tools, public API, schemas with limits, guards, seeding and erasure hooks, web screens and their API hooks). Final gap check against file lists |

- FR-CA-07. Pack skills give stack-specific hints (SP §2). They MUST NOT relax the platform rules. When a pack rule conflicts with a platform rule, the platform rule wins and the conflict is logged.

## 5. Output contract

- FR-CA-08. Folder `/workspace/out/wiki/`:

```text
wiki/
  manifest.json
  <page_key>.md        # one per planned page; page_key slashes become "--"
```

```json
{
  "contract": "cw-agent-bundle/1",
  "repo": "<repo name>",
  "commit": "<full sha>",
  "profile": "wiki@1",
  "pages": [
    {"key": "overview", "title": "Overview", "file": "overview.md"}
  ]
}
```

- FR-CA-09. Each page is UTF-8 Markdown without raw HTML, images or front matter. It starts with `# <title>` and has the planned H2 sections in order. At most two Mermaid diagrams. Size ≤ 64 KiB per page and ≤ 4 MiB per bundle **(author's call)**.
- FR-CA-10. Citation form: `[<path>:<a>-<b>](codewiki://<repo>/<path>#L<a>-L<b>)` on a `Sources:` line directly under the paragraph, list item or table it supports, with `; ` between citations. The worker MAY rewrite links to the commit-pinned web URL at publish time (CW FR-PUB-02). Internal links use `[Title](<page_key>)`.

## 6. Agent runtime

- FR-CA-11. Agent: opencode at the SB-pinned version (SB D-16, FR-IMG-02), started by the bridge in non-interactive mode with the first prompt "Generate the wiki as the instruction file specifies, then stop." Claude Code is an optional second adapter only after Q-2 is decided.
- FR-CA-12. Permissions for batch wiki sessions, written by the bridge and replacing the SB interactive set: `read`, `glob`, `grep`, `list` allowed on `/workspace/src/**` and `/workspace/skills/**`; `edit`/`write` allowed only on `/workspace/out/**`; `bash`, `webfetch`, `websearch` denied; MCP limited to `codegraph`. No `rag` MCP: KB content is not wiki evidence (AG FR-PIPE-01). The bridge auto-denies any permission request outside this set and logs it (SB §7.3 auto-answer rule).
- FR-CA-13. Model access goes through the SB LLM proxy (SB FR-LLM-01..08), with a run-scoped token instead of a session token, revoked when the job ends. Usage is recorded per run through SPEC-TOKDASH-001 with role `agent_writer`.
- FR-CA-14. Completion. When the agent stops, the bridge lists `/workspace/out/wiki/`, checks the contract shape (manifest parses, every planned page file exists) and uploads the bundle through the SB artifact path (SB §11: size, type, hash, PII and secret scan) to S3 staging. If pages are missing, the worker sends a **continuation prompt** naming the missing pages, up to `agent.max_continuations` (default 3) **(author's call; in §2 the capable model needed at most 2 prompts and Gemma needed 7)**. The bridge also auto-answers any question to the user with "No interactive user. Decide yourself and continue." (SB §7.3). Remaining missing pages fail.
- FR-CA-15. Budgets per `repo.agent_write`: wall clock `agent.timeout_per_page × pages` capped at 60 min (default 6 min per page), model tokens ≤ `agent.max_tokens_per_page × pages` counting cache reads at their billed weight (default 2 M per page, measured 0.55–1.5 M in §2), and cost ≤ the run estimate × 1.2 (CW FR-JOB-11). On any limit the bridge interrupts the agent, uploads what exists and the job continues with the missing pages failed.
- FR-CA-16. Model qualification. A model is eligible for agent mode only if it supports tool calling, has a context window ≥ 128 K **(author's call, unverified minimum)**, and has passed the qualification run on the reference slice (§2 setup, three generations, AC-07). The pass rule is a complete contract in every run, W < 1 %, citation validity 100 % and coverage ≥ the classic baseline minus 20 points. Results are stored per model revision, and a model update requires requalification.

## 7. Validation, repair and publication

- FR-CA-20. `repo.agent_validate` runs on the staged bundle without a sandbox grant:
  1. Contract: FR-CA-08/09, plan match, size limits.
  2. CW FR-VAL-01..05: parse citations, remove invalid ones (file absent or range out of bounds at the pinned commit), resolve internal links, validate Mermaid, check required sections.
  3. Identifier support: for each cited statement with backticked names, at least one name appears in the cited lines ±5 (the lexical check of CW Appendix B.6). Report the rate. It never deletes text by itself.
  4. Prose lint from GA: meta sentences, run or context talk, empty sections and dangling fragments are removed. Exclusivity words ("only", "private", "never", "all", "every") are collected for item 5.
  5. Targeted verify **(author's call)**: each exclusivity statement and each count is checked by one stateless judge call against code-graph users of the named symbol. Contradicted statements go to repair.
  6. PII and secret scan (CW §18, SB §11.2).
- FR-CA-21. Coverage check: L0 coverage (EVAL §3) on agent pages, using the detected components, routes and public symbols as eligible keys. Facts are computed for coverage only, at the cost of the cpu `repo.facts` job **(author's call)**.
- FR-CA-22. Repair: if a page has zero valid citations, a missing required section, a contradicted statement from step 5 or coverage below `eval.repo_min_coverage`, the worker sends one repair prompt per affected page to a sandbox for the same scope, with the problem list. If the original sandbox has been released, a fresh one is used. After one repair round, a page that still has zero citations fails (CW AR-2) and other problems publish with issues (CW FR-VAL-07).
- FR-CA-23. Publication: `repo.publish` imports the validated pages into `wiki_page` with front matter `generator: agent`, agent name and version, image digest, model ID and revision, plan hash, bundle digest, continuation and repair counts and token usage. Indexing, pointer, rollback, retention and export follow CW FR-PUB-01..06 unchanged. A run that mixes modes across repos is allowed. The merged workspace wiki is built from current publications as in CW.
- FR-CA-24. Evaluation: CW §14 and EVAL apply unchanged. L1 samples pages before publication (S9b) and L2 runs after publication. Reports show the generation mode so classic and agent runs are never averaged together (EVAL NFR-EVAL-03).

## 8. Incremental update

- FR-CA-25. The pilot regenerates every page on every run. Later, **(author's call)**: a page is regenerated only if a cited file or a file in its scope folders changed since the published commit. The agent receives the previous page, the list of changed files with their diff, and the instruction to keep unchanged statements. Unchanged pages are copied with their citations rebased to the new commit after re-validation.

## 9. Data model

- FR-CA-30. Extend CW §19:
  - `run.mode` and `run_repo.mode` (`classic|agent`).
  - New `agent_session(run_id, repo_id, profile, attempt, sandbox_id, agent, agent_version, image_digest, model_id, model_revision, started_at, finished_at, status, continuations, repairs, usage JSONB, bundle_digest, transcript_ref, error, PRIMARY KEY(run_id, repo_id, profile, attempt))`.
  - New `agent_model_qualification(model_id, model_revision, profile, runs JSONB, decision, decided_at, decided_by)`.
- FR-CA-31. The tool-call transcript (tool names, paths, ranges, sizes, no file contents and no prompts) is stored redacted in S3 for 7 days for diagnosis **(author's call)**. SB FR-LLM-08 still applies: prompts and completions are never logged.

## 10. User interface

- UI-01. In the CW repo settings screen (CW §16.2), the field "Generation mode" lists Classic and Coding agent. The Coding agent option is disabled with a reason when no qualified model exists for the workspace classification.
- UI-02. The run monitor shows, for an agent repo, the stage `WRITING (agent)` with pages written / planned, continuation count, tokens and elapsed time, from SB normalized events (SB §9). File paths are shown and file contents are not.
- UI-03. Each page footer shows the generator (Classic or Coding agent, with the model) next to the evaluation badge (EVAL UI-EVAL-01).

## 11. Non-functional requirements

- NFR-01. Isolation and egress follow SB §6.5 and AG NFR-01. Pilot reservation per batch sandbox: 1 vCPU, 2 GiB RAM, 4 GiB scratch **(author's call)**, plus the codegraph index size.
- NFR-02. Reproducibility: the run records image digest, agent version, model and revision, skill versions, plan hash and snapshot. Identical inputs are not expected to produce identical text, so evaluation compares distributions over generations (EVAL FR-EVAL-42).
- NFR-03. Throughput: one batch sandbox per deployment in the pilot. A 10-page developer wiki took 7.4 min with Haiku in §2, while the classic pipeline took 3.1 min for the same slice (15 pages including index pages).
- NFR-04. Cost visibility: per run tokens and cost per mode in the run report (EVAL FR-EVAL-41) and in the token dashboard.

## 12. Reuse map

| Need | Source | Verdict |
|---|---|---|
| Sandbox lifecycle, placement, egress, image, bridge, LLM proxy, artifact scan | SB §6–§11 | REUSE, plus a batch session kind (CHANGE) |
| opencode configuration and AGENTS.md writing | SB §7.3 | CHANGE: permission set FR-CA-12, wiki instruction template |
| Code graph in sandbox | SB FR-IMG-03 codegraph | REUSE, capability check Q-3 |
| Snapshot, redaction, packs, detection, profile outline | CW §5–§8 | REUSE |
| Validation, publication, export, read contract | CW §10, §11, §15 | REUSE |
| Coverage, L1, L2, reports | CW §14, EVAL | REUSE, mode tag added |
| Citation checker, audit method | CW Appendix B.6, EVAL §8 | REUSE |
| Batch scheduling, isolation scope, caps | AG §3.1 | REUSE the rules, without the Rust agent or WSS protocol |
| Page plan without LLM, bundle contract, continuation and repair prompts, qualification | — | NEW |

## 13. Delivery plan and acceptance tests

1. **P0 Qualification harness** (no product change): scripted version of §2, three generations per arm, on the reference slice plus one unseen repo, with the audit. Exit: Q-1 decision.
2. **P1 Batch session**: SB batch kind, permission set, run-scoped token, bundle upload.
3. **P2 Worker jobs**: `repo.agent_plan`, `repo.agent_write`, `repo.agent_validate`, continuation and repair.
4. **P3 Publication and UI**: front matter, settings field, run monitor, page footer.
5. **P4 Pilot** on two repos with EVAL pilot gates (EVAL §7.1).

| ID | Given / When / Then |
|---|---|
| AC-01 | Given a repo in agent mode with a qualified model. When a run completes. Then every planned page is published or failed with a reason, the pages are in `wiki_page` with `generator: agent`, and chat and search return them through the same publication pointer as classic pages |
| AC-02 | Given an agent that writes outside `/workspace/out` or calls bash. When it tries. Then the bridge denies the action, the denial is logged, and the run continues |
| AC-03 | Given a bundle with a citation to a missing file or an out-of-range line. When it is validated. Then the citation is removed and counted, and a page left with zero citations goes to repair and fails if repair does not fix it |
| AC-04 | Given an agent that stops after 3 of 10 pages. When the bundle is checked. Then up to `agent.max_continuations` continuation prompts name the 7 missing pages, and any page still missing fails with `agent_incomplete` |
| AC-05 | Given a confidential workspace with no qualified local model. When an admin opens the settings. Then Coding agent is disabled with the reason, and the API rejects `mode: agent` with 422 `no_qualified_model` |
| AC-06 | Given a run that exceeds the token or wall-clock budget. When the limit is reached. Then the agent is interrupted, written pages are validated and published, missing pages fail with `budget`, and the run is `COMPLETED_WITH_ERRORS` |
| AC-07 | Given a candidate model. When the qualification harness runs three generations on the reference slice. Then the decision is stored per model revision, and it passes only if every generation meets FR-CA-16 |
| AC-08 | Given the same repo in both modes. When the run report is opened. Then metrics are shown per mode and never averaged across modes |
| AC-09 | Given a page with an exclusivity claim that code-graph users contradict. When targeted verify runs. Then the page goes to repair with that statement listed |

## 14. Risks, decisions and open points

| Risk | Mitigation |
|---|---|
| Coverage is lower than classic (§2) | Coverage skill, L0 coverage check, repair (FR-CA-21/22). Measure in P0 |
| Local models cannot drive the loop (§2 Gemma arm) | Qualification gate, AR-4. Agent mode stays off for confidential code until a local model qualifies |
| Prompt injection from repository content steers the text | No network, no shell, writes only to the bundle, worker validation and scan, citations checked against the snapshot. Residual risk: plausible but wrong prose, measured by L1 |
| Output varies between runs | Fixed plan, distributions over generations, publication only after validation |
| opencode HttpApi churn (SB D-16) | Exact pin and adapter contract tests (SB AC-21) |
| Two agent stacks (AG Rust and this) | Q-1 |

- D-1. Reuse the SB image and opencode rather than a new agent. **(author's call)**
- D-2. The worker owns the page plan, so the agent cannot change the page set. **(author's call)**
- D-3. Publication, evaluation and read paths stay the same for both modes. **(author's call)**
- D-4. Continuation and non-interactive auto-answer are part of the runtime, not an optional retry: three of four agent runs in §2 stopped early. **(author's call)**
- Q-1. Owner: after P0, which path? (a) This mode for workspaces allowed a capable model, with classic for local-only workspaces. (b) AG, the Rust constrained agent built to work with small local models, which has no end-to-end quality result yet. (c) Both, split by classification. The §2 evidence favours (a) for internal workspaces, because classic mode already covers local-only code and Gemma failed in agent mode.
- Q-2. Owner: allow Claude Code as a second adapter? It needs a licence review, an Anthropic-compatible proxy route (`ANTHROPIC_BASE_URL` to the BE proxy through LiteLLM) and a change to SB D-20. **(unverified)**
- Q-3. Builder: does SB `codegraph` 1.6.7 answer callers, callees, imports and route maps like the gitnexus tools used in §2? If not, which graph service is mounted?
- Q-4. Owner: extend agent mode to the functional profile after a separate experiment against slice28?

### Left to the builder

Bridge internals for batch sessions, the exact opencode non-interactive invocation for the pinned version, the instruction template wording, job and table names, the lint word lists, the transcript format and dashboard layout. Do not change the permission set, the plan ownership, the validation steps or the publication path through implementation defaults.

## 15. Reference map

- Experiment evidence (2026-12-14): [references/agent-experiment/](references/agent-experiment/). It holds `workspace-template/` (instruction file, skills, opencode config), the bundles of each run (`run-*/wiki/`), the citation reports (`*-cit.json`, `baseline-slice19.json`) and the audits (`audit-haiku.md`, `audit-haiku2.md`, `audit-gemma.md`). Run logs and the snapshot copy are not kept.
- opencode: SB §3.2 and §7.3 (v2 HttpApi, permissions, MCP, skills); experiment version 1.18.27 CLI `opencode run`.
- gitnexus 1.6.12 MCP tools used in §2: `query`, `context`, `impact`, `route_map`, `trace`, `cypher`.
- Classic baseline: deepwiki-open fork `code-wiki-experiment` at `7c196bd`, evidence `experiment-evidence/umwelt-os/slice19-design_*`, audit `accuracy-audit-developer-slice19.md`.
