# deepwiki-open Experiment (engine v2 + functional wiki) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task is done by one implementer who sees only that task plus the sections before Task 1. `difficulty: normal` = Haiku-class, `difficulty: hard` = Sonnet-class.

**Goal:** Try the code-wiki algorithms of GA (developer wiki A1–A10) and FA (System Brief, functional wiki) inside the local deepwiki-open clone, behind opt-in flags, and measure G1–G4 and H1–H3.

**Architecture:** A new package `api/services/wiki/understanding/` builds an "understanding" of a repo (per-file LLM extraction with quote grounding + plain-code parsers → call graph by name, components = directories, reach by BFS, roll-up summaries, business labels, System Brief). Two engines consume it: engine v2 (frame → planner → deterministic context → page/section writer → generated parts → citation validation) for wiki types `comprehensive`/`concise` when the request has `engine: "v2"`, and the functional engine (use cases, rules, lifecycles, permissions, test scenarios → pages built by code) for the new wiki type `functional`. Every LLM call goes through one seam (`Run.call`) so all algorithms run under a deterministic fake in tests. Results are written to the existing wiki cache JSON; the existing frontend renders them unchanged.

**Tech Stack:** Python 3.12, pydantic v2, pytest + pytest-asyncio (strict mode, `pytestmark = pytest.mark.asyncio`), tiktoken (`cl100k_base`), deepwiki-open's `ChatStreamer` / `get_model_config` for real calls; Node 24 `node --test` for the one frontend helper.

**Spec:** `specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md` (GA, Appendix A) and `specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md` (FA, Appendix A); background `specification/code-wiki/2026-12-09-code-wiki-design.en.md` (§9, §10, §13, Appendix A). Paths are relative to `d:/Project/AIProject/template-specification`.

## Global Constraints

- Work only inside `d:/Project/AIProject/template-specification/deepwiki-open` (Git Bash: `/d/Project/AIProject/template-specification/deepwiki-open`). All paths below are relative to that directory unless they start with `specification/`.
- The user has uncommitted changes in `api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py` and an untracked `tests/test_token_budget_embeddings.py`. **No task edits these six files.** (The plan only imports from `api/chat/_stream.py` and `api/rag`.)
- Never run `git commit`, `git stash`, `git checkout --`, `git reset`, `git restore`, `git clean`, or `poetry lock` in the clone; never install packages (`pip install`, `npm install`). Tasks end with "run tests", not "commit".
- Never open, read, print or quote `.env` or any file whose name starts with `.env` or ends with `.env`; never copy values from `api/config/*.json` into code, tests or reports.
- Existing behaviour stays the default: `engine` defaults to `"v1"`, `wiki_type` defaults to none (the `comprehensive` bool decides as today). New behaviour only with `engine: "v2"` or `wiki_type: "functional"`.
- New code lives in `api/services/wiki/understanding/`; edits elsewhere are limited to `api/schemas/repo.py`, `api/schemas/wiki.py`, `api/services/wiki/tasks.py` (one dispatch block), `src/utils/wikiTask.ts`, `src/app/[owner]/[repo]/page.tsx` (two lines). Small focused files.
- No new dependencies. Allowed imports: stdlib, pydantic, tiktoken, and deepwiki-open's own modules.
- Out of scope (do not build): queue, PostgreSQL, OpenSearch, packs, redaction, evaluation L1–L3 / judging, merged workspace wiki, glossary page (developer wiki), Screen Specification pages and wireframes, Business Glossary page, cross-run stability (FA-BRF-40/41), Mermaid parser (light checks only), screen summaries.
- Files are UTF-8 without BOM with LF line endings (fixture files contain Vietnamese text).
- Test commands, run from the clone root:
  - one file: `.venv/Scripts/python -m pytest <file> -v -p no:cacheprovider`
  - **full new suite**: `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider`
  - **regression**: `.venv/Scripts/python -m pytest tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py -q -p no:cacheprovider`
- Test files are named `tests/backend/understanding/test_und_<topic>.py` (unique basenames: `tests/backend` has no `__init__.py`, pytest imports each test dir with "prepend", so a helper module in that dir is imported as `from fixture_llm import ...`).
- Every async test module starts with `pytestmark = pytest.mark.asyncio`.

## Review Focus

Failure modes the specs imply but do not spell out, most likely first; each has a test in the owning task:

1. **LLM answer that is not JSON** (prose around JSON, ```json fences, trailing commas, truncated output, empty string) → salvage, one repair call, then `None` and a code-built/degraded result; the run never crashes. Tests: Task 2 `test_call_json_*`, Task 4 `test_extract_degraded_on_bad_json`, Task 13 `test_pass_a_invalid_gives_fallback`.
2. **A quote that matches in the wrong place or is too short** (`"}"`, a line that exists 40 lines away) → the fact is dropped and counted. Test: Task 4 `test_ground_*`.
3. **Duplicate function names across files** (`approve` in controller, service, UI component, API client) → ambiguous bare names are dropped, receiver-type and same-file rules resolve the rest. Test: Task 5 `test_resolve_calls_duplicate_names`.
4. **Files that are not UTF-8, binary, huge, lock files, `.env*`** → GBK fallback like deepwiki-open, binary/huge/lock skipped with a reason, `.env*` never opened. Test: Task 1 `test_read_repo_files_edge_files`.
5. **Repeated citations look like a repetition loop** (`Sources: [api/x.py:10-20]()` after three paragraphs) → not a repetition. Test: Task 16 `test_repetition_ignores_citations`.
6. **Paths with brackets/parentheses in citations** (`src/app/[owner]/[repo]/page.tsx:1-5`, deepwiki-open itself) → parsed and validated. Test: Task 17 `test_citations_nested_brackets`.
7. **A repo with no UI** (backend only) → use cases from endpoints/jobs with system/timer actors, no screen inputs, no crash. Tests: Task 8 `test_actors_backend_only`, Task 20 `test_backend_only_use_cases`.
8. **An empty model answer for a page** → page published as the existing error placeholder with issue `empty_output`, wiki completes. Test: Task 16 `test_empty_output`, Task 18 `test_failed_page_placeholder`.
9. **Model not reachable** → evaluation prints `model not reachable` and exits 2; unit tests unaffected. Test: Task 25 `test_eval_model_not_reachable`.
10. **Windows CRLF files / backslash paths** → line numbers and paths stay POSIX and correct. Test: Task 1 `test_read_repo_files_crlf_and_posix`.

## Planner's calls

Decisions GA/FA leave open, fixed here (tasks refer to them by number `PC-n`):

- PC-1 Budgets (FR-LLM-03, no context window in deepwiki config): `Settings.context_window` default 32768 (env `DEEPWIKI_UND_CONTEXT_WINDOW`), `budgets_in` = summarizer 9000, planner 40000, writer 24000, repair 8000; `max_out` = summarizer 1500, planner 8000, writer 8000, repair 2000; `parallel_requests` 4 (env `DEEPWIKI_UND_PARALLEL`); default temperature 0.2. `tok()` = tiktoken `cl100k_base`, fallback `len(text)//4`.
- PC-2 One LLM call per file does extraction and summary (GA App. A substitutes). Files with fewer than 3 non-blank lines get no LLM call (code summary, no functions, no facts); the under-10-lines shortcut of GA A1 is not used (FA App. A, experiment-only rule 2). Only files of kind `code` or `config` are sent to the LLM; tests (`is_test`) go only to the test-name parser; docs only to the doc parser; i18n only to the i18n parser.
- PC-3 Source is sent with `NNNN| ` line prefixes; the model reports original line numbers. Quote grounding: whitespace-normalized quote must occur in lines `start−3 … end+3`; quotes with fewer than 8 non-space characters are dropped; leading `NNNN| ` prefixes are stripped from quotes before the check.
- PC-4 Facts that pass grounding and parser facts have `conf="exact"`; call edges resolved by type/receiver have `conf="exact"`, by same file or unique name `conf="inferred"`. (See Open issue 8.)
- PC-5 Call resolution order: (1) `Recv.m` where `Recv` is a class name defining `m`, or a receiver variable whose lower-case form equals a class name lower-cased (`orderService` → `OrderService`), or `this`/`self` → same class; (2) a function named `m` in the same file; (3) the only function named `m` in the repo; else dropped (`ambiguous` or `unknown`). A dotted call whose receiver matches no class (`bRepo.save`) falls through to rules (2) and (3) with its method name.
- PC-6 Component key (GA "directory depth 2 below the source root"): see `component_of` in Task 1. Components are built from non-test files of kind code/config/i18n only (docs excluded).
- PC-7 Template facts (`.html`): the code sets `attrs.screen` from the `ui.screen` fact whose `attrs.template` resolves to that file, and rewrites `ui.action` keys and UI `auth.permission`/`ui.enable_condition` objects from a bare handler name to `<ScreenClass>#<handler>`.
- PC-8 HTTP link (FE→BE): paths normalized by dropping scheme+host and query, replacing `{x}`, `${x}`, `:x`, `<x>` segments by `{}`, dropping a trailing `/`; same method and equal paths → `exact`; consumer path ending with the provider path → `inferred`.
- PC-9 Entry kinds `ui_action`, `endpoint` (a `contract.http.provides` with no incoming link), `job`, `consumer`. Entry id = `<kind>:<fact key>`.
- PC-10 Labels: the binding hop action→handler counts as a hop; test-name labels attach to targets only (not propagated); a guard's message labels the `rule.guard` node, not the function; thing chain field→column by equal normalized name counts as 2 hops (weight × 0.49). Each label keeps `origin` (its base weight). "Top business label" (FA-PRF-06) = highest `origin`, then highest score, excluding identifier labels.
- PC-11 Capability code = first 3 letters A–Z of the accent-stripped upper-case primary entity name; if taken, first 4; then first 3 + digit 2…9; fewer than 3 letters → pad with `X`. Group "Other" gets `OTH`. Capability id = `cap-` + first 8 hex of sha1 of `data.entity:<name>` (or `route:<prefix>`, or `component:<key>`); groups split by screen (FA-BRF-03 rule 5) use `data.entity:<name>#<screen key>`.
- PC-12 Key flows (FA-BRF-06): order by write entry first, then top label score desc, then reach length desc, then entry id.
- PC-13 Glossary candidates (FA-BRF-15): only tokens written in upper case inside identifiers (2–5 letters, e.g. `DTO`, `URL`), occurring in ≥ 5 identifiers across ≥ 2 files; at most 40 candidates by count.
- PC-14 Technology claims without packs (FA-BRF-21): built-in table `TECH_CLAIMS` (Task 9); a claim is kept if a fact of a mapped kind exists or the technology name occurs in any fact quote.
- PC-15 Developer frame without packs (GA App. A): doc types `overview`, `architecture`, `key_flows` (when entries exist), `configuration` (comprehensive), `glossary`, `component`, `other`, `topic`, `index`. The `glossary` slot is kept through A3/A4 so the §12 budget arithmetic holds, then removed before planning (glossary page out of scope). Outlines and `uses` are fixed in Task 12.
- PC-16 The endpoint table (`table:http_endpoints`) and the component diagram (`component_diagram`) are generated parts of the Architecture page only.
- PC-17 Page keys: slot key sanitized with `re.sub(r"[^A-Za-z0-9_-]+", "-", key)`; index pages `index--<section lower>`; comprehensive sections map to `WikiSection(id="section-<n>", title=<section>)`; concise has no sections.
- PC-18 Citations removed when not valid **or** not grounded (FR-GEN-78.2, GA §12; GA §10 pseudo-code removes only invalid ones; see Open issue 5). Code-built pages (index, functional tables) skip the zero-citation rule.
- PC-19 Repetition guard: strip citation text first; a 50-char window (taken every 25 chars, containing ≥ 10 letters) occurring ≥ 3 times → repetition. Unfinished output: output tokens ≥ max_tokens − 16 and the last non-empty line does not end with `.`, `!`, `?`, `)`, `|`, `` ` `` or `>`.
- PC-20 Use-case grammar: guards whose subjects contain a status word (`status|state|stage|phase`) become preconditions and exceptions, not `check` steps (Open issue 2). Within one function, events are ordered by line, then facts before calls, then step-type number (`write` 6 before `transition` 7).
- PC-21 Query use cases are numbered after command use cases of the same capability, by screen key. Validations "in reach" (FA-UC-05) = validations whose normalized target is an input of the use case.
- PC-22 Rule numbering per capability: class order `validation, authorization, state, calculation, integrity`; then source kind order `validation, guard, transition, calculation`; then merge key. Plain guards are class `validation`; guards on status words are `state`; guards whose subjects are role names or `currentUser`/`principal` are `authorization`.
- PC-23 Test coverage (FA-TST-02): overlap coefficient `|A∩B| / min(|A|,|B|) ≥ 0.5` on stemmed words minus stop words; one best scenario per test, negative-word tests never mark `main` (FA-TST-02 v1.1). Exception scenarios exclude the permission exception (role scenarios cover it). Boundary values use the server-side value (api/domain/db) when layers disagree.
- PC-24 Functional citations are written as `[path:a-b]()` during generation and validation, then rendered as `[evidence](<url>)`. The permission matrix (FA §4.5) is rendered as a section "Roles and Permissions" of System Overview (doc 2 is not in the experiment page list; Open issue 7).
- PC-25 Templates for steps, rules and scenarios exist in `en` and `vi`; any other language uses `en`.
- PC-26 Cache: one file per (type, owner, repo, language) as today; a functional or v2 run overwrites the previous variant of the same repo/language (comprehensive vs concise already do). `WikiCacheData` gains optional `engine`, `wiki_type`, `brief`, `functional_model`, `run_report`.
- PC-27 Frontend: no new selector. The wiki page reads `?wiki_type=functional` and `?engine=v2` from its URL and sends them with the task request; "Refresh wiki" regenerates with them. The 3-way selector would touch the home page, two modals, URL building and local cache keys, all boolean today.
- PC-28 Evaluation output lands in `<deepwiki_root()>/wikicache/experiment/<YYYYmmdd-HHMMSS>/` (outside both git repos, next to deepwiki-open's own caches).
- PC-29 Citation labels are repo-relative `path:a-b` (deepwiki-open's own citation form and `post_process_wiki_content` use repo-relative paths); GA's `repo/path:a-b` prefix only matters for multi-repo workspaces, which are out of scope.
- PC-30 Functional pages (FA-PRF-05.2, "no page sentence without evidence"): LLM-written parts receive numbered records `[E1]…` and must end every sentence with refs; code turns refs into the records' evidence citations and removes sentences without a valid ref. Everything else on these pages is built by code from records that carry their fact labels.
- PC-31 The functional wiki always uses sections (`System, Features, Use Cases, Business Rules, Lifecycles, Test Scenarios, Open Questions`); depth only decides whether command use cases get their own pages (FA-PRF-03).
- PC-32 The evaluation's v1 run calls deepwiki-open's unchanged `generate_repo_wiki` (it builds the RAG index with the configured embedder) with `_save` patched to capture pages and `prompt_builder` wrapped to count prompt tokens; a v1 failure is reported, not fatal.

## File Structure

```
api/services/wiki/understanding/
  __init__.py          empty
  textutil.py          words, stemming, normalization, Jaccard/overlap, BM25           (T1)
  model.py             pydantic records shared by all stages                            (T1, T8 adds Brief)
  files.py             repo reader, test-path rule, component keys                      (T1)
  llm.py               Settings/budgets, Meter, Run (the LLM seam), JSON salvage, GeneratorLLM (T2)
  fake.py              FakeLLM + ECHO responders (each later task adds its echo)        (T2…)
  parsers.py           i18n, test names, Spring/FastAPI/Angular/Next routes, docs      (T3)
  extract.py           per-file extraction call, chunking, quote grounding             (T4)
  graph.py             template binding, call resolution, links, entries, reach, components (T5)
  rollup.py            reduce, component and repo summaries                            (T6)
  labels.py            business labels                                                 (T7)
  brief.py             Brief skeleton                                                  (T8)
  brief_naming.py      consensus naming, verification, unknowns, digest                (T9)
  understand.py        stage-1 orchestrator                                            (T11)
  frame.py             A3/A4 slots, budget, outlines                                   (T12)
  planner.py           A5 pass A/B, post-processing, fallback                          (T13)
  context.py           A6 context assembly                                             (T14)
  generated.py         A8 component diagram, endpoint table, insert                    (T15)
  writer.py            A7 page/section mode                                            (T16)
  validate.py          A9 citations, links, mermaid light checks, repair               (T17)
  engine_v2.py         developer wiki engine                                           (T18)
  run.py               task runner used by tasks.py                                    (T18, T24)
  fn_rules.py          fn.rule merge, state machines                                   (T19)
  fn_usecases.py       use cases, steps, exceptions                                    (T20)
  fn_matrix.py         permission matrix, test scenarios                               (T21)
  fn_phrase.py         phrasing, step lock, slot check, templates                      (T22)
  fn_pages.py          functional pages, leak check                                    (T23)
  engine_functional.py functional engine                                               (T23)
  evaluate.py          experiment runner and report                                    (T25)
api/schemas/repo.py      + engine, wiki_type, depth, TaskStatus.UNDERSTANDING           (T18)
api/schemas/wiki.py      + optional cache fields                                        (T18)
api/services/wiki/tasks.py  + dispatch block at the top of generate_repo_wiki          (T18)
src/utils/wikiTask.ts    + wikiVariantFromParams, request fields                        (T24)
src/app/[owner]/[repo]/page.tsx  + pass the variant to submitWikiTask                   (T24)
tests/fixtures/order_app/**             fixture app, 21 files                           (T10)
tests/fixtures/order_app.golden.json    golden expectations                             (T10)
tests/fixtures/order_app.extraction.json canned per-file extraction for the fake LLM    (T11)
tests/backend/understanding/fixture_llm.py   fixture fake LLM + helpers                 (T11)
tests/backend/understanding/test_und_*.py    tests                                      (all)
tests/frontend/wikiVariant.test.mjs     frontend helper test                            (T24)
```

---

# Stage 1 — Understanding
