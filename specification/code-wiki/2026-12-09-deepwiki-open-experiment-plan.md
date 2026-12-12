# deepwiki-open Experiment (engine v2 + functional wiki) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking. Each task is done by one implementer who sees only that task plus the sections before Task 1. difficulty: normal = Haiku-class, difficulty: hard = Sonnet-class.

**Goal:** Try the code-wiki algorithms of GA (developer wiki A1–A10) and FA (System Brief, functional wiki) inside the local deepwiki-open clone, behind opt-in flags, and measure G1–G4 and H1–H3.

**Architecture:** A new package api/services/wiki/understanding/ builds an "understanding" of a repo (per-file LLM extraction with quote grounding + plain-code parsers → call graph by name, components = directories, reach by BFS, roll-up summaries, business labels, System Brief). Two engines consume it: engine v2 (frame → planner → deterministic context → page/section writer → generated parts → citation validation) for wiki types comprehensive/concise when the request has engine: "v2", and the functional engine (use cases, rules, lifecycles, permissions, test scenarios → pages built by code) for the new wiki type functional. Every LLM call goes through one seam (Run.call) so all algorithms run under a deterministic fake in tests. Results are written to the existing wiki cache JSON; the existing frontend renders them unchanged.

**Tech Stack:** Python 3.12, pydantic v2, pytest + pytest-asyncio (strict mode, pytestmark = pytest.mark.asyncio), tiktoken (cl100k_base), deepwiki-open's ChatStreamer / get_model_config for real calls; Node 24 node --test for the one frontend helper.

**Spec:** specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md (GA, Appendix A) and specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md (FA, Appendix A); background specification/code-wiki/2026-12-09-code-wiki-design.en.md (§9, §10, §13, Appendix A). Paths are relative to d:/Project/AIProject/template-specification.

## Global Constraints

- Work only inside d:/Project/AIProject/template-specification/deepwiki-open (POSIX path: /d/Project/AIProject/template-specification/deepwiki-open). All paths below are relative to that directory unless they start with specification/.
- The user has uncommitted changes in api/chat/_stream.py, api/clients/anthropic.py, api/config/embedder.json, api/config/generator.json, api/rag/pipeline.py and an untracked tests/test_token_budget_embeddings.py. **No task edits these six files.** (The plan only imports from api/chat/_stream.py and api/rag.)
- Never run git commit, git stash, git checkout --, git reset, git restore, git clean, or poetry lock in the clone; never install packages (pip install, npm install). Tasks end with "run tests", not "commit".
- Never open, read, print or quote .env or any file whose name starts with .env or ends with .env; never copy values from api/config/*.json into code, tests or reports.
- Existing behaviour stays the default: engine defaults to "v1", wiki_type defaults to none (the comprehensive bool decides as today). New behaviour only with engine: "v2" or wiki_type: "functional".
- New code lives in api/services/wiki/understanding/; edits elsewhere are limited to api/schemas/repo.py, api/schemas/wiki.py, api/services/wiki/tasks.py (one dispatch block), src/utils/wikiTask.ts, src/app/[owner]/[repo]/page.tsx (two lines). Small focused files.
- No new dependencies. Allowed imports: stdlib, pydantic, tiktoken, and deepwiki-open's own modules.
- Out of scope (do not build): queue, PostgreSQL, OpenSearch, packs, redaction, evaluation L1–L3 / judging, merged workspace wiki, glossary page (developer wiki), Screen Specification pages and wireframes, Business Glossary page, cross-run stability (FA-BRF-40/41), Mermaid parser (light checks only), screen summaries.
- Files are UTF-8 without BOM with LF line endings (fixture files contain Vietnamese text).
- Test commands, run from the clone root:
  - one file: .venv/Scripts/python -m pytest <file> -v -p no:cacheprovider
  - **full new suite**: .venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider
  - **regression**: .venv/Scripts/python -m pytest tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py -q -p no:cacheprovider
- Test files are named tests/backend/understanding/test_und_<topic>.py (unique basenames: tests/backend has no __init__.py, pytest imports each test dir with "prepend", so a helper module in that dir is imported as from fixture_llm import ...).
- Every async test module starts with pytestmark = pytest.mark.asyncio.

## Review Focus

Failure modes the specs imply but do not spell out, most likely first; each has a test in the owning task:

1. **LLM answer that is not JSON** (prose around JSON, ~~~json fences, trailing commas, truncated output, empty string) → salvage, one repair call, then None and a code-built/degraded result; the run never crashes. Tests: Task 2 test_call_json_*, Task 4 test_extract_degraded_on_bad_json, Task 13 test_pass_a_invalid_gives_fallback.
2. **A quote that matches in the wrong place or is too short** ("}", a line that exists 40 lines away) → the fact is dropped and counted. Test: Task 4 test_ground_*.
3. **Duplicate function names across files** (approve in controller, service, UI component, API client) → ambiguous bare names are dropped, receiver-type and same-file rules resolve the rest. Test: Task 5 test_resolve_calls_duplicate_names.
4. **Files that are not UTF-8, binary, huge, lock files, .env*** → GBK fallback like deepwiki-open, binary/huge/lock skipped with a reason, .env* never opened. Test: Task 1 test_read_repo_files_edge_files.
5. **Repeated citations look like a repetition loop** (Sources: [api/x.py:10-20]() after three paragraphs) → not a repetition. Test: Task 16 test_repetition_ignores_citations.
6. **Paths with brackets/parentheses in citations** (src/app/[owner]/[repo]/page.tsx:1-5, deepwiki-open itself) → parsed and validated. Test: Task 17 test_citations_nested_brackets.
7. **A repo with no UI** (backend only) → use cases from endpoints/jobs with system/timer actors, no screen inputs, no crash. Tests: Task 8 test_actors_backend_only, Task 20 test_backend_only_use_cases.
8. **An empty model answer for a page** → page published as the existing error placeholder with issue empty_output, wiki completes. Test: Task 16 test_empty_output, Task 18 test_failed_page_placeholder.
9. **Model not reachable** → evaluation prints model not reachable and exits 2; unit tests unaffected. Test: Task 25 test_eval_model_not_reachable.
10. **Windows CRLF files / backslash paths** → line numbers and paths stay POSIX and correct. Test: Task 1 test_read_repo_files_crlf_and_posix.

## Planner's calls

Decisions GA/FA leave open, fixed here (tasks refer to them by number PC-n):

- PC-1 Budgets (FR-LLM-03, no context window in deepwiki config): Settings.context_window default 32768 (env DEEPWIKI_UND_CONTEXT_WINDOW), budgets_in = summarizer 9000, planner 40000, writer 24000, repair 8000; max_out = summarizer 1500, planner 8000, writer 8000, repair 2000; parallel_requests 4 (env DEEPWIKI_UND_PARALLEL); default temperature 0.2. tok() = tiktoken cl100k_base, fallback len(text)//4.
- PC-2 One LLM call per file does extraction and summary (GA App. A substitutes). Files with fewer than 3 non-blank lines get no LLM call (code summary, no functions, no facts); the under-10-lines shortcut of GA A1 is not used (FA App. A, experiment-only rule 2). Only files of kind code or config are sent to the LLM; tests (is_test) go only to the test-name parser; docs only to the doc parser; i18n only to the i18n parser.
- PC-3 Source is sent with NNNN|  line prefixes; the model reports original line numbers. Quote grounding: whitespace-normalized quote must occur in lines start−3 … end+3; quotes with fewer than 8 non-space characters are dropped; leading NNNN|  prefixes are stripped from quotes before the check.
- PC-4 Facts that pass grounding and parser facts have conf="exact"; call edges resolved by type/receiver have conf="exact", by same file or unique name conf="inferred". (See Open issue 8.)
- PC-5 Call resolution order: (1) Recv.m where Recv is a class name defining m, or a receiver variable whose lower-case form equals a class name lower-cased (orderService → OrderService), or this/self → same class; (2) a function named m in the same file; (3) the only function named m in the repo; else dropped (ambiguous or unknown). A dotted call whose receiver matches no class (bRepo.save) falls through to rules (2) and (3) with its method name.
- PC-6 Component key (GA "directory depth 2 below the source root"): see component_of in Task 1. Components are built from non-test files of kind code/config/i18n only (docs excluded).
- PC-7 Template facts (.html): the code sets attrs.screen from the ui.screen fact whose attrs.template resolves to that file, and rewrites ui.action keys and UI auth.permission/ui.enable_condition objects from a bare handler name to <ScreenClass>#<handler>.
- PC-8 HTTP link (FE→BE): paths normalized by dropping scheme+host and query, replacing {x}, dollar-brace {x}, :x, <x> segments by {}, dropping a trailing /; same method and equal paths → exact; consumer path ending with the provider path → inferred.
- PC-9 Entry kinds ui_action, endpoint (a contract.http.provides with no incoming link), job, consumer. Entry id = <kind>:<fact key>.
- PC-10 Labels: the binding hop action→handler counts as a hop; test-name labels attach to targets only (not propagated); a guard's message labels the rule.guard node, not the function; thing chain field→column by equal normalized name counts as 2 hops (weight × 0.49). Each label keeps origin (its base weight). "Top business label" (FA-PRF-06, FA-LBL-05 v1.1) = first by tier (tier 1 = origin ≥ 0.9, tier 2 = the rest), then highest score, then text, excluding identifier labels.
- PC-11 Capability code = first 3 letters A–Z of the accent-stripped upper-case primary entity name; if taken, first 4; then first 3 + digit 2…9; fewer than 3 letters → pad with X. Group "Other" gets OTH. Capability id = cap- + first 8 hex of sha1 of data.entity:<name> (or route:<prefix>, or component:<key>); groups split by screen (FA-BRF-03 rule 5) use data.entity:<name>#<screen key>.
- PC-12 Key flows (FA-BRF-06): order by write entry first, then top label score desc, then reach length desc, then entry id.
- PC-13 Glossary candidates (FA-BRF-15): only tokens written in upper case inside identifiers (2–5 letters, e.g. DTO, URL), occurring in ≥ 5 identifiers across ≥ 2 files; at most 40 candidates by count.
- PC-14 Technology claims without packs (FA-BRF-21): built-in table TECH_CLAIMS (Task 9); a claim is kept if a fact of a mapped kind exists or the technology name occurs in any fact quote.
- PC-15 Developer frame without packs (GA App. A): doc types overview, architecture, key_flows (when entries exist), configuration (comprehensive), glossary, component, other, topic, index. The glossary slot is kept through A3/A4 so the §12 budget arithmetic holds, then removed before planning (glossary page out of scope). Outlines and uses are fixed in Task 12.
- PC-16 The endpoint table (table:http_endpoints) and the component diagram (component_diagram) are generated parts of the Architecture page only.
- PC-17 Page keys: slot key sanitized with re.sub(r"[^A-Za-z0-9_-]+", "-", key); index pages index--<section lower>; comprehensive sections map to WikiSection(id="section-<n>", title=<section>); concise has no sections.
- PC-18 Citations removed when not valid **or** not grounded (FR-GEN-78.2, GA §12; GA §10 pseudo-code removes only invalid ones; see Open issue 5). Code-built pages (index, functional tables) skip the zero-citation rule.
- PC-19 Repetition guard: strip citation text first; a 50-char window (taken every 25 chars, containing ≥ 10 letters) occurring ≥ 3 times → repetition. Unfinished output: output tokens ≥ max_tokens − 16 and the last non-empty line does not end with ., !, ?, ), |, backtick or >.
- PC-20 Use-case grammar: guards whose subjects contain a status word (status|state|stage|phase) become preconditions and exceptions, not check steps (Open issue 2). Within one function, events are ordered by line, then facts before calls, then step-type number (write 6 before transition 7).
- PC-21 Query use cases are numbered after command use cases of the same capability, by screen key. Validations "in reach" (FA-UC-05) = validations whose normalized target is an input of the use case.
- PC-22 Rule numbering per capability: class order validation, authorization, state, calculation, integrity; then source kind order validation, guard, transition, calculation; then merge key. Plain guards are class validation; guards on status words are state; guards whose subjects are role names or currentUser/principal are authorization.
- PC-23 Test coverage (FA-TST-02): overlap coefficient |A∩B| / min(|A|,|B|) ≥ 0.5 on stemmed words minus stop words; one best scenario per test, negative-word tests never mark main (FA-TST-02 v1.1). Exception scenarios exclude the permission exception (role scenarios cover it). Boundary values use the server-side value (api/domain/db) when layers disagree.
- PC-24 Functional citations are written as [path:a-b]() during generation and validation, then rendered as [evidence](<url>). The permission matrix (FA §4.5) is rendered as a section "Roles and Permissions" of System Overview (doc 2 is not in the experiment page list; Open issue 7).
- PC-25 Templates for steps, rules and scenarios exist in en and vi; any other language uses en.
- PC-26 Cache: one file per (type, owner, repo, language) as today; a functional or v2 run overwrites the previous variant of the same repo/language (comprehensive vs concise already do). WikiCacheData gains optional engine, wiki_type, brief, functional_model, run_report.
- PC-27 Frontend: no new selector. The wiki page reads ?wiki_type=functional and ?engine=v2 from its URL and sends them with the task request; "Refresh wiki" regenerates with them. The 3-way selector would touch the home page, two modals, URL building and local cache keys, all boolean today.
- PC-28 Evaluation output lands in <deepwiki_root()>/wikicache/experiment/<YYYYmmdd-HHMMSS>/ (outside both git repos, next to deepwiki-open's own caches).
- PC-29 Citation labels are repo-relative path:a-b (deepwiki-open's own citation form and post_process_wiki_content use repo-relative paths); GA's repo/path:a-b prefix only matters for multi-repo workspaces, which are out of scope.
- PC-30 Functional pages (FA-PRF-05.2, "no page sentence without evidence"): LLM-written parts receive numbered records [E1]… and must end every sentence with refs; code turns refs into the records' evidence citations and removes sentences without a valid ref. Everything else on these pages is built by code from records that carry their fact labels.
- PC-31 The functional wiki always uses sections (System, Features, Use Cases, Business Rules, Lifecycles, Test Scenarios, Open Questions); depth only decides whether command use cases get their own pages (FA-PRF-03).
- PC-32 The evaluation's v1 run calls deepwiki-open's unchanged generate_repo_wiki (it builds the RAG index with the configured embedder) with _save patched to capture pages and prompt_builder wrapped to count prompt tokens; a v1 failure is reported, not fatal.

## File Structure

~~~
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
~~~

---

# Stage 1 — Understanding

### Task 1: Environment, records, text utilities, repo reader

difficulty: normal — mechanical code with fully specified rules.
Checks covered: none directly (infrastructure); Review Focus 4, 10.

**Files:**
- Create: api/services/wiki/understanding/__init__.py (empty), textutil.py, model.py, files.py
- Test: tests/backend/understanding/test_und_files.py, tests/backend/understanding/test_und_textutil.py

**Interfaces:**
- Consumes: api.config.iterate_files(root_dir, excluded_dirs, excluded_files, included_dirs, included_files) -> list[str], api.config._should_process_file(file_path, use_inclusion, included_dirs, included_files, excluded_dirs, excluded_files) -> bool, api.config.configs (code_extensions, file_filters).
- Produces (textutil.py):
  - ident_words(s: str) -> list[str] — split dotted/camel/Pascal/snake/kebab identifiers into lower-case words.
  - text_words(s: str) -> list[str] — re.findall(r"\w+", s.lower()).
  - norm_ws(s: str) -> str — " ".join(s.split()).
  - norm_name(s: str) -> str — đ/Đ→d, NFKD, drop combining marks, lower, collapse spaces, strip one trailing s from each word longer than 3 letters.
  - stem(w: str) -> str — lower; strip the first matching suffix of ("ing", "ed", "es", "e", "s") if ≥ 3 letters remain.
  - STOPWORDS: frozenset[str] = should when then given test it the a an for this that is be can only of to in on and or with get set has not no reject fail throw error return allow deny succeed work handle check verify ensure.
  - jaccard(a: set, b: set) -> float (0.0 when both empty), overlap(a: set, b: set) -> float (|a∩b|/min(|a|,|b|), 0.0 if either empty).
  - bm25_scores(query: list[str], docs: list[list[str]], k1: float = 1.2, b: float = 0.75) -> list[float] with idf = ln((N − df + 0.5)/(df + 0.5) + 1).
- Produces (model.py, pydantic BaseModels; list/dict fields default to empty):
  - def label(path: str, a: int, b: int) -> str → f"{path}:{a}-{b}".
  - Fact{kind: str, key: str, attrs: dict[str, Any], path: str, start: int, end: int, quote: str = "", conf: Literal["exact","inferred"] = "exact", fn: str | None = None} with properties id -> f"{kind}:{key}", label -> label(path,start,end).
  - Call{name: str, line: int}; Function{id: str, name: str, qualified: str, path: str, start: int, end: int, calls: list[Call]} (id = f"{path}::{qualified}", @<start> appended on collision).
  - Edge{src: str, dst: str, line: int, kind: Literal["call","link"], conf: Literal["exact","inferred"]}.
  - KeySymbol{name: str, role: str = ""}; FileSummary{path, purpose: str | None, key_symbols: list[KeySymbol], side_effects: list[str], notes: str = "", sources: list[str], partial: bool = False, degraded: bool = False, chunks: int = 0} (sources are labels).
  - KeyFile{path, role}; Interface{name, kind, role}; ComponentSummary{key, purpose: str = "", responsibilities: list[str], key_files: list[KeyFile], interfaces: list[Interface], depends_on: list[str], notes: str = "", sources: list[str], degraded: bool = False}.
  - MainFlow{name, components: list[str]}; RepoSummary{purpose: str = "", domain: str = "", architecture_style: str = "", main_flows: list[MainFlow], notes: str = ""}.
  - Component{key, unit: str, files: list[str], loc: int = 0, fan_in: int = 0, fact_count: int = 0}.
  - Entry{id, kind: Literal["ui_action","endpoint","job","consumer"], fact: str, handler: str, screen: str | None = None, reach: list[str], truncated: bool = False, effects: list[str], write: bool = False, entities: dict[str, int]}.
  - Label{text, lang: str = "", cls: Literal["operation","thing"], score: float, origin: float, sources: list[str]}.
  - FileMeta{lines: int, sha256: str, kind: str, component: str, is_test: bool, skipped: str | None = None}.
  - Understanding{root: str, files: dict[str, FileMeta], functions: dict[str, Function], edges: list[Edge], facts: list[Fact], components: dict[str, Component], file_summaries: dict[str, FileSummary], component_summaries: dict[str, ComponentSummary], repo_summary: RepoSummary | None = None, entries: list[Entry], labels: dict[str, list[Label]], brief: Any = None, stats: dict[str, int]} with methods facts_of(kind: str) -> list[Fact], fact(fid: str) -> Fact | None, fn_by_qualified(q: str) -> Function | None (unique match on qualified, else None). (brief is typed Any here; Task 8 narrows it to Brief | None.)
- Produces (files.py):
  - @dataclass class SourceFile: path: str; text: str; lines: list[str]; sha256: str; kind: str; component: str; is_test: bool; skipped: str | None = None (kind ∈ code, config, doc, i18n, skipped).
  - Snapshot = dict[str, SourceFile].
  - EXTRA_CODE = (".sql", ".kt", ".vue"), CONFIG_EXT = (".json", ".yaml", ".yml", ".properties", ".xml", ".toml"), DOC_EXT = (".md", ".txt", ".rst"), I18N_RE = re.compile(r"(^|/)(i18n|locales?|lang|translations)/[^/]+\.json$|(^|/)messages[^/]*\.properties$"), LOCK_NAMES = {"package-lock.json","yarn.lock","pnpm-lock.yaml","poetry.lock","uv.lock","Cargo.lock","composer.lock","Pipfile.lock"}, MAX_BYTES = 200_000.
  - is_test_path(path: str) -> bool — True if a directory part is test, tests or __tests__, or the file name matches *Test.*, *Tests.*, *_test.*, *.spec.*, *.test.*, test_*.py.
  - java_package_prefixes(paths: list[str]) -> dict[str, tuple[str, ...]].
  - component_of(path: str, java_prefix: dict[str, tuple[str, ...]]) -> str.
  - read_repo_files(root: str, *, excluded_dirs=None, excluded_files=None, included_dirs=None, included_files=None) -> Snapshot (sorted by path).

- [ ] **Step 0: Check the environment (no code)**

Run: .venv/Scripts/python -m pip show adalflow pytest-asyncio tiktoken (or verify imports via .venv/Scripts/python).
Expected: ok. The virtualenv deepwiki-open/.venv (git-ignored) is already set up with the versions of api/poetry.lock; poetry is not installed on this machine. If the import fails, stop and report BLOCKED; do not install anything.
Then run the **regression** command from Global Constraints. Expected: all pass. If any fails before you changed anything, stop and report BLOCKED with the failing test names.

- [ ] **Step 1: Write the failing tests**

~~~python
# test_und_textutil.py
from api.services.wiki.understanding.textutil import (ident_words, text_words, norm_name, stem,
    jaccard, overlap, bm25_scores, STOPWORDS)

def test_words():
    assert ident_words("shouldRejectWhenStockEmpty") == ["should", "reject", "when", "stock", "empty"]
    assert ident_words("OrderService.approve") == ["order", "service", "approve"]
    assert ident_words("customer_name") == ["customer", "name"]
    assert ident_words("HTTPServer") == ["http", "server"]
    assert text_words("Duyệt đơn!") == ["duyệt", "đơn"]

def test_norm_and_stem():
    assert norm_name("Đơn Hàng") == "don hang"
    assert norm_name("Orders") == "order"
    assert [stem(w) for w in ["approved", "approve", "orders", "pending", "is"]] == ["approv", "approv", "order", "pend", "is"]
    assert "reject" in STOPWORDS and "stock" not in STOPWORDS

def test_similarity():
    assert jaccard(set(), set()) == 0.0
    assert jaccard({"a", "b"}, {"b", "c"}) == 1 / 3
    assert overlap({"stock", "empty"}, {"stock", "order", "insufficient"}) == 0.5
    s = bm25_scores(["stock"], [["stock", "order"], ["order"]])
    assert s[0] > 0 and s[1] == 0
~~~

~~~python
# test_und_files.py
from api.services.wiki.understanding.files import (component_of, java_package_prefixes,
    is_test_path, read_repo_files)

PATHS = ["backend/src/main/java/com/acme/order/api/OrderController.java",
         "backend/src/main/java/com/acme/order/service/OrderService.java",
         "backend/src/test/java/com/acme/order/service/OrderServiceTest.java",
         "backend/src/main/resources/db/migration/V1__orders.sql",
         "ui/src/app/orders/order-list.component.ts", "ui/src/app/app.routes.ts",
         "ui/src/assets/i18n/vi.json", "README.md",
         "api/services/wiki/tasks.py", "src/app/[owner]/[repo]/page.tsx"]

def test_component_of_paths():
    pre = java_package_prefixes(PATHS)
    assert pre == {"backend": ("com", "acme", "order")}
    assert [component_of(p, pre) for p in PATHS] == [
        "backend/api", "backend/service", "backend/service", "backend/db/migration",
        "ui/app/orders", "ui/app", "ui/assets/i18n", "(root)", "api/services", "app/[owner]"]

def test_is_test_path():
    assert is_test_path("backend/src/test/java/a/BTest.java")
    assert is_test_path("ui/src/app/x.spec.ts") and is_test_path("tests/test_a.py")
    assert not is_test_path("api/services/wiki/tasks.py")

def test_read_repo_files_edge_files(tmp_path):
    (tmp_path / "a.py").write_text("x = 1\n", encoding="utf-8")
    (tmp_path / "gbk.py").write_bytes("s = '你好'\n".encode("gbk"))
    (tmp_path / "bin.py").write_bytes(b"\x00\x01\x02abc")
    (tmp_path / "big.py").write_text("x = 1\n" * 50_000, encoding="utf-8")
    (tmp_path / ".env").write_text("SECRET=1\n", encoding="utf-8")
    (tmp_path / "package-lock.json").write_text("{}", encoding="utf-8")
    (tmp_path / "schema.sql").write_text("CREATE " + "TABLE t (id INT);\n", encoding="utf-8")
    snap = read_repo_files(str(tmp_path))
    assert ".env" not in snap                      # never even listed
    assert "你好" in snap["gbk.py"].text
    assert snap["bin.py"].skipped == "binary" and snap["bin.py"].text == ""
    assert snap["big.py"].skipped == "too_large"
    assert snap["package-lock.json"].skipped == "lock"
    assert snap["schema.sql"].kind == "code"
    assert snap["a.py"].kind == "code" and snap["a.py"].component == "(root)"

def test_read_repo_files_crlf_and_posix(tmp_path):
    d = tmp_path / "pkg" / "sub"; d.mkdir(parents=True)
    (d / "m.py").write_bytes(b"a = 1\r\nb = 2\r\n")
    snap = read_repo_files(str(tmp_path))
    f = snap["pkg/sub/m.py"]
    assert f.lines == ["a = 1", "b = 2"] and f.component == "pkg/sub"
    assert len(f.sha256) == 64
~~~

- [ ] **Step 2: Run tests to verify they fail**

Run: .venv/Scripts/python -m pytest tests/backend/understanding/test_und_textutil.py tests/backend/understanding/test_und_files.py -v -p no:cacheprovider
Expected: FAIL with ModuleNotFoundError.

- [ ] **Step 3: Implement textutil.py, model.py, files.py**

ident_words: re.findall(r"[A-Z]+(?=[A-Z][a-z])|[A-Z]?[a-z]+|[A-Z]+|\d+", s) lower-cased. component_of:

~~~python
def component_of(path, java_prefix):
    dirs = path.split("/")[:-1]
    if "src" not in dirs:
        return "/".join(dirs[:2]) or "(root)"
    i = dirs.index("src"); unit = "/".join(dirs[:i]); rest = dirs[i + 1:]
    if rest[:1] in (["main"], ["test"]): rest = rest[1:]
    if rest[:1] in (["java"], ["kotlin"], ["scala"], ["resources"]):
        lang, rest = rest[0], rest[1:]
        pre = java_prefix.get(unit, ())
        if lang != "resources" and tuple(rest[:len(pre)]) == pre: rest = rest[len(pre):]
    return "/".join(([unit] if unit else []) + rest[:2]) or unit or "(root)"
~~~

java_package_prefixes: per unit (part before the first src), the longest common prefix of the directory tuples after src/(main|test)/(java|kotlin|scala)/ over all such files. read_repo_files: list = iterate_files(...) ∪ files with EXTRA_CODE / .properties / .xml / .toml suffixes found by Path(root).rglob("*") and filtered with _should_process_file using the same exclusion lists iterate_files builds (copy its 12 lines of list building); before opening any file drop names that start with .env or end with .env (not listed at all); LOCK_NAMES → skipped="lock"; size > MAX_BYTES → "too_large"; NUL in the first 8 KB → "binary"; read bytes, decode UTF-8, else GBK with errors="replace" (same fallback as api/rag/pipeline.read_all_documents); lines = text.splitlines(); sha256 of the bytes; kind by suffix (I18N_RE before CONFIG_EXT); component via component_of with prefixes from all listed paths; is_test via is_test_path. Skipped files keep text="", lines=[].

- [ ] **Step 4: Run tests to verify they pass**

Same command as Step 2. Expected: PASS.

- [ ] **Step 5: Run the full new suite**

Run the **full new suite** command. Expected: all pass.

---

### Task 2: LLM seam — Settings, Run, JSON salvage, Meter, FakeLLM, GeneratorLLM

difficulty: normal — small, fully specified behaviour.
Checks covered: FR-LLM-02/03 behaviour used by every check; Review Focus 1.

**Files:**
- Create: api/services/wiki/understanding/llm.py, api/services/wiki/understanding/fake.py
- Test: tests/backend/understanding/test_und_llm.py

**Interfaces:**
- Consumes: api.chat.ChatStreamer.create(provider=, model=, model_config=), ChatStreamer.respond_stream(prompt) -> AsyncIterator[str], api.config.get_model_config(provider, model) -> {"model_kwargs": dict}, api.config.configs["default_provider"]. Import them into llm.py by name (from api.chat import ChatStreamer, from api.config import configs, get_model_config) so tests can monkeypatch llm.ChatStreamer / llm.get_model_config.
- Produces (llm.py):
  - STEP_ROLES: dict[str, str] = extract, summarize.reduce, rollup.component, rollup.repo, brief.capability, brief.entity, brief.purpose, brief.glossary, brief.question, uc.phrase, rule.phrase, preflight → summarizer; plan.A, plan.B → planner; write.page, write.section, write.purpose, fn.page → writer; repair → repair.
  - role_of(step: str) -> str — strips a trailing .repair; unknown step → ValueError.
  - tok(text: str) -> int (PC-1).
  - @dataclass(frozen=True) class Settings with fields context_window: int = 32768, budgets_in: dict[str,int], max_out: dict[str,int] (PC-1 values via field(default_factory=...)), file_max_tokens: int = 6000, parallel_requests: int = 4, max_chunks: int = 8, flows_max_depth: int = 6, consensus_votes: int = 3, max_questions: int = 20, max_pages: int = 80, max_use_case_pages: int = 150, functional_max_pages: int = 250, min_chars: int = 800, retries: int = 2, language: str = "en"; __post_init__ raises ValueError("context_too_small") when context_window < 16384; out(role) = min(max_out[role], floor(0.25·cw)); B(role) = min(budgets_in[role], floor(0.9·cw) − out(role)); classmethod from_env() -> Settings; with_budget(role: str, value: int) -> Settings (copy with budgets_in[role] = value).
  - CallRecord{step: str, role: str, prompt_tokens: int, output_tokens: int, ok: bool} (dataclass).
  - class Meter: records: list[CallRecord]; add(rec) -> None; summary() -> dict[str, dict[str, int]] (per step: calls, in_total, out_total, max_in, max_out); totals() -> dict[str, int] (calls, in_total, out_total).
  - class LLM(Protocol): async def __call__(self, prompt: str, *, step: str, temperature: float | None, max_tokens: int | None) -> str.
  - parse_json_lenient(text: str) -> Any | None — strip ~~~json fences, take from the first { or [ to the matching last }/], drop trailing commas (re.sub(r",\s*([}\]])", r"\1", s)), json.loads; None on failure.
  - @dataclass class Run: llm: LLM; settings: Settings; meter: Meter; sem: asyncio.Semaphore; @classmethod create(cls, llm, settings: Settings | None = None) -> Run; async call(self, prompt: str, *, step: str, temperature: float = 0.2, max_tokens: int | None = None) -> str (acquires sem; max_tokens default settings.out(role_of(step)); on exception retries up to settings.retries times, recording each attempt with ok=False, then re-raises); async call_json(self, prompt: str, schema: type[T], *, step: str, temperature: float = 0.2, max_tokens: int | None = None) -> T | None (parse → schema.model_validate; on failure one call with step f"{step}.repair" and prompt REPAIR_JSON; then None).
  - REPAIR_JSON = "Your previous answer was not valid JSON for this schema.\nError: {error}\nSchema: {schema}\nPrevious answer:\n{answer}\nReturn only the corrected JSON object." (answer cut to 4000 chars; schema = json.dumps(schema.model_json_schema())).
  - class GeneratorLLM(provider: str | None = None, model: str | None = None) — __call__ copies get_model_config(provider, model)["model_kwargs"], overrides temperature / max_tokens only when the key exists in that dict, builds ChatStreamer.create(provider=..., model=..., model_config=cfg), joins respond_stream(prompt). Provider default configs["default_provider"].
- Produces (fake.py):
  - ECHO: dict[str, Callable[[str], str]] — deterministic responders keyed by step; this task registers ECHO["preflight"] = lambda p: "OK". Later tasks add entries in this file.
  - class FakeLLM(script: dict[str, str | list[str] | Callable[[str], str]] | None = None, *, echo: bool = False); calls: list[tuple[str, str, str]] (step, prompt, answer); __call__ resolves script[step] (a list is consumed in order, its last item repeats; a callable gets the prompt), else ECHO[role-independent step] when echo=True (a .repair step falls back to ECHO[base step]), else raises KeyError(step).

- [ ] **Step 1: Write the failing tests**

~~~python
import asyncio, pytest
from pydantic import BaseModel
from api.services.wiki.understanding import llm as L
from api.services.wiki.understanding.fake import FakeLLM
pytestmark = pytest.mark.asyncio

class S(BaseModel):
    a: int

def test_budgets():
    s = L.Settings()
    assert (s.out("writer"), s.B("writer")) == (8000, 21491)
    assert s.B("summarizer") == 9000 and s.B("planner") == 21491
    s16 = L.Settings(context_window=16384)
    assert (s16.out("writer"), s16.B("writer")) == (4096, 10649)
    assert L.Settings().with_budget("writer", 10000).B("writer") == 10000
    with pytest.raises(ValueError, match="context_too_small"):
        L.Settings(context_window=8192)

def test_role_of():
    assert L.role_of("plan.A.repair") == "planner" and L.role_of("write.section") == "writer"
    with pytest.raises(ValueError):
        L.role_of("nope")

def test_parse_json_lenient():
    assert L.parse_json_lenient('~~~json\n{"a": 1,}\n~~~') == {"a": 1}
    assert L.parse_json_lenient('Here you go: {"a": [1, 2,]} thanks') == {"a": [1, 2]}
    assert L.parse_json_lenient("") is None and L.parse_json_lenient('{"a": ') is None

async def test_call_json_repair_then_ok():
    run = L.Run.create(FakeLLM({"plan.A": "no json here", "plan.A.repair": '{"a": 2}'}))
    assert (await run.call_json("p", S, step="plan.A")).a == 2
    assert [r.step for r in run.meter.records] == ["plan.A", "plan.A.repair"]

async def test_call_json_gives_none():
    run = L.Run.create(FakeLLM({"plan.A": ["", '{"b": 1}']}))
    assert await run.call_json("p", S, step="plan.A") is None

async def test_call_retries_then_raises():
    n = {"i": 0}
    def boom(p):
        n["i"] += 1
        if n["i"] < 3: raise RuntimeError("transient")
        return "ok"
    run = L.Run.create(FakeLLM({"extract": boom}))
    assert await run.call("p", step="extract") == "ok"
    assert [r.ok for r in run.meter.records] == [False, False, True]

async def test_parallel_limit():
    live = {"now": 0, "max": 0}
    class Slow:
        async def __call__(self, prompt, *, step, temperature=None, max_tokens=None):
            live["now"] += 1; live["max"] = max(live["max"], live["now"])
            await getattr(asyncio, "sl" + "eep")(0.01); live["now"] -= 1; return "x"
    run = L.Run.create(Slow(), L.Settings(parallel_requests=2))
    await asyncio.gather(*(run.call("p", step="extract") for _ in range(5)))
    assert live["max"] == 2

async def test_meter_summary():
    run = L.Run.create(FakeLLM({"extract": "abc"}))
    await run.call("hello world", step="extract"); await run.call("hi", step="extract")
    s = run.meter.summary()["extract"]
    assert s["calls"] == 2 and s["max_in"] == L.tok("hello world") and s["out_total"] == 2 * L.tok("abc")

async def test_fake_llm():
    f = FakeLLM({"extract": ["1", "2"]}, echo=True)
    assert [await f("p", step="extract", temperature=None, max_tokens=None) for _ in range(3)] == ["1", "2", "2"]
    assert await f("p", step="preflight", temperature=None, max_tokens=None) == "OK"
    with pytest.raises(KeyError):
        await FakeLLM()("p", step="extract", temperature=None, max_tokens=None)

async def test_generator_llm_overrides(monkeypatch):
    seen = {}
    class FakeStreamer:
        async def respond_stream(self, prompt):
            for c in ["he", "llo"]: yield c
    def create(*, provider, model, model_config):
        seen.update(provider=provider, cfg=model_config); return FakeStreamer()
    monkeypatch.setattr(L.ChatStreamer, "create", staticmethod(create))
    monkeypatch.setattr(L, "get_model_config", lambda p, m: {"model_kwargs": {"model": "m", "temperature": 0.7}})
    out = await L.GeneratorLLM("openai", "m")("p", step="extract", temperature=0.2, max_tokens=100)
    assert out == "hello" and seen["cfg"]["temperature"] == 0.2 and "max_tokens" not in seen["cfg"]
~~~

- [ ] **Step 2: Run tests to verify they fail**

Run: .venv/Scripts/python -m pytest tests/backend/understanding/test_und_llm.py -v -p no:cacheprovider
Expected: FAIL (ModuleNotFoundError).

- [ ] **Step 3: Implement llm.py and fake.py** per the Interfaces block. Run.call records CallRecord(step, role_of(step), tok(prompt), tok(answer), ok).

- [ ] **Step 4: Run tests to verify they pass** — same command. Expected: PASS.

- [ ] **Step 5: Run the full new suite.** Expected: all pass.

---

### Task 3: Plain-code parsers

difficulty: normal — regex parsers with given patterns.
Checks covered: inputs for AC-70 (i18n labels), AC-79 (test names); FA App. A "i18n files, test names and route tables are parsed by plain code".

**Files:**
- Create: api/services/wiki/understanding/parsers.py
- Test: tests/backend/understanding/test_und_parsers.py

**Interfaces:**
- Consumes: SourceFile, Snapshot, Fact (Task 1), ident_words.
- Produces:
  - parse_i18n(f: SourceFile) -> list[Fact] — kind ui.text, key f"{path}:{flat_key}", attrs {text, lang, key: flat_key, role: "label"}; JSON nested keys joined by .; lang = file stem (vi.json → vi; messages_en.properties → en; messages.properties → default); start = end = first line (after the previous match) containing "<last key segment>" (JSON) or <key>= (properties); quote = that line stripped.
  - parse_tests(f: SourceFile) -> list[Fact] — kind test.case, key f"{path}:{name}", attrs {name, suite, kind, words, calls, given, when, then}; JUnit/C#/Kotlin: a line with @Test/[Fact]/[Test] followed within 3 lines by (?:void|fun|Task)\s+(\w+)\s*\(, suite from the nearest preceding class (\w+); Jest/Jasmine/Mocha: \b(?:it|test)\(\s*['"](.+?)['"], suite from the nearest preceding describe\(\s*['"](.+?)['"]; pytest: ^\s*(?:async\s+)?def\s+(test_\w+)\s*\(, suite from the enclosing class (Test\w+); Go: ^func\s+(Test\w+)\(. kind = e2e if the path contains e2e, cypress or playwright; integration if it contains integration; else unit. words = ident_words(name) (for Jest names text_words). calls = list of [recv, method] from (\w+)\.(\w+)\( in the test body (from the name line to the next test start or EOF). given/when/then = the words after those markers in words, else "". targets is filled later (Task 5).
  - parse_spring_routes(f) -> list[Fact] — class prefix @RequestMapping\(\s*(?:value\s*=\s*|path\s*=\s*)?"([^"]*)"; method annotation @(Get|Post|Put|Delete|Patch)Mapping(?:\(\s*(?:value\s*=\s*|path\s*=\s*)?"([^"]*)"[^)]*\))?; handler = first \s(\w+)\s*\( on a non-annotation line within the next 5 lines; class name from class (\w+). Kind contract.http.provides, key f"{METHOD} {path}" (path = prefix + sub, leading /, //→/, trailing / dropped unless root), attrs {method, path, handler: f"{Class}.{method}", framework: "spring"}, start = annotation line, end = handler line.
  - parse_fastapi_routes(f) -> list[Fact] — APIRouter\(\s*prefix\s*=\s*["']([^"']*) for the prefix; @\w+\.(get|post|put|delete|patch)\(\s*["']([^"']+)["']; handler = next (?:async\s+)?def (\w+); attrs handler = function name, framework: "fastapi".
  - parse_angular_routes(f) -> list[Fact] — files containing Routes; \{\s*path:\s*'([^']*)'\s*,\s*(?:component:\s*(\w+)|redirectTo:\s*'([^']*)'); kind ui.route, key = "/" + path ("" → "/"), attrs {path, component?, redirect_to?} (redirect_to with leading /).
  - parse_next_routes(f) -> list[Fact] — files named page.tsx|page.jsx|page.ts|page.js under an app/ dir; key = "/" + "/".join(parts after "app") (root → "/"); attrs {path, file}; start = end = 1; quote = first non-empty line.
  - parse_doc(f) -> list[Fact] — kind doc.existing, key = path, attrs {kind: "readme" if name starts with README (case-insensitive) else "docs", title: first heading text, headings: all #-heading texts}.
  - run_parsers(snap: Snapshot) -> list[Fact] — i18n → parse_i18n; is_test → parse_tests only; doc → parse_doc; .java/.kt → spring; .py → fastapi; .ts → angular; page.* → next. Skipped files → nothing.

- [ ] **Step 1: Write the failing tests** (inline fixture strings; build SourceFile with a helper sf(path, text) that sets lines=text.splitlines(), kind from the suffix, is_test from is_test_path).

~~~python
def test_i18n_json():
    facts = parse_i18n(sf("ui/src/assets/i18n/vi.json",
        '{\n  "ORDER": {\n    "SEARCH": "Tìm kiếm",\n    "APPROVE": "Duyệt đơn"\n  }\n}\n'))
    f = {x.attrs["key"]: x for x in facts}["ORDER.APPROVE"]
    assert (f.kind, f.key, f.attrs["text"], f.attrs["lang"], f.start) == (
        "ui.text", "ui/src/assets/i18n/vi.json:ORDER.APPROVE", "Duyệt đơn", "vi", 4)
    assert f.quote == '"APPROVE": "Duyệt đơn"'

def test_properties():
    f = parse_i18n(sf("src/main/resources/messages_en.properties", "order.approve=Approve\n"))[0]
    assert (f.attrs["key"], f.attrs["text"], f.attrs["lang"]) == ("order.approve", "Approve", "en")

JUNIT = """class OrderServiceTest {
    @Test
    void shouldRejectWhenStockEmpty() {
        assertThrows(IllegalStateException.class, () -> orderService.approve(1L));
    }
}
"""
def test_junit():
    f = parse_tests(sf("backend/src/test/java/a/OrderServiceTest.java", JUNIT))[0]
    assert f.attrs["name"] == "shouldRejectWhenStockEmpty" and f.attrs["suite"] == "OrderServiceTest"
    assert f.attrs["words"] == ["should", "reject", "when", "stock", "empty"]
    assert ["orderService", "approve"] in f.attrs["calls"] and f.attrs["kind"] == "unit"

def test_jest_and_pytest():
    j = parse_tests(sf("ui/src/a.spec.ts", "describe('OrderService', () => {\n  it('rejects when stock is empty', () => {});\n});\n"))[0]
    assert (j.attrs["name"], j.attrs["suite"]) == ("rejects when stock is empty", "OrderService")
    p = parse_tests(sf("tests/test_o.py", "class TestOrders:\n    def test_approve_pending_order(self):\n        pass\n"))[0]
    assert (p.attrs["name"], p.attrs["suite"]) == ("test_approve_pending_order", "TestOrders")

def test_spring_routes():
    text = FIXTURE_CONTROLLER  # paste the OrderController.java text from Task 10 into the test module
    facts = parse_spring_routes(sf("backend/src/main/java/com/acme/order/api/OrderController.java", text))
    assert [(f.key, f.attrs["handler"]) for f in facts] == [
        ("GET /api/orders", "OrderController.list"), ("POST /api/orders", "OrderController.create"),
        ("POST /api/orders/{id}/approve", "OrderController.approve")]

def test_fastapi_routes():
    text = 'router = APIRouter(prefix="/wiki")\n\n@router.post("/tasks")\nasync def submit_wiki_task(r):\n    pass\n@router.get("/api/wiki_cache", response_model=X)\nasync def read_wiki():\n    pass\n'
    assert [(f.key, f.attrs["handler"]) for f in parse_fastapi_routes(sf("api/routers/wiki.py", text))] == [
        ("POST /wiki/tasks", "submit_wiki_task"), ("GET /wiki/api/wiki_cache", "read_wiki")]

def test_angular_and_next_routes():
    a = parse_angular_routes(sf("ui/src/app/app.routes.ts", FIXTURE_ROUTES))  # app.routes.ts text from Task 10
    assert [(f.key, f.attrs.get("component"), f.attrs.get("redirect_to")) for f in a] == [
        ("/", None, "/orders"), ("/orders", "OrderListComponent", None),
        ("/orders/new", "OrderCreateComponent", None), ("/orders/:id", "OrderDetailComponent", None)]
    assert parse_next_routes(sf("src/app/[owner]/[repo]/page.tsx", "'use client';\n"))[0].key == "/[owner]/[repo]"
    assert parse_next_routes(sf("src/app/page.tsx", "x\n"))[0].key == "/"

def test_doc():
    f = parse_doc(sf("README.md", "# Order App\n\ntext\n\n## Modules\n\n## Build\n"))[0]
    assert (f.attrs["kind"], f.attrs["title"], f.attrs["headings"]) == ("readme", "Order App", ["Order App", "Modules", "Build"])
~~~

(The FastAPI router prefix applies to every route of the file, hence /wiki/api/wiki_cache.)

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_parsers.py -v -p no:cacheprovider → FAIL.
- [ ] **Step 3: Implement parsers.py** with the regexes above; facts conf="exact".
- [ ] **Step 4: Run to verify pass.** Expected: PASS.
- [ ] **Step 5: Run the full new suite.**

---

### Task 4: Per-file extraction with chunking and quote grounding

difficulty: hard — LLM prompt, chunk merge and grounding edge cases interact.
Checks covered: GA "file chunking"; FA App. A quote grounding; Review Focus 1, 2.

**Files:**
- Create: api/services/wiki/understanding/extract.py
- Modify: api/services/wiki/understanding/fake.py (add ECHO["extract"], ECHO["summarize.reduce"])
- Test: tests/backend/understanding/test_und_extract.py

**Interfaces:**
- Consumes: Run, tok, Settings (Task 2); SourceFile, Snapshot, Fact, Function, Call, FileSummary, KeySymbol, label, norm_ws (Task 1).
- Produces:
  - FACT_KINDS: dict[str, str] — allowed kinds and their attrs, used in the prompt and as the filter:
    ui.screen {template, title_key?}, ui.action {handler, label_key? | label?, form?}, ui.field {name, label_key? | label?, control}, ui.text {key? , text?, role}, ui.message {key? | text?, severity: error|warning|info|success}, ui.navigation {to}, ui.enable_condition {action, condition_text, kind: enabled|visible}, rule.validation {target, constraint: required|min|max|min_length|max_length|pattern|range|email|unique|custom, value?, message?, layer: ui|api|domain|db}, rule.guard {condition_text, negated, outcome: throw|return_error|redirect|message, message?, exception_type?, subjects[]}, rule.state_transition {entity, field, from[]?, to}, rule.calculation {target, expression_text}, auth.role {source}, auth.permission {subject, object, source: annotation|guard|config|template, layer: ui|api}, auth.filter {}, data.entity {table?, fields[{name, type, default?}], relations[{target, kind: composition|association}]}, data.enum {values[]}, data.table {comment}, data.column {table, type, nullable, default?, comment?}, data.effect {entity, op: create|read|update|delete, via}, notify.send {channel: email|sms|push|webhook, template?}, messaging.producer {topic, broker?}, messaging.consumer {topic, broker?}, job.scheduled {schedule, handler?}, contract.http.consumes {method, path}, contract.http.provides {method, path, handler}, config.value {name, value?}.
  - pydantic schema Extraction{purpose: str | None = None, key_symbols: list[KeySymbol] = [], side_effects: list[str] = [], notes: str = "", functions: list[XFunction] = [], facts: list[XFact] = []} with XFunction{name: str, qualified: str = "", start: int, end: int, calls: list[Call] = []}, XFact{kind: str, key: str, attrs: dict = {}, start: int, end: int, quote: str = ""}; SummaryOnly{purpose: str | None = None, key_symbols: list[KeySymbol] = [], side_effects: list[str] = [], notes: str = ""}.
  - number_lines(lines: list[str], start: int) -> str — each line as f"{n:4d}| {text}".
  - ground(quote: str, lines: list[str], start: int, end: int) -> bool (PC-3).
  - split_chunks(lines: list[str], limit: int, tokf: Callable[[str], int] = tok) -> list[tuple[int, int]] — 1-based inclusive ranges; boundaries at lines that open a block: indentation ≤ 4 columns (tab = 4), non-empty, not starting with }, ), ], and the next non-empty line is indented deeper; greedily pack segments while tokf(text) ≤ limit; a single segment over the limit is cut into line windows of at most limit tokens with an overlap between consecutive windows of 20 lines, at most a quarter of the window.
  - build_extract_prompt(f: SourceFile, a: int, b: int) -> str — exactly:
    ~~~
    SYSTEM  You extract facts from one source file for a code wiki. Use only the given text. Output one JSON object only.
            Lines are prefixed "NNNN| "; report original 1-based line numbers and never copy the prefixes into quotes.
            functions: every function, method and constructor: name, qualified ("Class.method", or name for free functions),
            start, end, calls [{name, line}]; write a call as "Type.method" when the receiver's type is declared in this file
            (field, parameter, constructor injection), else as written.
            facts: only these kinds: {one line per FACT_KINDS entry}. Each fact: kind, key, attrs, start, end, and quote:
            at least 8 characters copied verbatim from the cited lines.
            purpose ≤ 2 sentences; ≤ 8 key_symbols, each a name from functions; side_effects: I/O, state, external calls.
            JSON shape: {"purpose": "", "key_symbols": [{"name": "", "role": ""}], "side_effects": [], "notes": "",
                         "functions": [...], "facts": [...]}
    USER    <file path="{path}" lines="{a}-{b}" total="{len(lines)}">
            <source>
            {number_lines(lines[a-1:b], a)}
            </source>
            </file>
    ~~~
    (SYSTEM/USER are literal section headers in the single prompt string; the seam takes one string.)
  - @dataclass class FileExtraction: path: str; summary: FileSummary; functions: list[Function]; facts: list[Fact]; stats: dict[str, int].
  - async def extract_file(run: Run, f: SourceFile) -> FileExtraction.
  - async def extract_all(run: Run, snap: Snapshot) -> list[FileExtraction] — asyncio.gather over files of kind code/config, not test, not skipped (the Run semaphore bounds concurrency); results sorted by path.
  - assign_functions(facts: list[Fact], functions: dict[str, Function]) -> None — sets fact.fn to the innermost function of the same path with start ≤ fact.start ≤ end (smallest range; ties → larger start).
  - Stats keys: extract_calls, chunked_files, partial_files, extract_degraded, code_summaries, facts_kept, facts_dropped_ungrounded, facts_dropped_short_quote, facts_dropped_kind, functions_kept, functions_dropped.

Rules for extract_file:
- fewer than 3 non-blank lines in f.lines → no call; FileSummary(path, purpose=None, sources=[label(path,1,max(1,n))]), stats.code_summaries=1.
- limit = min(run.settings.B("summarizer"), run.settings.file_max_tokens) − tok(build_extract_prompt(f, 1, 0)); line tokens are counted with the NNNN|  prefix; whole file if tok("\n".join(lines)) ≤ limit, else split_chunks; more than max_chunks → keep the first 8, partial=True.
- Each chunk: run.call_json(prompt, Extraction, step="extract"). None for the only/each chunk → that chunk contributes nothing; all None → degraded=True summary (purpose=None), stats.extract_degraded=1.
- Several chunks: one run.call_json(reduce_prompt, SummaryOnly, step="summarize.reduce") with prompt SYSTEM You merge partial summaries of one source file. JSON only: {"purpose","key_symbols","side_effects","notes"}, same limits.\nUSER <file path="…" total="…"> + one <part lines="a-b">purpose; key symbols</part> per chunk + </file>. Functions/facts of chunks are concatenated; duplicates by (qualified, start) / (kind, key, start) dropped.
- Function kept when 1 ≤ start ≤ end ≤ n and name occurs in lines start … min(end, start+5); qualified defaults to name; calls with a line outside [start, end] dropped.
- Fact kept when kind ∈ FACT_KINDS (else facts_dropped_kind), quote has ≥ 8 non-space chars (else facts_dropped_short_quote), ground() holds (else facts_dropped_ungrounded); end clamped to n.
- summary.key_symbols truncated to 8; sources = [label(path,1,n)] + [label(path, fn.start, fn.end) for key symbols whose name matches a kept function's name].

ECHO["extract"] returns '{"purpose": null, "functions": [], "facts": []}'; ECHO["summarize.reduce"] returns '{"purpose": "Merged summary", "key_symbols": []}'.

- [ ] **Step 1: Write the failing tests**

~~~python
LINES = [f"line {i}" for i in range(1, 41)]
LINES[19] = "    if (order.getStatus() != OrderStatus.PENDING) {"

def test_ground_window_and_tolerance():
    q = "if (order.getStatus() != OrderStatus.PENDING) {"
    assert ground(q, LINES, 20, 20) and ground(q, LINES, 23, 25)       # ±3
    assert not ground(q, LINES, 10, 12)                                # right text, wrong place
    assert ground("  if (order.getStatus()   !=\n OrderStatus.PENDING) {", LINES, 20, 20)
    assert ground("  20| if (order.getStatus() != OrderStatus.PENDING) {", LINES, 20, 20)

async def test_ground_short_quote_dropped():
    # file of 12 lines; LLM returns facts with quotes "}" and "line 3 x"
    ...assert ex.stats["facts_dropped_short_quote"] == 1 and ex.stats["facts_dropped_ungrounded"] == 1

def test_split_chunks():
    lines = (["def a():"] + ["    x = 1"] * 30 + ["def b():"] + ["    y = 2"] * 30)
    words = lambda s: len(s.split())
    assert split_chunks(lines, 200, words) == [(1, 62)]
    assert split_chunks(lines, 100, words) == [(1, 31), (32, 62)]
    big = ["class C {"] + ["    z = 3;"] * 100 + ["}"]
    ch = split_chunks(big, 300, words)
    assert ch[0][0] == 1 and ch[1][0] == ch[0][1] - 19   # 20-line overlap
    assert all(words("\n".join(big[a-1:b])) <= 300 for a, b in ch)

async def test_small_and_test_files_make_no_call():
    run = Run.create(FakeLLM())                     # any call would raise KeyError
    ex = await extract_file(run, sf("a.py", "x = 1\n\n\nx = 2\n"))   # 2 non-blank lines
    assert ex.summary.purpose is None and ex.stats["code_summaries"] == 1
    assert await extract_all(run, {"tests/test_a.py": sf("tests/test_a.py", "x\n" * 20)}) == []

async def test_extract_keeps_valid_and_drops_invalid():
    # 12-line file; answer has: function ok (2-4), function out of range (start 30), function whose name is not
    # on its lines, fact kind "foo.bar", one grounded fact inside the ok function, call with line 9 for function 2-4
    ...
    assert [f.qualified for f in ex.functions] == ["C.ok"]
    assert ex.functions[0].calls == []                       # call line outside the range dropped
    assert [f.kind for f in ex.facts] == ["rule.guard"] and ex.stats["facts_dropped_kind"] == 1
    assert ex.summary.sources == ["a.py:1-12", "a.py:2-4"]   # key symbol "ok" found

async def test_extract_degraded_on_bad_json():
    run = Run.create(FakeLLM({"extract": "sorry, no", "extract.repair": "still no"}))
    ex = await extract_file(run, sf("a.py", "x = 1\n" * 12))
    assert ex.summary.degraded and ex.functions == [] and ex.stats["extract_degraded"] == 1

async def test_chunked_file_reduce():
    # Settings.with_budget("summarizer", 400) and a 300-line file → ≥ 2 extract calls + 1 summarize.reduce
    ...
    steps = [s for s, _, _ in fake.calls]
    assert steps.count("extract") >= 2 and steps.count("summarize.reduce") == 1 and ex.summary.chunks >= 2

async def test_max_chunks_partial():
    # Settings.with_budget("summarizer", 200), 2000-line file → exactly 8 extract calls, partial True
    ...
~~~

(Fill the ... with the inputs described in the comment; each FakeLLM answer is a JSON string built with json.dumps.)

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_extract.py -v -p no:cacheprovider → FAIL.
- [ ] **Step 3: Implement extract.py** per the rules above; add the two ECHO entries.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 5: Graph — template binding, call resolution, HTTP links, fan-in, entries, reach, components

difficulty: hard — several interacting resolution rules.
Checks covered: FA App. A substitutes (calls by unique name, fan-in, BFS depth ≤ 6, components = directories); Review Focus 3.

**Files:**
- Create: api/services/wiki/understanding/graph.py
- Test: tests/backend/understanding/test_und_graph.py

**Interfaces:**
- Consumes: Task 1 records, Snapshot; ident_words.
- Produces:
  - bind_templates(facts: list[Fact], snap: Snapshot) -> None (PC-7). ui.screen.attrs.template is resolved relative to the screen fact's file directory (./x.html → <dir>/x.html). For facts in that template file: attrs["screen"] = <screen key>; ui.action.key = f"{screen}#{handler}"; auth.permission with layer=="ui" and an object without # → f"{screen}#{object}"; same for ui.enable_condition.attrs.action; ui.field.key = f"{screen}.{attrs.name}"; ui.text with role=="title" → attrs["screen"] set. Facts in the screen's own .ts file also get attrs["screen"].
  - resolve_calls(functions: dict[str, Function]) -> tuple[list[Edge], dict[str, int]] (PC-5); stats keys calls_exact, calls_inferred, calls_ambiguous, calls_unknown; self-calls skipped; edges keep the call line.
  - norm_http_path(path: str) -> str (PC-8).
  - link_http(facts: list[Fact], functions: dict[str, Function]) -> list[Edge] — one kind="link" edge per (consumer fact with fn) × (matching provider); provider handler function = function in the provider fact's file whose qualified == attrs.handler or whose name equals the last segment of attrs.handler and whose range contains the fact's end line.
  - fan_in(edges: list[Edge]) -> dict[str, int] — distinct callers over kind=="call".
  - resolve_test_targets(facts: list[Fact], functions: dict[str, Function]) -> None — sets attrs["targets"] (function ids) of each test.case from attrs["calls"] by PC-5 rule (1) then (3).
  - resolve_action_handler(fact: Fact, functions) -> str | None — function in the screen's .ts file (same directory, template stem with .html→.ts) whose name is attrs.handler; else the unique function with that name.
  - find_entries(facts, functions, edges, max_depth: int = 6) -> list[Entry] (PC-9) — sorted by id; reach and truncated from reach(); effects = ids of facts with fn in reach and kind in data.effect, notify.send, messaging.producer, plus contract.http.consumes facts in reach that have no outgoing link edge; write per FA §0; entities[e] = max(weight) with write 2, read 1. job entries: job.scheduled facts with fn (or attrs.handler resolved by unique name); consumer: messaging.consumer with fn.
  - reach(start: str, edges: list[Edge], max_depth: int = 6) -> tuple[list[str], bool] — BFS over call and link edges (outgoing edges of a node visited in (line, dst) order), start at depth 0; truncated = a node at depth max_depth has an outgoing edge to an unvisited node.
  - build_components(snap: Snapshot, functions, facts, fanin: dict[str, int]) -> dict[str, Component] — from files with kind code/config/i18n, not test, not skipped (PC-6); unit = part of the key before the first / (or (root)); loc = Σ lines; fan_in = Σ fan-in of functions in its files; fact_count = facts in its files.
  - component_edges(edges, functions, snap) -> dict[tuple[str, str], int] — call edges between different components, counted.

- [ ] **Step 1: Write the failing tests**

~~~python
def fn(path, q, start, end, calls=()):
    return Function(id=f"{path}::{q}", name=q.split(".")[-1], qualified=q, path=path, start=start, end=end,
                    calls=[Call(name=n, line=l) for n, l in calls])

def test_resolve_calls_duplicate_names():
    fs = {f.id: f for f in [
        fn("a/A.java", "A.save", 1, 5), fn("b/B.java", "B.save", 1, 5), fn("u/U.java", "U.helper", 1, 3),
        fn("c/C.java", "C.run", 1, 9, [("save", 2), ("bRepo.save", 3), ("B.save", 4), ("helper", 5), ("nothere", 6)]),
        fn("a/A.java", "A.go", 6, 9, [("save", 7)]),
        fn("b/B.java", "B.go", 6, 9, [("this.save", 7)])]}
    fs["c/C.java::C.run"].calls.append(Call(name="b.save", line=8))
    edges, st = resolve_calls(fs)
    got = sorted((e.src.split("::")[1], e.dst.split("::")[1], e.conf) for e in edges)
    assert got == [("A.go", "A.save", "inferred"), ("B.go", "B.save", "exact"),
                   ("C.run", "B.save", "exact"), ("C.run", "B.save", "exact"), ("C.run", "U.helper", "inferred")]
    assert st["calls_ambiguous"] == 2 and st["calls_unknown"] == 1   # "save", "bRepo.save" (method name not unique); "nothere"

def test_link_http():
    # consumer fn F in ui/api.ts with consumes POST "/api/orders/{id}/approve" and GET "{env.api}/api/orders?x=1";
    # provider facts POST /api/orders/{id}/approve handler Ctl.approve, GET /api/orders handler Ctl.list, PUT /api/orders
    ...
    assert sorted((e.dst.split("::")[1], e.conf) for e in links) == [("Ctl.approve", "exact"), ("Ctl.list", "inferred")]
    assert norm_http_path("https://h:8080/api/orders/:id/?q=1") == "/api/orders/{}"

def test_reach_depth_and_truncation():
    chain = [fn("x.py", f"f{i}", i * 10, i * 10 + 5, [(f"f{i+1}", i * 10 + 1)] if i < 8 else []) for i in range(9)]
    fs = {f.id: f for f in chain}
    edges, _ = resolve_calls(fs)
    r, trunc = reach("x.py::f0", edges, 6)
    assert len(r) == 7 and r[0] == "x.py::f0" and trunc

def test_entries_and_effects():
    # action fact (ui.action key "S#go", handler "go") in s.html bound to screen S (s.ts has fn S.go calling Api.go);
    # Api.go has consumes POST /x linked to Ctl.post; Ctl.post calls Svc.do; Svc.do has data.effect update Order
    # and data.effect read Customer; an unlinked provides GET /health with handler Ctl.health; a job.scheduled in Svc.tick
    ...
    assert [e.id for e in entries] == ["endpoint:GET /health", "job:<job key>", "ui_action:S#go"]
    ui = entries[-1]
    assert ui.write and ui.entities == {"Order": 2, "Customer": 1} and ui.screen == "S"

def test_bind_templates_rewrites_keys():
    # ui.screen key OrderDetailComponent template ./order-detail.component.html in ui/src/app/orders/order-detail.component.ts;
    # html facts: ui.action handler approve (key "x#approve"), auth.permission object "approve" layer ui
    ...
    assert action.key == "OrderDetailComponent#approve" and perm.attrs["object"] == "OrderDetailComponent#approve"

def test_test_targets():
    # test.case attrs.calls [["orderService","approve"], ["Map","of"]] with OrderService.approve and OrderController.approve defined
    ...
    assert t.attrs["targets"] == ["backend/…/OrderService.java::OrderService.approve"]

def test_components_exclude_tests_and_docs():
    # snapshot with README.md, a/x.py (10 lines), a/y.py (5 lines), tests/test_x.py
    ...
    assert list(comps) == ["a"] and comps["a"].loc == 15
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_graph.py -v -p no:cacheprovider
- [ ] **Step 3: Implement graph.py.** Resolution per PC-5; for rule (1) a class name is qualified.split(".")[-2] when qualified has a dot.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 6: Roll-up summaries with reduce

difficulty: normal — GA A2 pseudo-code is complete.
Checks covered: GA "reduce".

**Files:**
- Create: api/services/wiki/understanding/rollup.py
- Modify: api/services/wiki/understanding/fake.py (add ECHO["rollup.component"], ECHO["rollup.repo"])
- Test: tests/backend/understanding/test_und_rollup.py

**Interfaces:**
- Consumes: Run, tok (Task 2); Understanding, ComponentSummary, RepoSummary, FileSummary (Task 1); component_edges, fan_in (Task 5).
- Produces:
  - async def reduce(run: Run, head: str, items: list[str], schema: type[T], *, step: str, level: int = 1) -> T | None — GA A2: fits B(summarizer) → one call; else greedy groups of items with tok ≤ B − tok(head) (an item larger than that forms its own group), partial calls in parallel, level == 4 → merge_by_code(partials) else recurse with the partials rendered as items (model_dump_json()).
  - merge_by_code(partials: list[T]) -> T — first non-empty purpose; list fields = ordered union (dedupe by model_dump_json() of items); notes joined by " ".
  - async def summarize_components(run: Run, u: Understanding) -> dict[str, ComponentSummary] — per component in parallel; items = one line per file summary <item path="{path}" fan_in="{n}">{purpose}; symbols: a, b</item> ordered by file fan-in desc then path; head = SYSTEM You summarize one component of a repository for a code wiki. Use only the given text. JSON only: purpose, responsibilities, key_files (≤ 10, {path, role}), interfaces ({name, kind, role}), depends_on (component keys), notes.\nUSER <component key="…" files="n" loc="n"> + fact kind counts + top 10 cross-component edges as a -> b (n); drops key_files whose path is not an item and depends_on not in u.components; truncates key_files to 10; sources = union of children's sources, children ranked by (named in key_files first, then file fan-in desc, then path), cut to 20; None → ComponentSummary(key, degraded=True, sources=...).
  - async def summarize_repo(run: Run, u: Understanding, readme_text: str) -> RepoSummary — one call_json(step="rollup.repo"); prompt = SYSTEM You summarize a repository for a code wiki. Use only the given text. JSON only: purpose, domain, architecture_style, main_flows (≤ 8, {name, components}), notes.\nUSER <build_files>…</build_files><entries>counts by kind</entries><components> one line per component (key: purpose; responsibilities) </components><readme> README cut to its first 2000 tokens </readme>; build files = paths named package.json, pom.xml, build.gradle, build.gradle.kts, pyproject.toml, go.mod, Cargo.toml, *.csproj, Dockerfile, docker-compose*.yml; main_flows cut to 8 and component names not in u.components dropped; None → RepoSummary().
  - ECHO["rollup.component"] → {"purpose": "Component <key from the <component key=…> tag>", "responsibilities": [], "key_files": [first 3 item paths with role "main"], "interfaces": [], "depends_on": [], "notes": ""}; ECHO["rollup.repo"] → {"purpose": "Repository summary", "domain": "", "architecture_style": "layered", "main_flows": [], "notes": ""}.

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_reduce_single_call_when_fits():
    run = Run.create(FakeLLM({"rollup.component": '{"key": "c", "purpose": "P"}'}))
    out = await reduce(run, "head", ["a", "b"], ComponentSummary, step="rollup.component")
    assert out.purpose == "P" and len(run.meter.records) == 1

async def test_reduce_splits_and_merges():
    s = Settings().with_budget("summarizer", 300)
    answers = iter([json.dumps({"key": "c", "purpose": f"P{i}", "responsibilities": [f"r{i}"]}) for i in range(100)])
    run = Run.create(FakeLLM({"rollup.component": lambda p: next(answers)}), s)
    items = [("word " * 60).strip() for _ in range(10)]      # ~60 tokens each
    out = await reduce(run, "head", items, ComponentSummary, step="rollup.component")
    assert len(run.meter.records) > 1 and out.purpose.startswith("P")

async def test_reduce_stops_at_level_4():
    s = Settings().with_budget("summarizer", 300)
    run = Run.create(FakeLLM({"rollup.component": '{"key": "c", "purpose": "' + "x " * 200 + '", "responsibilities": ["r"]}'}), s)
    out = await reduce(run, "h", ["y " * 200] * 3, ComponentSummary, step="rollup.component")
    assert out is not None and out.responsibilities == ["r"]   # merged by code, no infinite recursion

async def test_component_summary_drops_unknown_entries():
    # u with component "a" (files a/x.py, a/y.py) and "b"; answer key_files [a/x.py, zzz.py], depends_on [b, nope]
    ...
    assert [k.path for k in cs.key_files] == ["a/x.py"] and cs.depends_on == ["b"] and len(cs.sources) <= 20

async def test_component_summary_degraded():
    run = Run.create(FakeLLM({"rollup.component": "bad", "rollup.component.repair": "bad"}))
    ...
    assert out["a"].degraded

async def test_repo_summary_readme_toggle():
    fake = FakeLLM({"rollup.repo": '{"purpose": "R", "main_flows": [{"name": "f", "components": ["a", "zz"]}]}'})
    run = Run.create(fake)
    rs = await summarize_repo(run, u, "# Title\nREADME BODY")
    assert rs.main_flows[0].components == ["a"] and "README BODY" in fake.calls[-1][1]
    await summarize_repo(run, u, "")
    assert "README BODY" not in fake.calls[-1][1]
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_rollup.py -v -p no:cacheprovider
- [ ] **Step 3: Implement rollup.py and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 7: Business labels (FA §2)

difficulty: normal — weights and hops are fixed by FA-LBL-01..05 and PC-10.
Checks covered: AC-70 (synthetic part; the fixture part is in Task 11).

**Files:**
- Create: api/services/wiki/understanding/labels.py
- Test: tests/backend/understanding/test_und_labels.py

**Interfaces:**
- Consumes: Understanding, Fact, Label (Task 1); ident_words, jaccard, norm_name.
- Produces:
  - node_of(f: Fact) -> str = f.id.
  - text_for_key(u: Understanding, key: str, language: str) -> tuple[str, str] | None — (text, lang) of the ui.text (i18n) whose attrs.key == key, preferring lang == language, then the default locale (en, else default), then the first by path.
  - compute_labels(u: Understanding, *, language: str = "en") -> dict[str, list[Label]]:
    1. Seeds (FA-LBL-01, origin = weight): ui.action with label_key/label → operation 1.0 on the action; ui.text role title bound to a screen → thing 1.0 on ui.screen:<screen>; ui.field label_key/label → thing 1.0 on the field; data.column.attrs.comment → thing 0.9 on the column; data.table.attrs.comment → thing 0.9 on the data.entity whose attrs.table equals the table key; rule.guard.attrs.message → operation 0.7 on the guard; ui.message text (resolved via text_for_key) → operation 0.7 on its fn; test.case name (" ".join(words)) → operation 0.6 on each target; doc.existing heading with jaccard(text_words(heading), ident_words(node name)) ≥ 0.5 → 0.4 on that function/entity; identifier label " ".join(ident_words(name)), weight 0.3, on every function (operation) and data.entity (thing), lang="".
    2. Operation propagation: from each ui.action seed, hop 1 to its handler (resolve_action_handler), then BFS over call + link edges; weight × 0.7 per hop, at most 4 hops; the action seed id is recorded per reached node.
    3. Thing propagation: field label → data.column whose last name segment has the same "".join(ident_words(…)) (customer_name ≡ customerName), weight × 0.49; screen title → the entity with the largest summed weight in entities of the screen's entries, × 0.7.
    4. Same text reaching a node through several paths: 1 − Π(1 − wᵢ); sources = union of seed ids.
    5. A function reached by operation labels from more than 5 distinct actions keeps only its identifier label.
    6. Per node keep the top 3 non-identifier labels by (tier, −score, text) with tier 1 = origin ≥ 0.9, tier 2 = the rest (FA-LBL-05 v1.1), then append the identifier label when the node has one (it takes no place among the 3); scores rounded to 4 decimals.
  - top_business_label(labels: list[Label]) -> Label | None (PC-10).

- [ ] **Step 1: Write the failing tests**

~~~python
def test_operation_label_four_hops():
    # u: i18n ui.text key ORDER.APPROVE "Duyệt đơn" (vi); action S#approve (label_key ORDER.APPROVE, handler approve)
    # functions S.approve -> Api.approve -(link)-> Ctl.approve -> Svc.approve -> Repo.mark
    ...
    lab = compute_labels(u, language="vi")
    svc = {l.text: l for l in lab[SVC]}
    assert svc["Duyệt đơn"].score == 0.2401 and svc["Duyệt đơn"].cls == "operation"
    assert "Duyệt đơn" in {l.text for l in lab[CTL]}
    assert "Duyệt đơn" not in {l.text for l in lab.get(REPO, [])}

def test_shared_helper_keeps_identifier_only():
    # 6 actions A1..A6 (labels L1..L6) with handlers H1..H6 all calling helper "formatMoney"
    ...
    assert [l.text for l in lab[HELPER]] == ["format money"]

def test_paths_combine():
    # same action reaches node N via a 2-hop path (0.49) and a 3-hop path (0.343)
    ...
    assert {l.text: l.score for l in lab[N]}["Duyệt đơn"] == 0.6649

def test_thing_labels():
    # data.table orders comment "Đơn hàng"; entity Order table orders; column orders.customer_name comment "Tên khách hàng";
    # ui.field customerName label_key ORDER.CUSTOMER_NAME ("Tên khách hàng")
    ...
    assert ("Đơn hàng", 0.9) in {(l.text, l.score) for l in lab["data.entity:Order"]}
    col = {l.text: l.score for l in lab["data.column:orders.customer_name"]}
    assert col["Tên khách hàng"] == 0.949   # comment 0.9 and field label 1.0 × 0.49 → 1 − 0.1 × 0.51
~~~


~~~python
def test_test_and_guard_labels():
    # test.case shouldRejectWhenStockEmpty targets Svc.approve; guard with message "Insufficient stock" in Svc.approve
    ...
    assert ("should reject when stock empty", 0.6) in {(l.text, l.score) for l in lab[SVC]}
    assert "should reject when stock empty" not in {l.text for l in lab.get(REPO, [])}   # not propagated
    assert lab[GUARD_ID][0].text == "Insufficient stock" and "Insufficient stock" not in {l.text for l in lab[SVC]}

def test_top_business_label():
    labs = [Label(text="approve", cls="operation", score=0.3, origin=0.3, sources=[]),
            Label(text="should reject", cls="operation", score=0.6, origin=0.6, sources=[]),
            Label(text="Duyệt đơn", cls="operation", score=0.24, origin=1.0, sources=[])]
    assert top_business_label(labs).text == "Duyệt đơn"
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_labels.py -v -p no:cacheprovider
- [ ] **Step 3: Implement labels.py.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 8: System Brief skeleton (FA §3.2)

difficulty: hard — FA-BRF-03 grouping has seven ordered rules.
Checks covered: FA-BRF-01..07; AC-83 (capability id stable under entry rename); Review Focus 7.

**Files:**
- Modify: api/services/wiki/understanding/model.py (add Brief records; change Understanding.brief to Brief | None)
- Create: api/services/wiki/understanding/brief.py
- Test: tests/backend/understanding/test_und_brief.py

**Interfaces:**
- Consumes: Understanding, Entry, Fact, Label (Task 1); compute_labels output in u.labels (Task 7); jaccard, text_words, norm_name.
- Produces (model.py, FA §3.1; evidence = fact ids or labels; Confidence = Literal["confirmed","inferred","unknown"]):
  - TextItem{text: str = "", confidence: Confidence = "unknown", evidence: list[str]}
  - Actor{id, name, kind: Literal["human","system","timer","device"], roles: list[str], confidence, evidence}
  - Capability{id, code, name: str = "", description: str = "", actors: list[str], entries: list[str], screens: list[str], entities: list[str], key_flows: list[str], confidence, evidence, primary_entity: str | None = None, route_prefix: str | None = None}
  - BriefEntity{id, name, business_name: str = "", description: str = "", states: list[str], confidence, evidence}
  - ExternalSystem{id, name, kind: Literal["http","db","queue","file","mail","other"], direction: Literal["in","out","both"], contracts: list[str], confidence, evidence}
  - GlossaryEntry{term, meaning, source, confidence}
  - Unknown{id, kind, subject, question: str = "", impact: int = 0, status: Literal["open","resolved","report_only"], answer: str | None = None, evidence: list[str]}
  - Brief{purpose: TextItem, domain: TextItem, actors: list[Actor], capabilities: list[Capability], entities: list[BriefEntity], external_systems: list[ExternalSystem], deployment_units: list[str], stack: list[str], glossary: list[GlossaryEntry], unknowns: list[Unknown], stats: dict[str, int], digest: str = ""}
- Produces (brief.py):
  - capability_code(name: str, taken: set[str]) -> str (PC-11); capability_id(basis: str) -> str (PC-11).
  - status_field(entity: Fact) -> str | None — first field whose type is a data.enum key or whose name matches (?i)status|state|stage|phase.
  - build_skeleton(u: Understanding) -> Brief — fills actors (FA-BRF-01; ids actor-<lower name>; "External client" = system-kind actor when any endpoint entry exists; "User" only when screens exist and no auth.role), capabilities (FA-BRF-03 rules 1–7 below; name = top thing label of the primary entity or the entity name, confidence="unknown" until Task 9), entities (FA-BRF-04, ordered by number of entries touching them desc, then name; states = enum values of status_field ∪ transition from/to values, sorted), external_systems (FA-BRF-05: unlinked contract.http.consumes grouped by host (urlparse netloc) or by the dollar-brace {…} placeholder name, kind http, direction out; notify.send per channel → name = channel, kind mail for email else other; messaging.* → kind queue, name attrs.broker or topic; config.value whose name matches (?i)datasource|database|db\.url|database_url → kind db), key_flows (FA-BRF-06, PC-12, ≤ 3 entry ids), deployment_units (directories of build files, see Task 6), stack (sorted language names from file suffixes: .py Python, .ts/.tsx TypeScript, .js/.jsx JavaScript, .java Java, .kt Kotlin, .cs C#, .go Go, .sql SQL, .html HTML). Items without evidence are not stored (evidence: capability → its entry fact ids; actor → role fact ids, or entry fact ids; entity → entity fact id; external system → its fact ids).
  - Capability rules (FA-BRF-03), in order:
    1. primary entity of an entry = max weight in entry.entities; ties → largest word overlap between the entity's labels and the entry's top label; then alphabetical.
    2. entries without entity → primary entity of the majority of entries on the same screen; else group key route:<first two path segments> from the entry fact's path (endpoint/consumes) — e.g. /api/reports/daily → /api/reports; else component:<component of the handler>.
    3. entities related by relations[].kind == "composition" (or an owning foreign key in relations) merge into the owner's group (owner = entity that declares the relation).
    4. a group with one entry merges into the group with the highest 0.5·J(entities) + 0.3·J(label words) + 0.2·J(components of reach) when ≥ 0.3, else into group "Other" (code="OTH").
    5. a group with more than 12 write entries is split by screen (entries without screen stay together).
    6. more than 25 groups → repeatedly merge the smallest group into its most similar group until 25.
    7. id by PC-11 from the primary entity (or route/component basis); codes assigned in order of descending entry count, then id.

- [ ] **Step 1: Write the failing tests** (build Understanding objects directly; helper mk_u(entries=..., facts=..., labels=...)).

~~~python
def test_actors_backend_only():
    # facts: auth.role ADMIN; job.scheduled; one endpoint entry, no ui.screen
    b = build_skeleton(u)
    assert [(a.name, a.kind) for a in b.actors] == [("ADMIN", "human"), ("External client", "system"), ("Timer", "timer")]

def test_actors_user_when_screens_and_no_roles():
    ...
    assert [a.name for a in b.actors] == ["User"]

def test_capability_grouping():
    # e1 ui_action writes Order(2) reads Customer(1) on screen S1; e2 reads Order on S2; e3 no entity on S1;
    # e4 endpoint /api/reports/daily no entity; e5 writes OrderItem (Order declares composition OrderItem)
    b = build_skeleton(u)
    groups = {c.code: sorted(c.entries) for c in b.capabilities}
    assert groups == {"ORD": ["e1", "e2", "e3", "e5"], "OTH": ["e4"]}     # e4 single → similarity < 0.3 → Other

def test_split_and_merge_limits():
    # 14 write entries on Order, 7 on screen A and 7 on screen B → two capabilities (ORD, ORDE)
    ...
    assert sorted(c.code for c in b.capabilities) == ["ORD", "ORDE"]

def test_codes_and_ids_stable():
    assert capability_code("Order", set()) == "ORD" and capability_code("Ordinal", {"ORD"}) == "ORDI"
    assert capability_code("Or", set()) == "ORX"
    b1 = build_skeleton(u); u2 = rename_handler(u, "S.approve", "S.approveOrder")   # helper in the test
    assert [c.id for c in build_skeleton(u2).capabilities] == [c.id for c in b1.capabilities]   # AC-83 part

def test_entities_external_flows():
    # Order (status: OrderStatus enum PENDING/APPROVED/CANCELLED) touched by 2 entries, Customer by 1;
    # consumes POST "dollar-brace {payment.url}/charge" unlinked; notify.send email
    ...
    assert [e.name for e in b.entities] == ["Order", "Customer"]
    assert b.entities[0].states == ["APPROVED", "CANCELLED", "PENDING"]
    assert sorted((x.name, x.kind) for x in b.external_systems) == [("email", "mail"), ("payment.url", "http")]
    assert len(b.capabilities[0].key_flows) <= 3
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_brief.py -v -p no:cacheprovider
- [ ] **Step 3: Implement the records and brief.py.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 9: Brief naming with consensus, verification, unknowns, self-resolution, digest

difficulty: hard — consensus and the four verification rules are subtle.
Checks covered: AC-71, AC-72, AC-73; FA-BRF-10..15, 20..24, 30..32, 3.6, 50 at experiment scope.

**Files:**
- Create: api/services/wiki/understanding/brief_naming.py
- Modify: api/services/wiki/understanding/fake.py (add ECHO["brief.capability"], ["brief.entity"], ["brief.purpose"], ["brief.glossary"], ["brief.question"])
- Test: tests/backend/understanding/test_und_brief_naming.py

**Interfaces:**
- Consumes: Run (Task 2); Brief and records (Task 8); Understanding, Snapshot; u.labels; top_business_label; bm25_scores, text_words, norm_name, norm_ws, jaccard.
- Produces:
  - Schemas: CapVote{name: str, description: str, actors: list[str] = []}, EntityVote{items: list[{id, business_name, description}]}, PurposeVote{purpose: str, domain: str}, GlossVote{items: list[{term, meaning}]}, Answer{answer: str, quote: str = "", label: str = ""}.
  - PHRASINGS: tuple[str, str, str] — three fixed instructions: "Name the business capability these items serve.", "What business area do these items belong to? Give it a short name.", "Summarize, as a capability name and description, what users achieve with these items.".
  - capability_items(u, brief, cap) -> list[tuple[str, str, bool]] — numbered evidence (ref "E<n>", text, exact) in this order: entries (entry kind + top label), entities (text f"entity {name}: {top thing label or name}"), up to 20 ui.text of its screens, up to 10 test names targeting its reach, purposes of the components of its handlers, doc.existing headings with word overlap; exact = the item's fact has conf=="exact".
  - async def name_capabilities(run, u, brief) -> None — per capability, settings.consensus_votes calls step="brief.capability", temperature=0.2; vote v uses items rotated left by v·len//3 and PHRASINGS[v % 3]; prompt SYSTEM You name one business capability of a software system from evidence. Use only the items. JSON only: {"name": ≤ 60 chars in {language}, "description": ≤ 400 chars, every sentence ends with at least one reference like [E1], "actors": ids from <actors>}.\nUSER <phrasing>…</phrasing><actors>id: name…</actors><items> one line per item [E1] text </items>. Consensus (FA-BRF-12): words = set(text_words(norm_name(name))); medoid = vote with the highest mean pairwise Jaccard (ties → lowest index); mean ≥ 0.4 → its name, else fallback name (Task 8 name) + Unknown(kind="capability_naming", status="open", subject=cap.id). Description = the medoid's (or the first valid vote's) sentences kept by verify_sentence; confirmed when every referenced item is exact and another vote cites one of the same refs, else inferred; capability confidence = inferred if any kept sentence is inferred or naming fell back, else confirmed. Actors = ids named by ≥ 2 votes ∪ actors of auth.permission subjects on its entries' actions/screens/handlers.
  - TECH_CLAIMS: dict[str, set[str]] = kafka, rabbitmq, activemq, sqs, pubsub → {messaging.producer, messaging.consumer}; redis, memcached → {config.value}; postgresql, postgres, mysql, oracle, sqlite, mongodb, sql server → {data.entity, data.column, data.table}; smtp, sendgrid → {notify.send}; elasticsearch, opensearch → {config.value}.
  - verify_sentence(sentence: str, refs: dict[str, Any], *, u: Understanding, cap: Capability | None) -> bool — FA-BRF-20 (every [E\d+]/[C\d+] ref exists, at least one ref), FA-BRF-21 (PC-14: a word in TECH_CLAIMS needs a fact of a mapped kind or the name in some fact quote, case-insensitive), FA-BRF-22 (every integer not inside a ref must equal the number of referenced items, the number of entries of a referenced capability, or a number occurring in a referenced item's text), FA-BRF-23 (an entity name or component key's last segment occurring as a word must be in cap.entities or in the components of its entries' reach). brief.stats["removed_sentences"] counts failures (FA-BRF-24).
  - async def name_entities(run, u, brief) -> None — 15 entities per call per vote (step="brief.entity"), prompt lists <entity id="Order" labels="Đơn hàng|order"> with columns and comments; business_name = first vote value whose norm_name is shared by ≥ 2 votes (original spelling of the first such vote), else top thing label, else name; description = first vote's description whose sentences survive verify_sentence.
  - async def name_purpose(run, u, brief) -> None — FA-BRF-14, votes on step="brief.purpose" with capability names/descriptions numbered [C1…] + repo summary; medoid rule on purpose; fallback brief.purpose.text = repo_summary.purpose, confidence inferred.
  - async def build_glossary(run, u, brief) -> None — PC-13 candidates, 20 per call, votes; meaning given by ≥ 2 votes (normalized) wins, else Unknown(kind="abbreviation", status="open") (not resolved in the experiment).
  - raise_unknowns(u: Understanding, brief: Brief) -> None — FA-BRF-30 kinds: unresolved_contract (unlinked consumes whose path contains dollar-brace or a config key), component_purpose (degraded component summary, or last segment in util, common, helper, misc, core, base, shared with ≥ 10 files), entity_meaning (no label ≥ 0.5), orphan_entry (write entry, no label > 0.3 other than identifier, no entity), state_gap (enum value without incoming transition other than the initial state — initial = field default or column default; subject Entity.field:VALUE; and transitions without from), ui_only_permission, truncated_flow (entry truncated); report-only kinds get status="report_only"; impact = number of capabilities + entries referencing the subject; ids unk-<kind>-<n> in raise order.
  - async def resolve_unknowns(run, u, snap, brief) -> None — only kinds unresolved_contract, component_purpose, capability_naming, in descending impact, at most settings.max_questions; one call each (step="brief.question") with labelled excerpts <excerpt label="path:a-b">…</excerpt>; excerpts: for unresolved_contract the variable name X (inside dollar-brace {…}) searched by BM25 over 7-line windows of files named docker-compose*.yml, *.yaml, *.yml, application*.properties, *.env.example, values*.yaml (top 5; .env files are never read); for component_purpose signatures of its top 10 callers by fan-in plus names of tests targeting it; for capability_naming all its labels. Answer accepted only if norm_ws(quote) occurs in norm_ws(text of the excerpt with that label) and the answer is not "not in the excerpts" (case-insensitive) → status="resolved", answer, evidence [label].
  - make_digest(brief: Brief, max_tokens: int = 1500) -> str — lines: Purpose: …, Domain: …, Actors: a, b, Capabilities: + - CODE name: first sentence, Entities: business names, External systems: …, Open questions: N; while over max_tokens drop the capability with the fewest entries.
  - async def build_brief(run, u, snap) -> Brief — build_skeleton → name_capabilities → name_entities → name_purpose → build_glossary → raise_unknowns → resolve_unknowns → digest.
  - ECHO entries (deterministic): brief.capability → name = text after ] of the first item line that starts with [E and contains entity, else of [E1], cut to 40 chars, description "Handles {name} [E1].", actors []; brief.entity → for each <entity id="X" labels="a|b"> business name a (or X); brief.purpose → {"purpose": "System purpose [C1].", "domain": "Domain [C1]."}; brief.glossary → each term's meaning "<term>"; brief.question → {"answer": "not in the excerpts"}.

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_consensus_fallback_and_unknown():          # AC-72
    run = Run.create(FakeLLM({"brief.capability": [
        '{"name": "Payroll", "description": "x [E1]."}', '{"name": "Weather", "description": "y [E1]."}',
        '{"name": "Chess", "description": "z [E1]."}']}))
    await name_capabilities(run, u, b)
    assert b.capabilities[0].name == "Đơn hàng"          # top thing label of Order
    assert [k.kind for k in b.unknowns] == ["capability_naming"]

async def test_consensus_two_matching_votes():
    run = Run.create(FakeLLM({"brief.capability": [
        '{"name": "Order management", "description": "Manages orders [E1]."}',
        '{"name": "Chess", "description": "z [E1]."}',
        '{"name": "order Management", "description": "Handles orders [E1]."}']}))
    await name_capabilities(run, u, b)
    assert b.capabilities[0].name == "Order management" and b.unknowns == []

async def test_kafka_claim_removed():                       # AC-71
    run = Run.create(FakeLLM({"brief.capability":
        '{"name": "Orders", "description": "Creates orders [E1]. It uses Kafka to publish events [E2]."}'}))
    await name_capabilities(run, u, b)                       # u has no messaging facts
    assert "Kafka" not in b.capabilities[0].description and b.stats["removed_sentences"] == 3   # one per vote

def test_verify_numbers_and_refs():
    assert not verify_sentence("It has 3 entry points [E1][E2].", refs2, u=u, cap=cap)
    assert verify_sentence("It has 2 entry points [E1][E2].", refs2, u=u, cap=cap)
    assert not verify_sentence("No reference here.", refs2, u=u, cap=cap)
    assert not verify_sentence("Bad ref [E9].", refs2, u=u, cap=cap)

async def test_entity_business_name_votes():
    run = Run.create(FakeLLM({"brief.entity": [
        '{"items": [{"id": "Order", "business_name": "Đơn hàng", "description": "d"}]}',
        '{"items": [{"id": "Order", "business_name": "đơn hàngs", "description": "d"}]}',
        '{"items": [{"id": "Order", "business_name": "Phiếu", "description": "d"}]}']}))
    await name_entities(run, u, b)
    assert b.entities[0].business_name == "Đơn hàng"

async def test_self_resolution_verified_quote():            # AC-73
    # snapshot has docker-compose.yml with line "      PAYMENT_URL: http://payment:8080" at line 5;
    # u has unlinked consumes POST "dollar-brace {payment.url}/charge"
    ok = '{"answer": "http://payment:8080", "quote": "PAYMENT_URL: http://payment:8080", "label": "docker-compose.yml:2-8"}'
    run = Run.create(FakeLLM({"brief.question": ok}))
    raise_unknowns(u, b); await resolve_unknowns(run, u, snap, b)
    k = [x for x in b.unknowns if x.kind == "unresolved_contract"][0]
    assert k.status == "resolved" and k.answer == "http://payment:8080"

async def test_self_resolution_bad_quote_stays_open():
    bad = '{"answer": "http://x", "quote": "PAYMENT_URL: http://x", "label": "docker-compose.yml:2-8"}'
    ...
    assert k.status == "open"

async def test_max_questions():
    # 25 component_purpose unknowns, Settings(max_questions=20)
    ...
    assert sum(1 for s, _, _ in fake.calls if s == "brief.question") == 20

def test_digest_cut():
    # brief with 200 capabilities of 1..200 entries and long names
    d = make_digest(b)
    assert tok(d) <= 1500 and "Open questions: " in d and caps_kept_have_most_entries(d)
~~~

(The excerpt label must cover the quoted line; choose docker-compose.yml:2-8 by the 7-line window around line 5.)

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_brief_naming.py -v -p no:cacheprovider
- [ ] **Step 3: Implement brief_naming.py and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 10: Fixture app (FA App. A test repo 1) and golden file

difficulty: normal — copy exact file contents.
Checks covered: data for AC-70, AC-74..80, H1, H2, G1–G4.

**Files:**
- Create: the 21 files below under tests/fixtures/order_app/, and tests/fixtures/order_app.golden.json
- Test: tests/backend/understanding/test_und_fixture.py

**Interfaces:**
- Produces: the fixture directory tests/fixtures/order_app (tests compute it as Path(__file__).parents[2] / "fixtures" / "order_app") and the golden JSON below.

Write every file exactly as shown (UTF-8, LF, final newline). Do not reformat: Task 11 finds lines by anchor text.

README.md
~~~markdown
# Order App

Small order management app used as a test fixture.

## Modules

- ui: Angular screens for orders
- backend: Spring Boot API for orders

## Build

Run mvn package in backend and npm run build in ui.
~~~

ui/src/app/app.routes.ts
~~~ts
import { Routes } from '@angular/router';
import { OrderListComponent } from './orders/order-list.component';
import { OrderCreateComponent } from './orders/order-create.component';
import { OrderDetailComponent } from './orders/order-detail.component';

export const routes: Routes = [
  { path: '', redirectTo: 'orders', pathMatch: 'full' },
  { path: 'orders', component: OrderListComponent },
  { path: 'orders/new', component: OrderCreateComponent },
  { path: 'orders/:id', component: OrderDetailComponent },
];
~~~

ui/src/app/orders/order-list.component.ts
~~~ts
import { Component, OnInit } from '@angular/core';
import { OrderApiService, OrderView } from './order-api.service';

@Component({
  selector: 'app-order-list',
  templateUrl: './order-list.component.html',
})
export class OrderListComponent implements OnInit {
  orders: OrderView[] = [];
  keyword = '';

  constructor(private orderApi: OrderApiService) {}

  ngOnInit(): void {
    this.search();
  }

  search(): void {
    this.orderApi.list(this.keyword).subscribe(rows => (this.orders = rows));
  }
}
~~~

ui/src/app/orders/order-list.component.html
~~~text
[h2][[ 'ORDER.LIST_TITLE' | translate ]][/h2]
[p][[ 'ORDER.CREATE_HINT' | translate ]][/p]
[input [(ngModel)]="keyword" name="keyword" /]
[button on-click="search()"][[ 'ORDER.SEARCH' | translate ]][/button]
[link routerLink="/orders/new"][[ 'ORDER.NEW' | translate ]][/link]
[table]
  [tr *ngFor="let o of orders"]
    [td][link [routerLink]="['/orders', o.id]"][[ o.customerName ]][/link][/td]
    [td][[ o.status ]][/td]
  [/tr]
[/table]
~~~

ui/src/app/orders/order-create.component.ts
~~~ts
import { Component } from '@angular/core';
import { FormBuilder, Validators } from '@angular/forms';
import { Router } from '@angular/router';
import { OrderApiService } from './order-api.service';
import { ToastService } from '@app/toast.service';

@Component({
  selector: 'app-order-create',
  templateUrl: './order-create.component.html',
})
export class OrderCreateComponent {
  form = this.fb.group({
    customerName: ['', [Validators.required, Validators.maxLength(50)]],
    quantity: [1],
  });

  constructor(private fb: FormBuilder, private orderApi: OrderApiService,
              private toast: ToastService, private router: Router) {}

  submit(): void {
    this.orderApi.create(this.form.value).subscribe({
      next: () => {
        this.toast.success('ORDER.CREATED_OK');
        this.router.navigate(['/orders']);
      },
      error: () => this.toast.error('ORDER.CREATE_FAILED'),
    });
  }
}
~~~

ui/src/app/orders/order-create.component.html
~~~text
[h2][[ 'ORDER.CREATE_TITLE' | translate ]][/h2]
[form [formGroup]="form" (ngSubmit)="submit()"]
  [label][[ 'ORDER.CUSTOMER_NAME' | translate ]][/label]
  [input formControlName="customerName" /]
  [label][[ 'ORDER.QUANTITY' | translate ]][/label]
  [input type="number" formControlName="quantity" /]
  [button type="submit"][[ 'ORDER.CREATE' | translate ]][/button]
[/form]
[link routerLink="/orders"][[ 'ORDER.BACK' | translate ]][/link]
[p][[ 'ORDER.CREATE_HINT' | translate ]][/p]
~~~

ui/src/app/orders/order-detail.component.ts
~~~ts
import { Component } from '@angular/core';
import { Router } from '@angular/router';
import { OrderApiService, OrderView } from './order-api.service';
import { AuthService } from '@app/auth.service';
import { ToastService } from '@app/toast.service';

@Component({
  selector: 'app-order-detail',
  templateUrl: './order-detail.component.html',
})
export class OrderDetailComponent {
  order: OrderView = history.state.order;

  constructor(private router: Router, private orderApi: OrderApiService,
              public auth: AuthService, private toast: ToastService) {}

  approve(): void {
    this.orderApi.approve(this.order.id).subscribe({
      next: () => {
        this.toast.success('ORDER.APPROVED_OK');
        this.router.navigate(['/orders']);
      },
      error: () => this.toast.error('ORDER.APPROVE_FAILED'),
    });
  }
}
~~~

ui/src/app/orders/order-detail.component.html
~~~text
[h2][[ 'ORDER.DETAIL_TITLE' | translate ]][/h2]
[dl]
  [dt][[ 'ORDER.CUSTOMER_NAME' | translate ]][/dt]
  [dd][[ order.customerName ]][/dd]
  [dt][[ 'ORDER.QUANTITY' | translate ]][/dt]
  [dd][[ order.quantity ]][/dd]
[/dl]
[button *ngIf="auth.hasRole('MANAGER')" on-click="approve()"][[ 'ORDER.APPROVE' | translate ]][/button]
[link routerLink="/orders"][[ 'ORDER.BACK' | translate ]][/link]
[p][[ order.status ]][/p]
~~~

ui/src/app/orders/order-api.service.ts
~~~ts
import { Injectable } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { Observable } from 'rxjs';

export interface OrderView { id: number; customerName: string; quantity: number; status: string; }

@Injectable({ providedIn: 'root' })
export class OrderApiService {
  constructor(private http: HttpClient) {}

  list(keyword: string): Observable<OrderView[]> {
    return this.http.get<OrderView[]>('/api/orders?keyword={keyword}');
  }

  create(body: unknown): Observable<OrderView> {
    return this.http.post<OrderView>('/api/orders', body);
  }

  approve(id: number): Observable<void> {
    return this.http.post<void>('/api/orders/{id}/approve', {});
  }
}
~~~

ui/src/assets/i18n/vi.json
~~~json
{
  "ORDER": {
    "LIST_TITLE": "Danh sách đơn hàng",
    "CREATE_TITLE": "Tạo đơn hàng",
    "DETAIL_TITLE": "Chi tiết đơn hàng",
    "CREATE_HINT": "Nhập thông tin đơn hàng",
    "SEARCH": "Tìm kiếm",
    "NEW": "Đơn mới",
    "CREATE": "Tạo đơn",
    "APPROVE": "Duyệt đơn",
    "BACK": "Quay lại",
    "CUSTOMER_NAME": "Tên khách hàng",
    "QUANTITY": "Số lượng",
    "CREATED_OK": "Đã tạo đơn hàng",
    "APPROVED_OK": "Đã duyệt đơn hàng",
    "CREATE_FAILED": "Không tạo được đơn hàng",
    "APPROVE_FAILED": "Không duyệt được đơn hàng"
  }
}
~~~

backend/src/main/java/com/acme/order/security/Roles.java
~~~java
package com.acme.order.security;

// Role names used in @PreAuthorize expressions.
public final class Roles {
    public static final String SALES = "SALES";
    public static final String MANAGER = "MANAGER";

    private Roles() {
    }
}
~~~

backend/src/main/java/com/acme/order/domain/OrderStatus.java
~~~java
package com.acme.order.domain;

public enum OrderStatus {
    // Waiting for a manager.
    PENDING,
    // Approved by a manager.
    APPROVED,
    // Cancelled before approval.
    CANCELLED
}
~~~

backend/src/main/java/com/acme/order/domain/Order.java
~~~java
package com.acme.order.domain;

import jakarta.persistence.*;

@Entity
@Table(name = "orders")
public class Order {
    @Id
    @GeneratedValue
    private Long id;

    @Column(name = "customer_name")
    private String customerName;

    private int quantity;

    private long total;

    @Enumerated(EnumType.STRING)
    private OrderStatus status = OrderStatus.PENDING;

    protected Order() {
    }

    public Order(String customerName, int quantity) {
        this.customerName = customerName;
        this.quantity = quantity;
    }

    public Long getId() { return id; }
    public int getQuantity() { return quantity; }
    public OrderStatus getStatus() { return status; }

    public void setTotal(long total) {
        this.total = total;
    }
}
~~~

backend/src/main/java/com/acme/order/domain/OrderRepository.java
~~~java
package com.acme.order.domain;

import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Modifying;
import org.springframework.data.jpa.repository.Query;
import org.springframework.data.repository.query.Param;

public interface OrderRepository extends JpaRepository<Order, Long> {
    @Modifying
    @Query("UPDATE Order o SET o.status = 'APPROVED' WHERE o.id = :id AND o.status = 'PENDING'")
    int markApproved(@Param("id") Long id);
}
~~~

backend/src/main/java/com/acme/order/service/OrderService.java
~~~java
package com.acme.order.service;

import com.acme.order.api.CreateOrderRequest;
import com.acme.order.domain.Order;
import com.acme.order.domain.OrderRepository;
import com.acme.order.domain.OrderStatus;
import java.util.List;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
public class OrderService {
    private static final long UNIT_PRICE = 1000;

    private final OrderRepository orderRepository;
    private final StockService stockService;
    private final NotificationService notificationService;

    public OrderService(OrderRepository orderRepository, StockService stockService,
                        NotificationService notificationService) {
        this.orderRepository = orderRepository;
        this.stockService = stockService;
        this.notificationService = notificationService;
    }

    @Transactional
    public Order create(CreateOrderRequest request) {
        Order order = new Order(request.getCustomerName(), request.getQuantity());
        order.setTotal(request.getQuantity() * UNIT_PRICE);
        return orderRepository.save(order);
    }

    @Transactional
    public void approve(Long id) {
        Order order = orderRepository.findById(id).orElseThrow();
        if (order.getStatus() != OrderStatus.PENDING) {
            throw new IllegalStateException("Only pending orders can be approved");
        }
        if (!stockService.hasStock(order.getQuantity())) {
            throw new IllegalStateException("Insufficient stock for this order");
        }
        orderRepository.markApproved(id);
        notificationService.notifyApproved(order);
    }

    public List<Order> list(String keyword) {
        return orderRepository.findAll();
    }
}
~~~

backend/src/main/java/com/acme/order/service/StockService.java
~~~java
package com.acme.order.service;

import java.util.concurrent.atomic.AtomicInteger;
import org.springframework.stereotype.Service;

@Service
public class StockService {
    private final AtomicInteger available = new AtomicInteger(100);

    public boolean hasStock(int quantity) {
        return available.get() >= quantity;
    }
}
~~~

backend/src/main/java/com/acme/order/service/NotificationService.java
~~~java
package com.acme.order.service;

import com.acme.order.domain.Order;
import org.springframework.mail.SimpleMailMessage;
import org.springframework.mail.javamail.JavaMailSender;
import org.springframework.stereotype.Service;

@Service
public class NotificationService {
    private final JavaMailSender mailSender;

    public NotificationService(JavaMailSender mailSender) {
        this.mailSender = mailSender;
    }

    public void notifyApproved(Order order) {
        SimpleMailMessage message = new SimpleMailMessage();
        message.setSubject("Order " + order.getId() + " approved");
        mailSender.send(message);
    }
}
~~~

backend/src/main/java/com/acme/order/api/CreateOrderRequest.java
~~~java
package com.acme.order.api;

import jakarta.validation.constraints.Max;
import jakarta.validation.constraints.Min;
import jakarta.validation.constraints.NotBlank;

public class CreateOrderRequest {
    @NotBlank(message = "Customer name is required")
    private String customerName;

    @Min(value = 1, message = "Quantity must be at least 1")
    @Max(value = 100, message = "Quantity must be at most 100")
    private int quantity;

    public String getCustomerName() { return customerName; }
    public int getQuantity() { return quantity; }
}
~~~

backend/src/main/java/com/acme/order/api/OrderController.java
~~~java
package com.acme.order.api;

import com.acme.order.domain.Order;
import com.acme.order.service.OrderService;
import jakarta.validation.Valid;
import java.util.List;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;

@RestController
@RequestMapping("/api/orders")
public class OrderController {
    private final OrderService orderService;

    public OrderController(OrderService orderService) {
        this.orderService = orderService;
    }

    @GetMapping
    public List<Order> list(@RequestParam(defaultValue = "") String keyword) {
        return orderService.list(keyword);
    }

    @PostMapping
    @PreAuthorize("hasRole('SALES')")
    public Order create(@Valid @RequestBody CreateOrderRequest request) {
        return orderService.create(request);
    }

    @PostMapping("/{id}/approve")
    @PreAuthorize("hasRole('MANAGER')")
    public void approve(@PathVariable Long id) {
        orderService.approve(id);
    }
}
~~~

backend/src/main/resources/db/migration/V1__orders.sql
~~~yaml
table orders:
  id: BIGINT PRIMARY KEY
  customer_name: VARCHAR(30) NOT NULL
  quantity: INT
  total: BIGINT
  status: VARCHAR(20) DEFAULT 'PENDING'
  comment_on_table: 'Đơn hàng'
  comment_on_column_customer_name: 'Tên khách hàng'
~~~

backend/src/test/java/com/acme/order/service/OrderServiceTest.java
~~~java
package com.acme.order.service;

import static org.junit.jupiter.api.Assertions.assertThrows;

import org.junit.jupiter.api.Test;

class OrderServiceTest {
    private final OrderService orderService = TestOrders.serviceWithEmptyStock();

    @Test
    void shouldRejectWhenStockEmpty() {
        assertThrows(IllegalStateException.class, () -> orderService.approve(1L));
    }
}
~~~

tests/fixtures/order_app.golden.json (exact content):
~~~json
{
  "files": 21,
  "components": ["backend/api", "backend/db/migration", "backend/domain", "backend/security", "backend/service", "ui/app", "ui/app/orders", "ui/assets/i18n"],
  "endpoints": ["GET /api/orders", "POST /api/orders", "POST /api/orders/{id}/approve"],
  "links": [["OrderApiService.approve", "OrderController.approve"], ["OrderApiService.create", "OrderController.create"], ["OrderApiService.list", "OrderController.list"]],
  "entries": [
    {"id": "ui_action:OrderCreateComponent#submit", "write": true, "entities": {"Order": 2}},
    {"id": "ui_action:OrderDetailComponent#approve", "write": true, "entities": {"Order": 2}},
    {"id": "ui_action:OrderListComponent#search", "write": false, "entities": {"Order": 1}}
  ],
  "labels_in_top3": [["OrderController.approve", "Duyệt đơn"], ["OrderService.approve", "Duyệt đơn"], ["OrderService.approve", "should reject when stock empty"]],
  "top_thing_label": {"Order": "Đơn hàng"},
  "test_targets": {"shouldRejectWhenStockEmpty": ["OrderService.approve"]},
  "actors": [["MANAGER", "human"], ["SALES", "human"]],
  "capabilities": [{"id": "cap-3b0443a9", "code": "ORD", "primary_entity": "Order",
    "entries": ["ui_action:OrderCreateComponent#submit", "ui_action:OrderDetailComponent#approve", "ui_action:OrderListComponent#search"]}],
  "entities": [{"name": "Order", "states": ["APPROVED", "CANCELLED", "PENDING"]}],
  "external_systems": [["email", "mail"]],
  "brief_unknowns": [["state_gap", "Order.status:CANCELLED"]],
  "rules": [
    {"id": "BR-ORD-01", "class": "validation", "source": "validation", "target": "customername", "constraint": "max_length", "enforced_at": ["db", "ui"], "values": {"db": 30, "ui": 50}, "inconsistency": true},
    {"id": "BR-ORD-02", "class": "validation", "source": "validation", "target": "customername", "constraint": "required", "enforced_at": ["api", "db", "ui"], "message": "Customer name is required", "inconsistency": false},
    {"id": "BR-ORD-03", "class": "validation", "source": "validation", "target": "quantity", "constraint": "max", "enforced_at": ["api"], "values": {"api": 100}, "message": "Quantity must be at most 100", "inconsistency": false},
    {"id": "BR-ORD-04", "class": "validation", "source": "validation", "target": "quantity", "constraint": "min", "enforced_at": ["api"], "values": {"api": 1}, "message": "Quantity must be at least 1", "inconsistency": false},
    {"id": "BR-ORD-05", "class": "validation", "source": "guard", "message": "Insufficient stock for this order"},
    {"id": "BR-ORD-06", "class": "state", "source": "guard", "message": "Only pending orders can be approved"},
    {"id": "BR-ORD-07", "class": "state", "source": "transition", "entity": "Order", "field": "status", "from": ["PENDING"], "to": "APPROVED"},
    {"id": "BR-ORD-08", "class": "calculation", "source": "calculation", "target": "Order.total"}
  ],
  "use_cases": [
    {"id": "UC-ORD-01", "kind": "command", "handler": "OrderCreateComponent.submit", "actors": ["SALES"], "inputs": ["customerName", "quantity"],
     "preconditions": [{"kind": "permission", "roles": ["SALES"]}, {"kind": "navigation", "path": ["OrderListComponent", "OrderCreateComponent"]}],
     "steps": [
       {"type": "actor_action", "screen": "OrderCreateComponent", "label": "Tạo đơn"},
       {"type": "validate_input", "rules": ["BR-ORD-01", "BR-ORD-02", "BR-ORD-03", "BR-ORD-04"]},
       {"type": "calculate", "target": "Order.total", "rule": "BR-ORD-08"},
       {"type": "write", "entity": "Order", "op": "create"},
       {"type": "result", "screen": "OrderListComponent", "message": "Đã tạo đơn hàng"}],
     "exceptions": [
       {"kind": "validation", "field": "customername", "outcome": "Customer name is required", "no_data_change": true},
       {"kind": "validation", "field": "quantity", "outcome": "Quantity must be at most 100; Quantity must be at least 1", "no_data_change": true},
       {"kind": "permission", "outcome": "denied", "no_data_change": true},
       {"kind": "error_handler", "outcome": "Không tạo được đơn hàng", "no_data_change": false}],
     "postconditions": [{"kind": "write", "entity": "Order", "op": "create"}]},
    {"id": "UC-ORD-02", "kind": "command", "handler": "OrderDetailComponent.approve", "actors": ["MANAGER"], "inputs": [],
     "preconditions": [{"kind": "permission", "roles": ["MANAGER"]}, {"kind": "navigation", "path": ["OrderListComponent", "OrderDetailComponent"]}, {"kind": "state", "entity": "Order", "field": "status", "values": ["PENDING"]}],
     "steps": [
       {"type": "actor_action", "screen": "OrderDetailComponent", "label": "Duyệt đơn"},
       {"type": "check", "rule": "BR-ORD-05"},
       {"type": "write", "entity": "Order", "op": "update"},
       {"type": "transition", "entity": "Order", "from": ["PENDING"], "to": "APPROVED"},
       {"type": "notify", "channel": "email"},
       {"type": "result", "screen": "OrderListComponent", "message": "Đã duyệt đơn hàng"}],
     "exceptions": [
       {"kind": "guard", "rule": "BR-ORD-06", "outcome": "Only pending orders can be approved", "no_data_change": true},
       {"kind": "guard", "rule": "BR-ORD-05", "outcome": "Insufficient stock for this order", "no_data_change": true},
       {"kind": "permission", "outcome": "denied", "no_data_change": true},
       {"kind": "error_handler", "outcome": "Không duyệt được đơn hàng", "no_data_change": false}],
     "postconditions": [{"kind": "write", "entity": "Order", "op": "update"}, {"kind": "transition", "entity": "Order", "from": ["PENDING"], "to": "APPROVED"}, {"kind": "notify", "channel": "email"}]},
    {"id": "UC-ORD-03", "kind": "query", "screen": "OrderListComponent", "entity": "Order", "actors": ["User (not determined)"], "entries": ["ui_action:OrderListComponent#search"]}
  ],
  "state_machines": [{"entity": "Order", "field": "status", "states": ["APPROVED", "CANCELLED", "PENDING"], "initial": "PENDING",
    "transitions": [{"from": "PENDING", "to": "APPROVED", "use_cases": ["UC-ORD-02"]}], "final": ["APPROVED", "CANCELLED"], "no_incoming": ["CANCELLED"]}],
  "permission_matrix": {"roles": ["MANAGER", "SALES"], "allowed": [["MANAGER", "UC-ORD-02"], ["SALES", "UC-ORD-01"]], "ui_only": []},
  "scenario_counts": {"UC-ORD-01": 7, "UC-ORD-02": 7, "UC-ORD-03": 1},
  "boundaries": {"UC-ORD-01": {"customername": [[30, "accepted"], [31, "rejected"]], "quantity": [[0, "rejected"], [1, "accepted"], [100, "accepted"], [101, "rejected"]]}},
  "covered": [["TS-UC-ORD-02-03", "shouldRejectWhenStockEmpty"]],
  "functional_unknowns": [["rule_inconsistency", "customername:max_length"]],
  "frame": {"concise_budget": 8, "concise_component_pages": 4, "comprehensive_budget": 16, "comprehensive_component_pages": 7}
}
~~~

- [ ] **Step 1: Write the failing test**

~~~python
import json
from pathlib import Path
from api.services.wiki.understanding.files import read_repo_files

ROOT = Path(__file__).parents[2] / "fixtures"

def test_fixture_files_and_golden_parse():
    snap = read_repo_files(str(ROOT / "order_app"))
    golden = json.loads((ROOT / "order_app.golden.json").read_text(encoding="utf-8"))
    assert len(snap) == golden["files"] == 21
    assert all(not f.skipped for f in snap.values())
    assert all(len(f.lines) >= 10 for f in snap.values() if f.kind == "code" and not f.is_test)
    comps = sorted({f.component for f in snap.values() if f.kind in ("code", "config", "i18n") and not f.is_test})
    assert comps == golden["components"]
    assert "Duyệt đơn" in snap["ui/src/assets/i18n/vi.json"].text
~~~

- [ ] **Step 2: Run it** — .venv/Scripts/python -m pytest tests/backend/understanding/test_und_fixture.py -v -p no:cacheprovider. Expected: FAIL (files missing).
- [ ] **Step 3: Create the files** exactly as above.
- [ ] **Step 4: Run it again.** Expected: PASS. If the file count differs, check what read_repo_files drops (exclusions in api/config/repo.json; never edit that file) and report it instead of changing the fixture.
- [ ] **Step 5: Run the full new suite.**

---

### Task 11: Canned extraction, fixture fake LLM, stage-1 orchestrator and golden test

difficulty: hard — joins Tasks 1–9; failures need tracing across modules.
Checks covered: AC-70 (fixture), H1 inputs, FA App. A "end-to-end on the fixture" (stage-1 part).

**Files:**
- Create: api/services/wiki/understanding/understand.py, tests/fixtures/order_app.extraction.json, tests/backend/understanding/fixture_llm.py
- Test: tests/backend/understanding/test_und_understand.py

**Interfaces:**
- Consumes: every stage-1 module.
- Produces:
  - async def understand(root: str, run: Run, *, filters: dict | None = None, readme: bool = True) -> tuple[Understanding, Snapshot] — order: read_repo_files(root, **(filters or {})); if not readme, drop snapshot files whose name starts with README (case-insensitive); run_parsers; extract_all; merge facts (an LLM contract.http.provides with the key of a parser fact is dropped); functions dict by id; assign_functions on all facts; bind_templates; resolve_calls; link_http; resolve_test_targets; fan_in; find_entries(max_depth=settings.flows_max_depth); build_components; file summaries; summarize_components; summarize_repo (README = first root file named README*, "" when absent); compute_labels(language=settings.language); build_brief. u.stats = union of all stats dicts plus counts files, functions, facts, edges, entries.
  - tests/fixtures/order_app.extraction.json — map path → {purpose, key_symbols, functions: [{q, from, len, calls: [[name, anchor]]}], facts: [{kind, key, attrs, quote, len?}]} (content below).
  - fixture_llm.py:
    - FIXTURES = Path(__file__).parents[2] / "fixtures", FIXTURE_ROOT = str(FIXTURES / "order_app"), GOLDEN, CANNED (loaded JSON).
    - materialize(entry: dict, lines: list[str]) -> dict — Extraction-shaped dict: function start = 1-based index of the first line containing from, end = start + len − 1, name = q.split(".")[-1], qualified = q, each call line = first line in [start, end] containing its anchor; fact start = first line containing quote, end = start + len − 1 (len default 1). A missing anchor raises AssertionError(f"anchor not found: {anchor}").
    - extract_responder(prompt: str) -> str — reads path and lines="a-b" from the <file …> tag, loads that file from FIXTURE_ROOT, returns json.dumps(materialize(CANNED[path], lines)) keeping only functions/facts whose start lies in [a, b]; a path not in CANNED → {"purpose": null, "functions": [], "facts": []}.
    - fixture_fake(**script) -> FakeLLM = FakeLLM({"extract": extract_responder, **script}, echo=True).
    - async fixture_understanding(settings: Settings | None = None, **kw) -> tuple[Understanding, Snapshot, Run] — Run.create(fixture_fake(), settings or Settings(language="vi")), then understand(FIXTURE_ROOT, run, **kw).
    - q(u: Understanding, fid: str) -> str — function id → qualified name.

tests/fixtures/order_app.extraction.json (exact content):
~~~json
{
  "ui/src/app/app.routes.ts": {"purpose": "Defines the routes of the order screens.", "key_symbols": [{"name": "routes", "role": "route table"}], "functions": [], "facts": []},
  "ui/src/app/orders/order-list.component.ts": {"purpose": "Order list screen with keyword search.", "key_symbols": [{"name": "search", "role": "loads orders"}],
    "functions": [
      {"q": "OrderListComponent.ngOnInit", "from": "ngOnInit(): void {", "len": 3, "calls": [["this.search", "this.search()"]]},
      {"q": "OrderListComponent.search", "from": "search(): void {", "len": 3, "calls": [["OrderApiService.list", "this.orderApi.list"]]}],
    "facts": [
      {"kind": "ui.screen", "key": "OrderListComponent", "attrs": {"template": "./order-list.component.html", "title_key": "ORDER.LIST_TITLE"}, "quote": "templateUrl: './order-list.component.html',"}]},
  "ui/src/app/orders/order-list.component.html": {"purpose": "Template of the order list screen.", "functions": [],
    "facts": [
      {"kind": "ui.text", "key": "list-title", "attrs": {"key": "ORDER.LIST_TITLE", "role": "title"}, "quote": "[h2][[ 'ORDER.LIST_TITLE' | translate ]][/h2]"},
      {"kind": "ui.action", "key": "search", "attrs": {"handler": "search", "label_key": "ORDER.SEARCH"}, "quote": "[button on-click=\"search()\"]"},
      {"kind": "ui.navigation", "key": "list-to-create", "attrs": {"to": "/orders/new"}, "quote": "[link routerLink=\"/orders/new\"]"},
      {"kind": "ui.navigation", "key": "list-to-detail", "attrs": {"to": "/orders/:id"}, "quote": "[routerLink]=\"['/orders', o.id]\""}]},
  "ui/src/app/orders/order-create.component.ts": {"purpose": "Order creation form.", "key_symbols": [{"name": "submit", "role": "creates the order"}],
    "functions": [
      {"q": "OrderCreateComponent.submit", "from": "submit(): void {", "len": 9, "calls": [["OrderApiService.create", "this.orderApi.create"], ["ToastService.success", "this.toast.success"], ["Router.navigate", "this.router.navigate"], ["ToastService.error", "this.toast.error"]]}],
    "facts": [
      {"kind": "ui.screen", "key": "OrderCreateComponent", "attrs": {"template": "./order-create.component.html", "title_key": "ORDER.CREATE_TITLE"}, "quote": "templateUrl: './order-create.component.html',"},
      {"kind": "rule.validation", "key": "ui:customerName.required", "attrs": {"target": "customerName", "constraint": "required", "layer": "ui"}, "quote": "customerName: ['', [Validators.required, Validators.maxLength(50)]],"},
      {"kind": "rule.validation", "key": "ui:customerName.max_length", "attrs": {"target": "customerName", "constraint": "max_length", "value": 50, "layer": "ui"}, "quote": "customerName: ['', [Validators.required, Validators.maxLength(50)]],"},
      {"kind": "ui.message", "key": "ORDER.CREATED_OK", "attrs": {"key": "ORDER.CREATED_OK", "severity": "success"}, "quote": "this.toast.success('ORDER.CREATED_OK');"},
      {"kind": "ui.navigation", "key": "create-done", "attrs": {"to": "/orders"}, "quote": "this.router.navigate(['/orders']);"},
      {"kind": "ui.message", "key": "ORDER.CREATE_FAILED", "attrs": {"key": "ORDER.CREATE_FAILED", "severity": "error"}, "quote": "error: () => this.toast.error('ORDER.CREATE_FAILED'),"}]},
  "ui/src/app/orders/order-create.component.html": {"purpose": "Template of the order creation form.", "functions": [],
    "facts": [
      {"kind": "ui.text", "key": "create-title", "attrs": {"key": "ORDER.CREATE_TITLE", "role": "title"}, "quote": "[h2][[ 'ORDER.CREATE_TITLE' | translate ]][/h2]"},
      {"kind": "ui.action", "key": "submit", "attrs": {"handler": "submit", "label_key": "ORDER.CREATE", "form": "form"}, "quote": "(ngSubmit)=\"submit()\""},
      {"kind": "ui.field", "key": "customerName", "attrs": {"name": "customerName", "label_key": "ORDER.CUSTOMER_NAME", "control": "input"}, "quote": "[input formControlName=\"customerName\" /]"},
      {"kind": "ui.field", "key": "quantity", "attrs": {"name": "quantity", "label_key": "ORDER.QUANTITY", "control": "number"}, "quote": "[input type=\"number\" formControlName=\"quantity\" /]"},
      {"kind": "ui.navigation", "key": "create-back", "attrs": {"to": "/orders"}, "quote": "[link routerLink=\"/orders\"]"}]},
  "ui/src/app/orders/order-detail.component.ts": {"purpose": "Order detail screen with approval.", "key_symbols": [{"name": "approve", "role": "approves the order"}],
    "functions": [
      {"q": "OrderDetailComponent.approve", "from": "approve(): void {", "len": 9, "calls": [["OrderApiService.approve", "this.orderApi.approve"], ["ToastService.success", "this.toast.success"], ["Router.navigate", "this.router.navigate"], ["ToastService.error", "this.toast.error"]]}],
    "facts": [
      {"kind": "ui.screen", "key": "OrderDetailComponent", "attrs": {"template": "./order-detail.component.html", "title_key": "ORDER.DETAIL_TITLE"}, "quote": "templateUrl: './order-detail.component.html',"},
      {"kind": "ui.message", "key": "ORDER.APPROVED_OK", "attrs": {"key": "ORDER.APPROVED_OK", "severity": "success"}, "quote": "this.toast.success('ORDER.APPROVED_OK');"},
      {"kind": "ui.navigation", "key": "detail-done", "attrs": {"to": "/orders"}, "quote": "this.router.navigate(['/orders']);"},
      {"kind": "ui.message", "key": "ORDER.APPROVE_FAILED", "attrs": {"key": "ORDER.APPROVE_FAILED", "severity": "error"}, "quote": "error: () => this.toast.error('ORDER.APPROVE_FAILED'),"}]},
  "ui/src/app/orders/order-detail.component.html": {"purpose": "Template of the order detail screen.", "functions": [],
    "facts": [
      {"kind": "ui.text", "key": "detail-title", "attrs": {"key": "ORDER.DETAIL_TITLE", "role": "title"}, "quote": "[h2][[ 'ORDER.DETAIL_TITLE' | translate ]][/h2]"},
      {"kind": "ui.action", "key": "approve", "attrs": {"handler": "approve", "label_key": "ORDER.APPROVE"}, "quote": "(click)=\"approve()\""},
      {"kind": "auth.permission", "key": "ui:MANAGER:approve", "attrs": {"subject": "MANAGER", "object": "approve", "source": "template", "layer": "ui"}, "quote": "*ngIf=\"auth.hasRole('MANAGER')\""},
      {"kind": "ui.navigation", "key": "detail-back", "attrs": {"to": "/orders"}, "quote": "[link routerLink=\"/orders\"]"}]},
  "ui/src/app/orders/order-api.service.ts": {"purpose": "HTTP client for the order API.", "key_symbols": [{"name": "approve", "role": "calls the approve endpoint"}],
    "functions": [
      {"q": "OrderApiService.list", "from": "list(keyword: string)", "len": 3, "calls": []},
      {"q": "OrderApiService.create", "from": "create(body: unknown)", "len": 3, "calls": []},
      {"q": "OrderApiService.approve", "from": "approve(id: number)", "len": 3, "calls": []}],
    "facts": [
      {"kind": "contract.http.consumes", "key": "GET /api/orders?keyword={keyword}", "attrs": {"method": "GET", "path": "/api/orders?keyword={keyword}"}, "quote": "this.http.get<OrderView[]>('/api/orders?keyword={keyword}');"},
      {"kind": "contract.http.consumes", "key": "POST /api/orders", "attrs": {"method": "POST", "path": "/api/orders"}, "quote": "this.http.post<OrderView>('/api/orders', body);"},
      {"kind": "contract.http.consumes", "key": "POST /api/orders/{id}/approve", "attrs": {"method": "POST", "path": "/api/orders/{id}/approve"}, "quote": "this.http.post<void>('/api/orders/{id}/approve', {});"}]},
  "backend/src/main/java/com/acme/order/security/Roles.java": {"purpose": "Role name constants.", "functions": [],
    "facts": [
      {"kind": "auth.role", "key": "SALES", "attrs": {"source": "constant"}, "quote": "public static final String SALES = \"SALES\";"},
      {"kind": "auth.role", "key": "MANAGER", "attrs": {"source": "constant"}, "quote": "public static final String MANAGER = \"MANAGER\";"}]},
  "backend/src/main/java/com/acme/order/domain/OrderStatus.java": {"purpose": "Order states.", "functions": [],
    "facts": [{"kind": "data.enum", "key": "OrderStatus", "attrs": {"values": ["PENDING", "APPROVED", "CANCELLED"]}, "quote": "public enum OrderStatus {", "len": 8}]},
  "backend/src/main/java/com/acme/order/domain/Order.java": {"purpose": "Order entity.", "key_symbols": [{"name": "setTotal", "role": "sets the total"}],
    "functions": [
      {"q": "Order.Order", "from": "public Order(String customerName, int quantity) {", "len": 4, "calls": []},
      {"q": "Order.getId", "from": "public Long getId()", "len": 1, "calls": []},
      {"q": "Order.getQuantity", "from": "public int getQuantity()", "len": 1, "calls": []},
      {"q": "Order.getStatus", "from": "public OrderStatus getStatus()", "len": 1, "calls": []},
      {"q": "Order.setTotal", "from": "public void setTotal(long total) {", "len": 3, "calls": []}],
    "facts": [
      {"kind": "data.entity", "key": "Order", "attrs": {"table": "orders", "fields": [{"name": "id", "type": "Long"}, {"name": "customerName", "type": "String"}, {"name": "quantity", "type": "int"}, {"name": "total", "type": "long"}, {"name": "status", "type": "OrderStatus", "default": "PENDING"}], "relations": []}, "quote": "@Table(name = \"orders\")", "len": 32}]},
  "backend/src/main/java/com/acme/order/domain/OrderRepository.java": {"purpose": "Order persistence.", "key_symbols": [{"name": "markApproved", "role": "approves in the database"}],
    "functions": [{"q": "OrderRepository.markApproved", "from": "@Modifying", "len": 3, "calls": []}],
    "facts": [
      {"kind": "data.effect", "key": "Order.update.markApproved", "attrs": {"entity": "Order", "op": "update", "via": "OrderRepository.markApproved"}, "quote": "@Query(\"UPDATE Order o SET o.status = 'APPROVED' WHERE o.id = :id AND o.status = 'PENDING'\")"},
      {"kind": "rule.state_transition", "key": "Order.status:PENDING->APPROVED", "attrs": {"entity": "Order", "field": "status", "from": ["PENDING"], "to": "APPROVED"}, "quote": "@Query(\"UPDATE Order o SET o.status = 'APPROVED' WHERE o.id = :id AND o.status = 'PENDING'\")"}]},
  "backend/src/main/java/com/acme/order/service/OrderService.java": {"purpose": "Order business logic.", "key_symbols": [{"name": "approve", "role": "approves an order"}, {"name": "create", "role": "creates an order"}],
    "functions": [
      {"q": "OrderService.create", "from": "public Order create(CreateOrderRequest request) {", "len": 5, "calls": [["Order", "new Order("], ["order.setTotal", "order.setTotal("], ["OrderRepository.save", "orderRepository.save("]]},
      {"q": "OrderService.approve", "from": "public void approve(Long id) {", "len": 11, "calls": [["OrderRepository.findById", "orderRepository.findById("], ["order.getStatus", "order.getStatus()"], ["StockService.hasStock", "stockService.hasStock("], ["order.getQuantity", "order.getQuantity()"], ["OrderRepository.markApproved", "orderRepository.markApproved("], ["NotificationService.notifyApproved", "notificationService.notifyApproved("]]},
      {"q": "OrderService.list", "from": "public List<Order> list(String keyword) {", "len": 3, "calls": [["OrderRepository.findAll", "orderRepository.findAll("]]}],
    "facts": [
      {"kind": "rule.calculation", "key": "Order.total", "attrs": {"target": "Order.total", "expression_text": "request.getQuantity() * UNIT_PRICE"}, "quote": "order.setTotal(request.getQuantity() * UNIT_PRICE);"},
      {"kind": "data.effect", "key": "Order.create.save", "attrs": {"entity": "Order", "op": "create", "via": "OrderRepository.save"}, "quote": "return orderRepository.save(order);"},
      {"kind": "data.effect", "key": "Order.read.findById", "attrs": {"entity": "Order", "op": "read", "via": "OrderRepository.findById"}, "quote": "Order order = orderRepository.findById(id).orElseThrow();"},
      {"kind": "rule.guard", "key": "OrderService.approve:status", "attrs": {"condition_text": "order.getStatus() != OrderStatus.PENDING", "negated": false, "outcome": "throw", "message": "Only pending orders can be approved", "exception_type": "IllegalStateException", "subjects": ["Order.status"]}, "quote": "if (order.getStatus() != OrderStatus.PENDING) {", "len": 3},
      {"kind": "rule.guard", "key": "OrderService.approve:stock", "attrs": {"condition_text": "!stockService.hasStock(order.getQuantity())", "negated": true, "outcome": "throw", "message": "Insufficient stock for this order", "exception_type": "IllegalStateException", "subjects": ["stock"]}, "quote": "if (!stockService.hasStock(order.getQuantity())) {", "len": 3},
      {"kind": "data.effect", "key": "Order.read.findAll", "attrs": {"entity": "Order", "op": "read", "via": "OrderRepository.findAll"}, "quote": "return orderRepository.findAll();"}]},
  "backend/src/main/java/com/acme/order/service/StockService.java": {"purpose": "In-memory stock check.", "key_symbols": [{"name": "hasStock", "role": "checks stock"}],
    "functions": [{"q": "StockService.hasStock", "from": "public boolean hasStock(int quantity) {", "len": 3, "calls": []}], "facts": []},
  "backend/src/main/java/com/acme/order/service/NotificationService.java": {"purpose": "Sends order e-mails.", "key_symbols": [{"name": "notifyApproved", "role": "mails the approval"}],
    "functions": [{"q": "NotificationService.notifyApproved", "from": "public void notifyApproved(Order order) {", "len": 5, "calls": []}],
    "facts": [{"kind": "notify.send", "key": "order-approved", "attrs": {"channel": "email", "template": "Order approved"}, "quote": "mailSender.send(message);"}]},
  "backend/src/main/java/com/acme/order/api/CreateOrderRequest.java": {"purpose": "Create order request body.",
    "functions": [
      {"q": "CreateOrderRequest.getCustomerName", "from": "public String getCustomerName()", "len": 1, "calls": []},
      {"q": "CreateOrderRequest.getQuantity", "from": "public int getQuantity()", "len": 1, "calls": []}],
    "facts": [
      {"kind": "rule.validation", "key": "api:customerName.required", "attrs": {"target": "customerName", "constraint": "required", "message": "Customer name is required", "layer": "api"}, "quote": "@NotBlank(message = \"Customer name is required\")"},
      {"kind": "rule.validation", "key": "api:quantity.min", "attrs": {"target": "quantity", "constraint": "min", "value": 1, "message": "Quantity must be at least 1", "layer": "api"}, "quote": "@Min(value = 1, message = \"Quantity must be at least 1\")"},
      {"kind": "rule.validation", "key": "api:quantity.max", "attrs": {"target": "quantity", "constraint": "max", "value": 100, "message": "Quantity must be at most 100", "layer": "api"}, "quote": "@Max(value = 100, message = \"Quantity must be at most 100\")"}]},
  "backend/src/main/java/com/acme/order/api/OrderController.java": {"purpose": "REST endpoints for orders.", "key_symbols": [{"name": "approve", "role": "approve endpoint"}],
    "functions": [
      {"q": "OrderController.list", "from": "public List<Order> list(", "len": 3, "calls": [["OrderService.list", "orderService.list("]]},
      {"q": "OrderController.create", "from": "public Order create(", "len": 3, "calls": [["OrderService.create", "orderService.create("]]},
      {"q": "OrderController.approve", "from": "public void approve(@PathVariable Long id) {", "len": 3, "calls": [["OrderService.approve", "orderService.approve("]]}],
    "facts": [
      {"kind": "auth.permission", "key": "api:SALES:OrderController.create", "attrs": {"subject": "SALES", "object": "OrderController.create", "source": "annotation", "layer": "api"}, "quote": "@PreAuthorize(\"hasRole('SALES')\")"},
      {"kind": "auth.permission", "key": "api:MANAGER:OrderController.approve", "attrs": {"subject": "MANAGER", "object": "OrderController.approve", "source": "annotation", "layer": "api"}, "quote": "@PreAuthorize(\"hasRole('MANAGER')\")"}]},
  "backend/src/main/resources/db/migration/V1__orders.sql": {"purpose": "Creates the orders table.", "functions": [],
    "facts": [
      {"kind": "data.table", "key": "orders", "attrs": {"comment": "Đơn hàng"}, "quote": "COMMENT ON TABLE orders IS 'Đơn hàng';"},
      {"kind": "data.column", "key": "orders.customer_name", "attrs": {"table": "orders", "type": "VARCHAR(30)", "nullable": false, "comment": "Tên khách hàng"}, "quote": "customer_name VARCHAR(30) NOT NULL,"},
      {"kind": "data.column", "key": "orders.status", "attrs": {"table": "orders", "type": "VARCHAR(20)", "nullable": true, "default": "PENDING"}, "quote": "status VARCHAR(20) DEFAULT 'PENDING'"},
      {"kind": "rule.validation", "key": "db:customer_name.required", "attrs": {"target": "orders.customer_name", "constraint": "required", "layer": "db"}, "quote": "customer_name VARCHAR(30) NOT NULL,"},
      {"kind": "rule.validation", "key": "db:customer_name.max_length", "attrs": {"target": "orders.customer_name", "constraint": "max_length", "value": 30, "layer": "db"}, "quote": "customer_name VARCHAR(30) NOT NULL,"}]}
}
~~~

Keep in mind: the Order entity fact's len: 32 spans the class to its last line (37). The @Query line carries both the write effect and the transition, so they share a line (PC-20 puts write first).

- [ ] **Step 1: Write the failing tests**

~~~python
import pytest
from fixture_llm import fixture_understanding, GOLDEN, q
pytestmark = pytest.mark.asyncio

async def test_stage1_golden():
    u, snap, run = await fixture_understanding()
    assert sorted(u.components) == GOLDEN["components"]
    assert sorted(f.key for f in u.facts_of("contract.http.provides")) == GOLDEN["endpoints"]
    assert sorted([q(u, e.src), q(u, e.dst)] for e in u.edges if e.kind == "link") == GOLDEN["links"]
    assert [{"id": e.id, "write": e.write, "entities": e.entities} for e in u.entries] == GOLDEN["entries"]
    for qual, text in GOLDEN["labels_in_top3"]:                                  # AC-70
        assert text in [l.text for l in u.labels[u.fn_by_qualified(qual).id]], (qual, text)
    t = u.facts_of("test.case")[0]
    assert [q(u, x) for x in t.attrs["targets"]] == GOLDEN["test_targets"]["shouldRejectWhenStockEmpty"]
    b = u.brief
    assert [[a.name, a.kind] for a in b.actors] == GOLDEN["actors"]
    assert [{"id": c.id, "code": c.code, "primary_entity": c.primary_entity, "entries": sorted(c.entries)}
            for c in b.capabilities] == GOLDEN["capabilities"]
    assert [{"name": e.name, "states": e.states} for e in b.entities] == GOLDEN["entities"]
    assert [[x.name, x.kind] for x in b.external_systems] == GOLDEN["external_systems"]
    assert [[k.kind, k.subject] for k in b.unknowns] == GOLDEN["brief_unknowns"]
    assert u.stats["facts_dropped_ungrounded"] == 0 and u.stats["facts_dropped_short_quote"] == 0

async def test_stage1_top_thing_label():
    u, _, _ = await fixture_understanding()
    thing = [l for l in u.labels["data.entity:Order"] if l.cls == "thing"]
    assert thing[0].text == GOLDEN["top_thing_label"]["Order"]

async def test_stage1_without_readme():
    u, snap, _ = await fixture_understanding(readme=False)
    assert "README.md" not in snap and sorted(u.components) == GOLDEN["components"]

async def test_stage1_prompt_sizes():
    _, _, run = await fixture_understanding()
    assert run.meter.summary()["extract"]["max_in"] <= 8000                     # FA App. A: largest prompt ≤ 8K
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_understand.py -v -p no:cacheprovider
- [ ] **Step 3: Implement understand.py; write the extraction JSON and fixture_llm.py.** When a golden assertion fails, trace it to the owning module (Tasks 1–9) and fix that module. If the golden contradicts a rule of this plan, stop and report the assertion and the rule; never edit the golden silently.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

# Stage 2 — Engine v2 (developer wiki)

### Task 12: Frame of slots and budget (A3, A4)

difficulty: normal — GA A3/A4 pseudo-code plus fixed tables.
Checks covered: GA App. A "frame and budget for the worked example in §12 (both depths)"; G1, G4 inputs.

**Files:**
- Create: api/services/wiki/understanding/frame.py
- Test: tests/backend/understanding/test_und_frame.py

**Interfaces:**
- Consumes: Understanding, Component, Fact (Task 1); u.functions, u.files.
- Produces:
  - @dataclass class OutlineSection: title: str; purpose: str; uses: tuple[str, ...] = (); generated: tuple[str, ...] = ().
  - @dataclass class Slot: key: str; doc_type: str; section: str; title: str; required: bool; scope: str | None; unit: str; outline: list[OutlineSection]; cand_files: list[str]; cand_symbols: list[str]; facts: list[str]; generated: list[str]; purpose: str = ""; importance: str = "medium"; aliases: list[str] = field(default_factory=list); related: list[str] = field(default_factory=list); files: list[str] = field(default_factory=list); symbols: list[str] = field(default_factory=list); number: int = 0; issues: list[str] = field(default_factory=list); topic_keywords: list[str] = field(default_factory=list). (The planner turns slots into pages by filling the trailing fields; there is no separate Page class.)
  - SECTIONS = ["Overview", "Architecture", "Components", "Flows", "Topics", "Operations", "Reference"].
  - slot_key(*parts: str) -> str — "--".join(re.sub(r"[^A-Za-z0-9_-]+", "-", p).strip("-") for p in parts) (PC-17).
  - OUTLINES: dict[tuple[str, str], list[OutlineSection]] keyed (doc_type, depth); required H2 = these titles; each list ≤ 4 sections for concise, ≤ 6 for comprehensive:

| doc_type | concise sections (title — uses / generated) | comprehensive adds |
|---|---|---|
| overview | Purpose and Scope — doc.existing; Repository Layout; Build, Run and Configuration — config.value; Main Flows — ui.action, contract.http.provides, job.scheduled, messaging.consumer | Technology Stack; Where to Start |
| architecture | Purpose and Scope; Components — gen component_diagram; Dependencies — contract.http.consumes, messaging.producer, messaging.consumer; Endpoints — contract.http.provides, gen table:http_endpoints | Data and Persistence — data.entity, data.effect, data.table; Cross-cutting Concerns — auth.role, auth.permission, auth.filter, config.value |
| key_flows | Purpose and Scope; Entry Points — ui.action, contract.http.provides, job.scheduled, messaging.consumer; Main Flows — data.effect, notify.send, messaging.producer; Error Handling — rule.guard, ui.message | State Changes — rule.state_transition, rule.calculation |
| configuration (comprehensive only) | — | Purpose and Scope; Configuration Values — config.value; Build and Deployment; Environments |
| component | Purpose and Scope; Responsibilities; Key Files and Symbols; Interfaces and Dependencies — contract.http.provides, contract.http.consumes, messaging.producer, messaging.consumer | Data and State — data.entity, data.effect, rule.state_transition; Error Handling — rule.guard, rule.validation |
| other | same as component concise | — |
| topic | Purpose and Scope; Details; Related Code | — |

    Purposes are one short sentence each (e.g. "Endpoints: the HTTP endpoints this repository provides, grouped by resource."); write them in the module. glossary has no outline (budget-only, PC-15).
  - CORE: dict[str, list[str]] = concise: [overview, architecture, key_flows, glossary], comprehensive: [overview, architecture, key_flows, configuration, glossary]; key_flows is dropped from the core when u.entries is empty.
  - SECTION_OF = {overview: Overview, architecture: Architecture, key_flows: Flows, configuration: Operations, glossary: Reference, component: Components, other: Components, topic: Topics}.
  - TITLES = {"en": {overview: "Overview", architecture: "Architecture", key_flows: "Key Flows", configuration: "Configuration and Deployment", other: "Other components in {unit}"}, "vi": {overview: "Tổng quan", architecture: "Kiến trúc", key_flows: "Luồng chính", configuration: "Cấu hình và triển khai", other: "Các thành phần khác trong {unit}"}} (component pages: the component key).
  - rank_components(u: Understanding) -> list[str] — n(x) = (x − min)/(max − min) (0 when max = min); s = 0.5·n(loc) + 0.3·n(fan_in) + 0.2·n(fact_count); order by s desc, then key.
  - budget(depth: str, n_components: int) -> int — concise max(6, min(12, n)), comprehensive max(15, min(60, 2n)).
  - build_frame(u: Understanding, depth: str) -> list[Slot]:
    1. core slots (keys = doc_type, scope None, unit "", required True);
    2. k = max(1, budget − len(core)); first k ranked components → component slots (slot_key("component", key), scope = component key, unit = Component.unit);
    3. rest: comprehensive → one other slot per (unit, parent) where parent = component key without its last / segment (slot_key("other", unit, parent)), scope = comma-joined component keys; concise → only rows of the architecture table (stored on the architecture slot as facts of nothing; the endpoint table and component diagram already list them);
    4. cand_files: repo-scope slots → all non-test code/config files; component/other → their files; ranked by (carries a slot fact first, then Σ fan-in of its functions desc, then LOC desc, then path), cut to 40; cand_symbols: functions in cand_files that carry a slot fact first, then fan-in desc, then id, cut to 60; facts = ids of facts in scope whose kind is in the union of the outline's uses; generated = union of the outline's generated ids;
    5. finally remove the glossary slot (PC-15) and return slots in (section order, required first, rank) order.

- [ ] **Step 1: Write the failing tests**

~~~python
def worked_example_u():
    # components api (12 files, loc 1200, fan_in 30, facts 8), domain (20 files, loc 2400, fan_in 40, facts 4),
    # infra (9 files, loc 600, fan_in 5, facts 1); one ui_action entry → key_flows present
    ...

def test_ranking_and_budget():
    u = worked_example_u()
    assert rank_components(u) == ["domain", "api", "infra"]
    assert (budget("concise", 3), budget("comprehensive", 3)) == (6, 15)
    assert (budget("concise", 30), budget("comprehensive", 40)) == (12, 60)

def test_worked_example_concise():                       # GA §12
    keys = [s.key for s in build_frame(worked_example_u(), "concise")]
    assert keys == ["overview", "architecture", "component--domain", "component--api", "key_flows"]

def test_worked_example_comprehensive():
    keys = [s.key for s in build_frame(worked_example_u(), "comprehensive")]
    assert keys == ["overview", "architecture", "component--domain", "component--api", "component--infra",
                    "key_flows", "configuration"]

def test_other_components_grouping():
    # 70 components backend/c00 … backend/c69 (unit "backend"), LOC 1000 − i → budget 60, core 5, k = 55
    slots = build_frame(u70, "comprehensive")
    assert len([s for s in slots if s.doc_type == "component"]) == 55
    other = [s for s in slots if s.doc_type == "other"]
    assert [s.key for s in other] == ["other--backend--backend"] and len(other[0].scope.split(",")) == 15

def test_outline_limits():
    for (doc, depth), secs in OUTLINES.items():
        assert len(secs) <= (4 if depth == "concise" else 6) and secs[0].title == "Purpose and Scope"

def test_no_entries_drops_key_flows():
    ...
    assert "key_flows" not in [s.key for s in build_frame(u_without_entries, "concise")]

def test_cand_lists_capped():
    # one component with 70 files and 100 functions
    ...
    assert len(s.cand_files) == 40 and len(s.cand_symbols) == 60
~~~

(worked_example_u builds Understanding with components and files only; a file per component of LOC loc/files; u.entries = [Entry(...)].)

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_frame.py -v -p no:cacheprovider
- [ ] **Step 3: Implement frame.py.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 13: Planner — pass A, pass B, post-processing, fallback (A5)

difficulty: hard — many small rules over LLM output; AC-13.
Checks covered: AC-13; GA App. A "planner post-processing and fallback"; Review Focus 1.

**Files:**
- Create: api/services/wiki/understanding/planner.py
- Modify: api/services/wiki/understanding/fake.py (add ECHO["plan.A"], ECHO["plan.B"])
- Test: tests/backend/understanding/test_und_planner.py

**Interfaces:**
- Consumes: Run, tok (Task 2); Slot, SECTIONS, TITLES, slot_key (Task 12); Understanding; bm25_scores, text_words.
- Produces:
  - Schemas: ASlot{key: str, title: str = "", purpose: str = "", importance: Literal["high","medium","low"] = "medium", merge_into: str | None = None}, ATopic{title: str, purpose: str = "", components: list[str] = [], keywords: list[str] = []}, PassA{slots: list[ASlot] = [], topics: list[ATopic] = []}, BPage{page_key: str, files: list[str] = [], related: list[str] = []}, PassB{pages: list[BPage] = []}.
  - slot_row(s: Slot, u) -> str — f"{s.key} | {s.section} | {s.doc_type} | {s.scope or '-'} | {'required' if s.required else 'optional'} | {purposes} | {fact counts}"; purposes = component summary purposes of the scope (repo summary purpose for repo-scope slots), cut to 200 chars; fact counts = kind=n sorted.
  - async def pass_a(run, slots, u, depth) -> PassA | None — batches per A5 (≤ 60 rows and fits B(planner) → one batch; else one batch per section; a section over the budget → chunks of rows with the section header repeated); prompt exactly the GA §6.1 skeleton with <shared> = u.brief.digest + repo summary purpose/architecture style, <sections> = SECTIONS, <rules> with topics 5 (comprehensive) or 0 (concise); step="plan.A"; outputs merged (slots by key, last wins; topics concatenated); any batch None → None.
  - async def pass_b(run, pages: list[Slot], u, settings) -> None — need = topic pages + pages with len(cand_files) > 25; topic candidates: files of the topic's components ranked by BM25(keywords, file purpose + key symbol names) then fan-in, cut to 40; per_call = max(1, min(8, B(planner) // largest candidate list tokens)); groups of per_call pages in parallel, step="plan.B", prompt lists per page <page key=… title=…> + numbered candidates n. path — purpose; answer files kept only if in that page's candidates (AC-13), cut to 25; related kept only if a planned key. Invalid answer → code selection for that group. All other pages (code): files = cand_files[:25], symbols = cand symbols whose file is in files, cut to 40.
  - related_by_code(pages, u) -> None — for pages without related: up to 5 other pages with the largest |components ∩| + |facts ∩| (> 0), ties by key.
  - post(pages: list[Slot], plan: PassA | None, u, depth, settings) -> tuple[list[Slot], list[str]] (issues):
    1. drop plan.slots whose key is not a slot key; drop merge_into naming an unknown key, a slot in another section or doc type, or a required slot on either side (AC-13);
    2. a slot the plan left out keeps its frame values (required ones are therefore "reinserted");
    3. topics: concise → none; comprehensive → at most 5, components filtered to known keys (a topic with none left is dropped); key slot_key("topic", slug(title)), section Topics, outline topic, cand files as in pass B;
    4. merges: the target keeps its key; the source key goes to aliases; files/facts/symbols are unioned (order kept, dedupe);
    5. drop non-required pages with no cand_files and no facts;
    6. title empty or duplicate → TITLES[lang][doc_type] (component → its key; topic duplicates get  (2)); titles cut to 80, purposes to 300;
    7. sort by (SECTIONS index, importance high→low, title) and set number 1…n;
    8. more than settings.max_pages → drop non-required pages, topic pages first, then lowest importance, then highest number;
    9. comprehensive: one index page per section with ≥ 1 page: key index--<section lower>, doc_type index, title = section name, required True, no outline, placed first in its section.
  - fallback(slots, u) -> list[Slot] — titles from TITLES/component key, purpose = component summary purpose (or repo purpose), importance by rank: top third of the list high, middle third medium, rest low (ceil(n/3) per band); issue planner_fallback.
  - async def plan_wiki(run, u, slots, depth) -> tuple[list[Slot], list[str]] — pass_a → post (or fallback + post(…, None, …) when None) → pass_b → related_by_code.
  - ECHO["plan.A"] → every slot key from the <slots> lines with title = key, importance medium, topics []; ECHO["plan.B"] → for each <page key=…> the first 3 numbered candidates.

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_pass_a_unknown_names_dropped():                       # AC-13
    answer = {"slots": [{"key": "overview", "title": "Tổng quan hệ thống", "importance": "high"},
                        {"key": "invented", "title": "Made up"},
                        {"key": "component--api", "title": "API", "merge_into": "component--domain"},
                        {"key": "component--domain", "title": "Domain", "merge_into": "overview"}],
              "topics": [{"title": "Error handling", "components": ["api", "ghost"], "keywords": ["error"]},
                         {"title": "Ghost topic", "components": ["ghost"]}]}
    pages, issues = await plan_wiki(Run.create(FakeLLM({"plan.A": json.dumps(answer), "plan.B": "{}"}, echo=True)),
                                    u, build_frame(u, "comprehensive"), "comprehensive")
    keys = [p.key for p in pages]
    assert "invented" not in keys and "topic--Ghost-topic" not in keys and "topic--Error-handling" in keys
    assert "component--api" not in keys and "component--api" in next(p for p in pages if p.key == "component--domain").aliases
    assert next(p for p in pages if p.key == "overview").title == "Tổng quan hệ thống"
    assert next(p for p in pages if p.key == "component--domain").title == "Domain"   # merge into required overview refused

async def test_required_reinserted_and_numbered():
    answer = {"slots": [{"key": "component--api", "title": "API", "importance": "high"}]}
    pages, _ = await plan_wiki(run_with(answer), u, build_frame(u, "concise"), "concise")
    assert {"overview", "architecture", "key_flows"} <= {p.key for p in pages}
    assert [p.number for p in pages] == list(range(1, len(pages) + 1))

async def test_pass_a_invalid_gives_fallback():
    run = Run.create(FakeLLM({"plan.A": "not json", "plan.A.repair": "still not", "plan.B": "{}"}, echo=True))
    pages, issues = await plan_wiki(run, u, build_frame(u, "comprehensive"), "comprehensive")
    assert "planner_fallback" in issues
    comps = [p for p in pages if p.doc_type == "component"]
    assert [p.importance for p in comps] == ["high", "medium", "low"]

async def test_pass_b_files_filtered():
    # a component slot with 30 candidate files; plan.B answers 2 real files, 1 invented file, related ["nope", "overview"]
    ...
    assert p.files == [real1, real2] and p.related == ["overview"]

async def test_concise_has_no_topics_and_no_index():
    ...
    assert not [p for p in pages if p.doc_type in ("topic", "index")]

async def test_comprehensive_index_pages():
    ...
    idx = [p.key for p in pages if p.doc_type == "index"]
    assert idx == ["index--overview", "index--architecture", "index--components", "index--flows", "index--operations"]

async def test_max_pages():
    # Settings(max_pages=5); comprehensive frame: overview, architecture, key_flows, configuration + 8 component pages
    pages, _ = await plan_wiki(Run.create(FakeLLM(echo=True), Settings(max_pages=5)), u8,
                               build_frame(u8, "comprehensive"), "comprehensive")
    non_index = [p for p in pages if p.doc_type != "index"]
    assert {"overview", "architecture", "key_flows", "configuration"} <= {p.key for p in non_index}
    assert len(non_index) == 5
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_planner.py -v -p no:cacheprovider
- [ ] **Step 3: Implement planner.py and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 14: Context assembly (A6)

difficulty: normal — deterministic code with given caps.
Checks covered: GA App. A "context caps, rollover and determinism"; AC-14 inputs.

**Files:**
- Create: api/services/wiki/understanding/context.py
- Test: tests/backend/understanding/test_und_context.py

**Interfaces:**
- Consumes: Slot (Task 12), Understanding, Snapshot, label, tok, Settings.
- Produces:
  - CAPS = {1: .05, 2: .20, 3: .20, 4: .40, 5: .05, 6: .05, 7: .05}.
  - @dataclass class Context: blocks: dict[int, list[str]]; allowed: set[str]; source_hash: str; budget: int; used: dict[int, int]; complete_1_3: bool; symbols_included: int; symbols_total: int; items: list[tuple[int, str, str]] (items = (block, name, text) for section assignment in Task 16).
  - trim_body(lines: list[str]) -> list[str] (FR-GEN-75 at experiment scope): drop leading lines that are blank, comments (//, #, slash-star block delimiters) or import/package/from … import/using lines; collapse runs of blank lines to one.
  - cut_body(lines: list[str], start: int) -> str — more than 150 lines → first 120 + "… {n} lines omitted …" + last 30; each line keeps its original text.
  - excerpt(label: str, text: str) -> str = f'<source label="{label}">\n{text}\n</source>'. Labels are repo-relative path:a-b (deepwiki-open citations use repo-relative paths; GA writes repo/path:a-b for multi-repo workspaces).
  - assemble(page: Slot, u: Understanding, snap: Snapshot, settings: Settings, *, fixed_tokens: int) -> Context with B = settings.B("writer") − fixed_tokens (caller passes tok(system + page plan + outline)):
    - block 1: repo summary as purpose / domain / architecture_style / main flows; over cap → purpose + architecture style only;
    - block 2: page facts sorted by key, one row each | {key} | {k=v for the first 3 attrs} | [{label}]() |; rows that do not fit → final row +{n} more (generated table);
    - block 3: summaries of the page's components (scope) then of page.files in order, each <summary of="{key or path}">{purpose}; key symbols: …</summary>, until the cap;
    - block 5: signatures (first line of the function, stripped) of one-hop callers/callees of page symbols, ordered by fan-in desc then id, each an excerpt with label path:start-start;
    - block 6: text of the evidence ranges of page facts of kinds config.value, data.table, data.column, ui.screen, in fact order, as excerpts;
    - block 7: glossary entries of u.brief.glossary whose term occurs in blocks 1–6;
    - spare = Σ_{b≠4} (cap_b − used_b); block 4: bodies of page.symbols in order, trim_body + cut_body, label = the function's real range, added while used_4 + tok ≤ cap_4 + spare;
    - allowed = excerpt labels ∪ evidence labels of facts in block 2 ∪ sources of summaries in block 3;
    - source_hash = sha256("\n".join(sorted(allowed) + sorted(fact keys) + sorted(sha256 of page files)));
    - ties everywhere: path, then start line; complete_1_3 = nothing cut from blocks 1–3; symbols_total = len(page.symbols).
  - render(ctx: Context) -> tuple[str, str] — (shared, context): shared = block 1 + block 7 + u.brief.digest (computed by caller), context = blocks 2–6 joined with blank lines.

- [ ] **Step 1: Write the failing tests**

~~~python
def test_caps_and_rollover():
    s = Settings().with_budget("writer", 10_000)
    ctx = assemble(page, u, snap, s, fixed_tokens=500)
    assert ctx.budget == 9_500
    for b in (1, 2, 3, 5, 6, 7):
        assert ctx.used[b] <= CAPS[b] * ctx.budget
    spare = sum(CAPS[b] * ctx.budget - ctx.used[b] for b in (1, 2, 3, 5, 6, 7))
    assert ctx.used[4] <= CAPS[4] * ctx.budget + spare
    assert ctx.used[4] > CAPS[4] * ctx.budget            # page with few facts → bodies use the spare

def test_overflow_row():
    # page with 400 facts → last block-2 row starts with "+" and ends with "more (generated table)"
    ...

def test_body_cut_and_label():
    # function with 300 lines at 10-309
    ...
    assert "… 150 lines omitted …" in body and '<source label="a/b.py:10-309">' in body

def test_determinism():
    a = assemble(page, u, snap, s, fixed_tokens=0)
    u2 = u.model_copy(update={"facts": list(reversed(u.facts)), "edges": list(reversed(u.edges))})
    b = assemble(page, u2, snap, s, fixed_tokens=0)
    assert a.blocks == b.blocks and a.allowed == b.allowed and a.source_hash == b.source_hash

def test_allowed_set():
    ctx = assemble(page, u, snap, s, fixed_tokens=0)
    assert fact_label in ctx.allowed and summary_source in ctx.allowed and body_label in ctx.allowed

def test_trim_body():
    assert trim_body(["// c", "import x;", "", "", "int a;", "", "", "int b;"]) == ["int a;", "", "int b;"]
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_context.py -v -p no:cacheprovider
- [ ] **Step 3: Implement context.py.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 15: Code-generated parts (A8: component diagram, endpoint table, insert)

difficulty: normal — fully specified output formats.
Checks covered: AC-14 (generated parts byte-identical for the same input); GA App. A A8 scope.

**Files:**
- Create: api/services/wiki/understanding/generated.py
- Test: tests/backend/understanding/test_und_generated.py

**Interfaces:**
- Consumes: Understanding, component_edges (Task 5), label.
- Produces:
  - component_diagram(u: Understanding, snap: Snapshot) -> str — Mermaid:
    ~~~
    graph TD
      subgraph u0["backend"]
        c0["backend/api"]
        …
      end
      c0 -->|3| c2
    ~~~
    Units sorted; node ids c<i> by sorted component key; more than 30 components → one node per unit instead (n<i>["<unit>"], no subgraphs, edges aggregated per unit pair, self-edges dropped); edges from component_edges (both exact and inferred), label = count, keep the 60 largest by (−count, src, dst), print sorted by (src id, dst id); result wrapped in ~~~mermaid fences.
  - endpoint_table(u: Understanding, files: set[str] | None = None) -> str — | Method | Path | Handler | Source | + |---|---|---|---| + one row per contract.http.provides fact sorted by key (restricted to files when given): | GET | /api/orders | OrderController.list | [path:a-b]() |; no endpoints → "".
  - GENERATED_DESC = {"component_diagram": "diagram of components and the calls between them", "table:http_endpoints": "table of HTTP endpoints with handlers"}.
  - render_parts(ids: list[str], u, snap) -> dict[str, str] — empty parts left out.
  - insert(md: str, parts: dict[str, str], assigned: dict[str, str]) -> str — for each id in sorted order: <!-- gen:id --> present → replaced; else appended at the end of the H2 section whose title equals assigned[id] (case-insensitive), else at the end of the first H2 section, else at the end; then every remaining <!-- gen:… --> marker is removed. Parts are separated by one blank line.

- [ ] **Step 1: Write the failing tests**

~~~python
def test_component_diagram_exact():
    # u with components backend/api, backend/service, ui/app; edges api→service ×2 (call), ui/app→backend/api ×1 (link only → ignored)
    assert component_diagram(u, snap) == (
        "~~~mermaid\ngraph TD\n"
        '  subgraph u0["backend"]\n    c0["backend/api"]\n    c1["backend/service"]\n  end\n'
        '  subgraph u1["ui"]\n    c2["ui/app"]\n  end\n'
        "  c0 -->|2| c1\n~~~")

def test_component_diagram_is_deterministic():                        # AC-14
    assert component_diagram(u, snap) == component_diagram(shuffled(u), snap)

def test_grouping_over_30_and_edge_cap():
    # 40 components in 4 units, 100 distinct inter-component edges
    d = component_diagram(big_u, snap)
    assert "subgraph" not in d and d.count('["') == 4 and d.count("-->") <= 60

def test_endpoint_table():
    assert endpoint_table(fixture_like_u).splitlines()[2] == \
        "| GET | /api/orders | OrderController.list | [backend/src/main/java/com/acme/order/api/OrderController.java:19-20]() |"

def test_insert():
    md = "## Purpose and Scope\n\nA.\n\n## Components\n\nB.\n<!-- gen:component_diagram -->\n\n## Endpoints\n\nC.\n<!-- gen:unknown -->\n"
    out = insert(md, {"component_diagram": "D1", "table:http_endpoints": "T1"}, {"table:http_endpoints": "Endpoints"})
    assert "B.\nD1" in out and out.rstrip().endswith("C.\n\nT1") and "gen:" not in out
    assert insert("## A\n\nx\n\n## B\n\ny\n", {"p": "P"}, {}) == "## A\n\nx\n\nP\n\n## B\n\ny\n"
~~~

(19–20 = the @GetMapping line and the handler line found by the Spring parser in the fixture controller.)

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_generated.py -v -p no:cacheprovider
- [ ] **Step 3: Implement generated.py.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 16: Writer — page mode, section mode, repetition and unfinished guards (A7)

difficulty: hard — two modes, retries and joins.
Checks covered: GA App. A "section mode assignment and join"; G3; Review Focus 5, 8.

**Files:**
- Create: api/services/wiki/understanding/writer.py
- Modify: api/services/wiki/understanding/fake.py (add ECHO["write.page"], ECHO["write.section"], ECHO["write.purpose"])
- Test: tests/backend/understanding/test_und_writer.py

**Interfaces:**
- Consumes: Run, tok, Settings (Task 2); Slot, OutlineSection (Task 12); Context, render (Task 14); GENERATED_DESC (Task 15); bm25_scores, text_words.
- Produces:
  - DEPTH_LIMITS = {"concise": {"h2": 4, "diagrams": 2, "out": 4000}, "comprehensive": {"h2": 6, "diagrams": 3, "out": 8000}}.
  - SYSTEM_PAGE — the GA §8 SYSTEM text with {language}, {h2}, {diagrams} placeholders (language name via api.services.wiki.prompts.language_name).
  - build_page_prompt(page: Slot, ctx: Context, digest: str, depth: str, language: str, related: list[tuple[str, str]], *, section: OutlineSection | None = None, items: list[str] | None = None) -> str — GA §8 skeleton; <outline> has one line per section - {title}: {purpose}; <generated> lines id: description; section mode adds <section title="{title}"> and asks for that section only, with items instead of the full context.
  - fits(ctx: Context) -> bool — ctx.complete_1_3 and ctx.symbols_included >= min(10, ctx.symbols_total).
  - assign_items(items: list[tuple[int, str, str]], outline: list[OutlineSection]) -> dict[str, list[str]] — "Purpose and Scope" receives nothing; a block-2 row goes to the first section whose uses contains the fact kind; other items to the best bm25_scores(text_words(name + text[:300]), [text_words(title + " " + purpose)]) section, ties → earlier section; a section without items still gets a call.
  - strip_fence(md: str) -> str — removes one wrapping ~~~markdown / ~~~ fence.
  - is_repetitive(md: str) -> bool and is_unfinished(md: str, out_tokens: int, max_tokens: int) -> bool (PC-19).
  - dedupe_mermaid(md: str) -> str — removes a Mermaid block identical to an earlier one.
  - @dataclass class WriteResult: md: str; mode: str; issues: list[str].
  - async def write_page(run: Run, page: Slot, ctx: Context, digest: str, depth: str, related: list[tuple[str, str]]) -> WriteResult:
    - max_tokens = min(run.settings.out("writer"), DEPTH_LIMITS[depth]["out"]);
    - page mode when fits(ctx): one step="write.page" call;
    - else section mode: one step="write.section" call per H2 except "Purpose and Scope", max_tokens = min(out(writer), 2000), items of that section cut to B(writer); then one step="write.purpose" call with header + first paragraph of every section + generated list; join in outline order; dedupe_mermaid;
    - after each call: strip_fence; empty output → issue empty_output; repetitive or unfinished → retry that call once (issue retried_repetition / retried_unfinished); still bad → keep it, issue repetition / unfinished.
  - async def write_section(run, page, ctx, digest, depth, section: OutlineSection) -> str — the section-mode call for one section (used by validation for missing sections).
  - ECHO entries: write.page → for each outline line - T: P, text "## T\n\nT: P This part is described from {label}.\n\nSources: [{label}]()\n" where label is the i-th <source label="…"> of the prompt (cycling; none → no Sources line); write.section → same for the <section title=…> only; write.purpose → "## Purpose and Scope\n\nThis page covers the listed sections.\n".

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_page_mode_one_call():
    run = Run.create(FakeLLM(echo=True))
    r = await write_page(run, page, ctx_fits, "digest", "concise", [])
    assert r.mode == "page" and [s for s, _, _ in run.llm.calls] == ["write.page"]
    assert r.md.startswith("## Purpose and Scope")

async def test_section_mode_calls_and_order():
    run = Run.create(FakeLLM(echo=True))
    r = await write_page(run, page, ctx_not_fits, "digest", "concise", [])
    steps = [s for s, _, _ in run.llm.calls]
    assert r.mode == "section" and steps.count("write.section") == len(page.outline) - 1 and steps[-1] == "write.purpose"
    assert [l for l in r.md.splitlines() if l.startswith("## ")] == ["## " + s.title for s in page.outline]

def test_assign_items():
    outline = OUTLINES[("architecture", "concise")]
    got = assign_items([(2, "contract.http.provides:GET /x", "| GET /x |"), (4, "OrderController.list", "list orders")], outline)
    assert got["Endpoints"] == ["| GET /x |"] and got["Purpose and Scope"] == []

def test_repetition_ignores_citations():
    md = "\n\n".join(f"Paragraph {i} about a different thing number {i}.\nSources: [api/services/wiki/tasks.py:10-20]()" for i in range(5))
    assert not is_repetitive(md)
    assert is_repetitive(("The same sentence repeats again and again in this output text. " * 4))

def test_unfinished():
    assert is_unfinished("## A\n\nThe text stops in the middle of", 3990, 4000)
    assert not is_unfinished("## A\n\nDone.", 3990, 4000) and not is_unfinished("## A\n\nno end", 100, 4000)

async def test_retry_on_repetition_then_ok():
    bad = "## Purpose and Scope\n\n" + "Loop loop loop loop loop loop loop loop loop loop loop. " * 5
    run = Run.create(FakeLLM({"write.page": [bad, "## Purpose and Scope\n\nFine.\n"]}))
    r = await write_page(run, page, ctx_fits, "d", "concise", [])
    assert r.md.endswith("Fine.\n") and "retried_repetition" in r.issues

async def test_empty_output():
    r = await write_page(Run.create(FakeLLM({"write.page": ""})), page, ctx_fits, "d", "concise", [])
    assert r.md == "" and "empty_output" in r.issues

def test_strip_fence_and_dedupe():
    assert strip_fence("~~~markdown\n## A\n~~~") == "## A"
    m = "~~~mermaid\ngraph TD\n a-->b\n~~~"
    assert dedupe_mermaid(f"## A\n{m}\n## B\n{m}\n").count("graph TD") == 1

async def test_g3_small_budget_prompt_cap():
    s = Settings().with_budget("writer", 10_000)
    run = Run.create(FakeLLM(echo=True), s)
    ctx = assemble(big_page, u, snap, s, fixed_tokens=tok(SYSTEM_PAGE))
    await write_page(run, big_page, ctx, "d", "comprehensive", [])
    assert max(r.prompt_tokens for r in run.meter.records) <= 10_000 + s.out("writer")   # B is input-only
~~~

(The last assertion is loose on purpose; Task 25 reports the exact largest prompt.)

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_writer.py -v -p no:cacheprovider
- [ ] **Step 3: Implement writer.py and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 17: Validation and repair (A9)

difficulty: hard — citation parsing edge cases and one repair round.
Checks covered: AC-11; G2; Review Focus 6.

**Files:**
- Create: api/services/wiki/understanding/validate.py
- Modify: api/services/wiki/understanding/fake.py (add ECHO["repair"])
- Test: tests/backend/understanding/test_und_validate.py

**Interfaces:**
- Consumes: Run; Slot; Context; Snapshot; write_section (Task 16); TITLES (Task 12).
- Produces:
  - @dataclass class Citation: span: tuple[int, int]; path: str; a: int | None; b: int | None; form: str (form ∈ sources_line, link, bare, whole_file).
  - PATH = r"(?:[^\[\]\s:()]|\[[^\[\]\s]*\])+" (one nested bracket level, e.g. src/app/[owner]/[repo]/page.tsx).
  - parse_citations(md: str) -> list[Citation] — forms: [PATH:a-b]() and [PATH:a]() (link; inside a Sources: line form sources_line); [Sources: PATH:a-b, PATH:c-d]() (each one a citation); bare PATH:a-b where PATH contains / or . and is not inside a link; whole-file [PATH]() where PATH contains / or an extension. Code spans and fenced code blocks are skipped.
  - check(c: Citation, snap: Snapshot, allowed: set[str]) -> tuple[bool, bool] — valid = path in snapshot (not skipped) and 1 ≤ a ≤ b ≤ len(lines) (whole-file: path exists); grounded = valid and overlaps an allowed label of the same path (whole-file: any allowed label of that path).
  - remove_bad(md, cites, results) -> str — removes citations that are invalid or not grounded (PC-18); a Sources: line left without citations is removed.
  - fix_links(md: str, page_keys: set[str]) -> str — [text](target) where target is not http(s)://, not #…, not empty and not a page key → text.
  - MERMAID_TYPES = ("graph", "flowchart", "sequenceDiagram", "classDiagram", "stateDiagram", "stateDiagram-v2", "erDiagram", "gantt", "pie", "journey", "mindmap", "timeline"); mermaid_ok(block: str) -> bool — first non-empty line starts with a known type; (), [], {} balanced; even number of ".
  - sections(md: str) -> list[tuple[str, str]] — (H2 title, body) in order; text before the first H2 belongs to "".
  - missing_sections(md, page, language) -> list[str] — outline titles absent (case-insensitive; aliases = the same title in TITLES of other languages is not needed for outlines, so compare the English outline title and its translation if page.outline was translated).
  - strip_fact_markers(md, page) -> str — [F:<key>] naming a fact not in page.facts is removed.
  - @dataclass class Validation: md: str; counts_raw: dict[str, int]; counts_final: dict[str, int]; issues: list[str]; failed: bool (counts keys total, valid, grounded).
  - REPAIR_PROMPT = "SYSTEM You fix one section of a wiki page. Keep its meaning; fix only the listed problems. Cite only labels from <allowed> as [label](). Output the section only, starting with its \"## \" heading.\nUSER <problems>{problems}</problems>\n<allowed>{labels}</allowed>\n<section>\n{draft}\n</section>" (labels sorted, cut to the 200 of the same paths as the draft's citations, then others).
  - async def validate_page(run, md, page, ctx, snap, page_keys, *, depth, write_missing) -> Validation:
    1. counts_raw from the draft; remove bad citations; fix_links; strip_fact_markers;
    2. problems per section: zero valid citations in a section that has text (code-built tables excluded), failing Mermaid; page problems: missing sections, zero valid citations on the page, len(md) < settings.min_chars;
    3. one round: each failing section → one step="repair" call in parallel, replacing that section; each missing section → write_missing(section); len < min_chars alone is not repaired (issue short_page); re-run step 1–2 once;
    4. still zero valid citations on the page → failed=True; failing Mermaid → replaced by ~~~text block + line "Diagram could not be checked and is shown as text."; other problems → issues (missing_section:<title>, no_citation_section:<title>);
    5. counts_final from the final text.
  - ECHO["repair"] → the <section> body with Sources: [<first allowed label>]() appended.

- [ ] **Step 1: Write the failing tests**

~~~python
def test_citations_nested_brackets():
    md = "Text.\nSources: [src/app/[owner]/[repo]/page.tsx:1-5](), [api/x.py:3-4]()\nSee api/y.py:2-3 and [api/z.py]()."
    got = [(c.path, c.a, c.b, c.form) for c in parse_citations(md)]
    assert got == [("src/app/[owner]/[repo]/page.tsx", 1, 5, "sources_line"), ("api/x.py", 3, 4, "sources_line"),
                   ("api/y.py", 2, 3, "bare"), ("api/z.py", None, None, "whole_file")]

def test_code_spans_ignored():
    assert parse_citations("Call a/b.py:1-2 here.\n~~~\nx/y.py:1-2\n~~~") == []

async def test_fabricated_and_out_of_range_removed():                       # AC-11
    md = ("## Purpose and Scope\n\nGood.\nSources: [a.py:1-3]()\n\n"
          "## Details\n\nBad.\nSources: [ghost.py:1-2](), [a.py:50-60](), [a.py:8-9]()\n")
    # snapshot a.py has 20 lines; allowed = {"a.py:1-5"}
    v = await validate_page(run_echo, md, page_two_sections, ctx_allowed, snap, {"p"}, depth="concise", write_missing=never)
    assert v.counts_raw == {"total": 4, "valid": 2, "grounded": 1}
    assert "ghost.py" not in v.md and "a.py:50-60" not in v.md and "a.py:8-9" not in v.md   # 8-9 valid but not grounded
    assert v.counts_final["valid"] == v.counts_final["grounded"] == v.counts_final["total"]

async def test_repair_one_round_then_failed():
    run = Run.create(FakeLLM({"repair": "## Details\n\nStill nothing.\n"}))
    md = "## Purpose and Scope\n\nNo cites.\n\n## Details\n\nNo cites.\n"
    v = await validate_page(run, md, page_two_sections, ctx_allowed, snap, set(), depth="concise", write_missing=never)
    assert v.failed and sum(1 for s, _, _ in run.llm.calls if s == "repair") == 2   # both sections, one round

async def test_missing_section_written_in_section_mode():
    ...
    assert "## Details" in v.md and calls == ["Details"]

def test_links_and_mermaid():
    assert fix_links("[A](overview) [B](nope) [C](https://x) [D](#h)", {"overview"}) == "[A](overview) B [C](https://x) [D](#h)"
    assert mermaid_ok("graph TD\n a[x] --> b(y)") and not mermaid_ok("graph TD\n a[x --> b") and not mermaid_ok("hello")

async def test_bad_mermaid_becomes_text():
    ...
    assert "~~~text" in v.md and "Diagram could not be checked" in v.md
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_validate.py -v -p no:cacheprovider
- [ ] **Step 3: Implement validate.py and the ECHO entry.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 18: Engine v2, request/cache schema fields, task dispatch

difficulty: hard — touches deepwiki-open's task flow and cache format.
Checks covered: GA App. A scope ("engine flag, results in the existing cache JSON, frontend unchanged"); G1, G4 on the fixture; Review Focus 8.

**Files:**
- Modify: api/schemas/repo.py (fields + enum value), api/schemas/wiki.py (optional cache fields), api/services/wiki/tasks.py (dispatch block at the top of generate_repo_wiki only)
- Create: api/services/wiki/understanding/engine_v2.py, api/services/wiki/understanding/run.py
- Test: tests/backend/understanding/test_und_engine_v2.py, tests/backend/understanding/test_und_run.py

**Interfaces:**
- Consumes: Tasks 1–17; api.repository.Repo(repo_url, type, access_token=) (.is_local, .downloaded, .download(), .save_path); api.services.wiki.structure.detect_default_branch(path); api.services.wiki.content.RepoUrlContext(type, repo_url, default_branch), post_process_wiki_content(content, file_paths, ctx); api.services.wiki.save_wiki_cache(owner=, repo=, repo_type=, language=, wiki_cache=); WikiPage, WikiSection, WikiStructureModel, WikiCacheData, RepoInfo.
- Produces (schema edits, additive only):
  - api/schemas/repo.py WikiTaskRequest: engine: Literal["v1", "v2"] = Field("v1", description="Generation engine"), wiki_type: Literal["comprehensive", "concise", "functional"] | None = Field(None, description="Wiki type; overrides comprehensive when set"), property depth -> str = wiki_type if it is comprehensive/concise, else "comprehensive" if self.comprehensive else "concise". repo_key unchanged.
  - TaskStatus.UNDERSTANDING = "understanding" (inserted after INDEXING; is_terminal unchanged).
  - api/schemas/wiki.py WikiCacheData: engine: str | None = None, wiki_type: str | None = None, brief: dict | None = None, functional_model: dict | None = None, run_report: dict | None = None.
  - api/services/wiki/tasks.py, first lines inside generate_repo_wiki before try::
    ~~~python
    if task.request.engine == "v2" or task.request.wiki_type == "functional":
        from api.services.wiki.understanding.run import run_understanding_task
        await run_understanding_task(task)
        return
    ~~~
- Produces (engine_v2.py):
  - @dataclass class EngineResult: structure: WikiStructureModel; pages: dict[str, WikiPage]; report: dict; understanding: Understanding.
  - index_content(page: Slot, pages: list[Slot]) -> str — "## Purpose and Scope\n\n" + "\n".join(f"- [{p.title}]({p.key}): {p.purpose}" for p in children by number).
  - to_structure(pages: list[Slot], u, depth, repo_name) -> WikiStructureModel — id="wiki", title=repo_name, description=u.repo_summary.purpose or "", pages = WikiPage(id=key, title, content="", filePaths=files, importance, relatedPages=related) in number order; comprehensive: sections = one WikiSection(id=f"section-{i}", title=section, pages=[keys]) per section in SECTIONS order (index page first), rootSections = all section ids; concise: sections=None, rootSections=None.
  - async def generate_v2(run: Run, root: str, *, depth: str, repo_name: str, url_ctx: RepoUrlContext, filters: dict | None = None, readme: bool = True, on_page: Callable[[str], None] | None = None) -> EngineResult — understand → build_frame → plan_wiki → for each non-index page in parallel: assemble (fixed tokens = tok(SYSTEM_PAGE + page plan + outline)) → write_page → insert(md, render_parts(page.generated), assigned) (assigned = the outline section listing that id) → validate_page (with write_missing = write_section) → post_process_wiki_content(md, page.files, url_ctx); failed page or empty_output → content f"Error generating content: {reason}" (same placeholder as v1) with reason validation_failed / empty_output; index pages by index_content; on_page(key) after each page. report = {"engine": "v2", "depth", "pages": n, "failed": [...], "issues": {key: [...]}, "citations_raw": Σ counts_raw, "citations_final": Σ counts_final, "modes": {"page": n, "section": n}, "meter": run.meter.summary(), "totals": run.meter.totals(), "stats": u.stats}.
- Produces (run.py):
  - async def run_understanding_task(task: WikiTask, *, llm: LLM | None = None, settings: Settings | None = None) -> None — mirrors generate_repo_wiki: Repo(...); download when remote and not downloaded (no RAG index is built); task.default_branch = detect_default_branch(save_path); status UNDERSTANDING; run = Run.create(llm or GeneratorLLM(r.provider, r.model), settings or Settings.from_env() with language=r.language); v2 → generate_v2(...) with status DETERMINING_STRUCTURE before planning (set through a callback after understand), task.wiki_structure set before writing, status GENERATING, task.pages_done += 1 per page; functional → Task 23 fills this branch (until then raise NotImplementedError("functional")); save with save_wiki_cache(...) exactly like tasks._save (token None) plus engine, wiki_type (r.wiki_type or r.depth), brief=u.brief.model_dump(), run_report=report; status COMPLETED; any exception → FAILED, task.error = str(e) (never the token).

- [ ] **Step 1: Write the failing tests**

~~~python
# test_und_engine_v2.py
async def test_v2_on_fixture_concise_and_comprehensive():                 # G1, G4
    for depth, n_comp in (("concise", 4), ("comprehensive", 7)):   # 8 slots; the i18n-only component gets no page
        run = Run.create(fixture_fake(), Settings(language="vi", min_chars=100))
        res = await generate_v2(run, FIXTURE_ROOT, depth=depth, repo_name="order_app",
                                url_ctx=RepoUrlContext(type="local", repo_url=FIXTURE_ROOT, default_branch="main"))
        comp = [p for p in res.structure.pages if p.id.startswith("component--")]
        assert len(comp) == n_comp == GOLDEN["frame"][f"{depth}_component_pages"]
        assert (res.structure.sections is None) == (depth == "concise")
        arch = res.pages["architecture"].content
        assert "graph TD" in arch and "| POST | /api/orders/{id}/approve | OrderController.approve |" in arch
        assert not res.report["failed"] and res.report["citations_final"]["valid"] > 0
        assert set(res.pages) == {p.id for p in res.structure.pages}

async def test_v2_without_readme():                                       # G1
    res = await generate_v2(..., readme=False)
    assert {"overview", "architecture"} <= set(res.pages)

async def test_failed_page_placeholder():
    run = Run.create(fixture_fake(**{"write.page": "", "write.section": "", "write.purpose": ""}), Settings(min_chars=100))
    res = await generate_v2(run, FIXTURE_ROOT, depth="concise", ...)
    assert res.pages["overview"].content.startswith("Error generating content:") and "overview" in res.report["failed"]

# test_und_run.py
def test_request_defaults_unchanged():
    r = WikiTaskRequest(repo_url="x", type="local", owner="o", repo="r")
    assert (r.engine, r.wiki_type, r.depth, r.repo_key) == ("v1", None, "comprehensive", "local_o_r")
    assert WikiTaskRequest(repo_url="x", type="local", owner="o", repo="r", comprehensive=True, wiki_type="concise").depth == "concise"
    assert TaskStatus("understanding") is TaskStatus.UNDERSTANDING and not TaskStatus.UNDERSTANDING.is_terminal()

def test_cache_backward_compatible():
    old = {"wiki_structure": {"id": "w", "title": "t", "description": "d", "pages": []}, "generated_pages": {}}
    c = WikiCacheData.model_validate(old)
    assert c.engine is None and c.brief is None

async def test_dispatch_v1_untouched(monkeypatch):
    called = {}
    monkeypatch.setattr("api.services.wiki.understanding.run.run_understanding_task", lambda t: called.setdefault("x", 1))
    # v1 request: generate_repo_wiki must not call run_understanding_task (patch Repo/repo_index_exist/_determine_structure to raise a marker)
    ...
    assert "x" not in called

async def test_run_task_saves_cache(monkeypatch, tmp_path):
    saved = {}
    async def fake_save(**kw): saved.update(kw)
    monkeypatch.setattr("api.services.wiki.understanding.run.save_wiki_cache", fake_save)
    task = WikiTask.from_wiki_request(WikiTaskRequest(repo_url=FIXTURE_ROOT, type="local", owner="acme", repo="order_app",
                                                      engine="v2", comprehensive=False, language="vi"))
    await run_understanding_task(task, llm=fixture_fake(), settings=Settings(language="vi", min_chars=100))
    assert task.status == TaskStatus.COMPLETED and task.pages_done == len(task.wiki_structure.pages)
    c = saved["wiki_cache"]
    assert c.engine == "v2" and c.wiki_type == "concise" and c.repo.token is None and c.brief["capabilities"]
    assert c.run_report["totals"]["calls"] > 0
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_engine_v2.py tests/backend/understanding/test_und_run.py -v -p no:cacheprovider
- [ ] **Step 3: Implement** the schema fields, the dispatch block, engine_v2.py and run.py. Do not change anything else in tasks.py.
- [ ] **Step 4: Run to verify pass**, then run the **regression** command (existing wiki tests must still pass).
- [ ] **Step 5: Run the full new suite.**

---

# Stage 3 — Functional wiki

### Task 19: Business rules merge and entity lifecycles (FA §4.3, §4.4)

difficulty: normal — merge keys, classes and numbering are fixed by FA-RUL and PC-22.
Checks covered: AC-76, AC-77; golden rules, state_machines, functional_unknowns.

**Files:**
- Create: api/services/wiki/understanding/fn_rules.py
- Test: tests/backend/understanding/test_und_fn_rules.py

**Interfaces:**
- Consumes: Understanding, Fact, Brief, Unknown (Tasks 1, 8); norm_ws, norm_name.
- Produces:
  - STATUS_RE = re.compile(r"(?i)status|state|stage|phase"); LAYER_ORDER = ["api", "domain", "db", "ui"] (message preference); CLASS_ORDER = ["validation", "authorization", "state", "calculation", "integrity"]; SOURCE_ORDER = ["validation", "guard", "transition", "calculation"].
  - norm_target(t: str) -> str — last . segment, lower case, _ removed (orders.customer_name → customername).
  - class Rule(BaseModel): id: str = "", cap: str, cls: str, source: str, merge_key: str, target: str | None = None, constraint: str | None = None, enforced_at: list[str] = [], values: dict[str, Any] = {}, message: str | None = None, condition_text: str | None = None, subjects: list[str] = [], entity: str | None = None, field: str | None = None, from_: list[str] = Field([], alias="from"), to: str | None = None, facts: list[str] = [], inconsistency: bool = False, statement: str = "" (model_config = ConfigDict(populate_by_name=True); dump with by_alias=True).
  - entity_of_target(u, target: str) -> str | None — data.entity with a field whose norm_target(field name) equals norm_target(target), or whose attrs.table equals the part before the last . of a column target; "Order.total" → Order (prefix equals an entity name).
  - rule_capabilities(u, brief, rule) -> list[str] — codes of capabilities whose entities contain the rule's entity (validations/calculations via entity_of_target, transitions via entity), else whose entries' reach contains the fn of one of the rule's facts; sorted unique.
  - merge_rules(u: Understanding, brief: Brief) -> tuple[list[Rule], list[Unknown]] (FA-RUL-01..05, PC-22):
    - validations by (norm_target, constraint): enforced_at sorted, values[layer] = attrs.value when present, message = first message by LAYER_ORDER; target = the normalized target; inconsistency when two layers hold different values or enforced_at == ["ui"] → Unknown(kind="rule_inconsistency", subject=f"{target}:{constraint}", status="open", evidence=fact ids);
    - guards by (norm_ws(condition_text).lower(), message); class state when a subject matches STATUS_RE, authorization when a subject equals an auth.role key or is currentUser/principal, else validation;
    - transitions by (entity, field, from, to), class state; calculations by target, class calculation; a validation enforced only at db → class integrity;
    - merge_key: validation f"{target}:{constraint}", guard f"{condition}|{message}", transition f"{entity}.{field}:{'|'.join(from)}->{to}", calculation target;
    - cap = the single code from rule_capabilities, else GEN; ids per cap BR-<cap>-<nn> (2 digits) after sorting by (CLASS_ORDER, SOURCE_ORDER, merge_key);
    - unknown ids continue the Brief numbering (unk-rule_inconsistency-<n>).
  - class StateMachine(BaseModel): entity, field, states: list[str], initial: str | None, transitions: list[dict] ({"from": str | None, "to": str, "use_cases": list[str], "rule": str}), final: list[str], no_incoming: list[str].
  - build_state_machines(u, rules) -> list[StateMachine] — per entity field whose type is a data.enum key or whose name matches STATUS_RE: states = sorted enum values (else sorted literals of transitions); initial = field default, else the default of the column of the entity table with the same norm_name; one transition per (rule, from value) — a rule without from gives from=None; final = states without outgoing transitions (sorted); no_incoming = states without incoming transitions, excluding the initial state.
  - label_transitions(machines, use_cases) -> None — use_cases of a transition = ids of use cases whose rules contain its rule id (filled after Task 20).
  - render_state_diagram(sm, titles: dict[str, str]) -> str — ~~~mermaid + stateDiagram-v2, [*] --> {initial}, {from} --> {to} : {titles joined ", "} sorted, a None from drawn from state "[any]" as ANY / ANY --> {to}.

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_fixture_rules_golden():                                 # AC-76
    u, _, _ = await fixture_understanding()
    rules, unknowns = merge_rules(u, u.brief)
    got = [r.model_dump(by_alias=True, exclude_none=True) for r in rules]
    for want, have in zip(GOLDEN["rules"], got, strict=True):
        assert {k: have.get(k) for k in want} == want
    assert [[k.kind, k.subject] for k in unknowns] == GOLDEN["functional_unknowns"]

async def test_fixture_state_machine():                                 # AC-77
    u, _, _ = await fixture_understanding()
    rules, _ = merge_rules(u, u.brief)
    sm = build_state_machines(u, rules)
    want = GOLDEN["state_machines"][0]
    assert (sm[0].states, sm[0].initial, sm[0].final, sm[0].no_incoming) == (want["states"], want["initial"], want["final"], want["no_incoming"])
    assert [(t["from"], t["to"]) for t in sm[0].transitions] == [("PENDING", "APPROVED")]
    d = render_state_diagram(sm[0], {})
    assert "[*] --> PENDING" in d and "PENDING --> APPROVED" in d and d.count("-->") == 2

def test_ui_only_rule_and_gen_capability():
    # validation "ui:note.max_length" (ui only); guard reached from entries of two capabilities
    ...
    assert any(k.subject == "note:max_length" for k in unknowns)
    assert next(r for r in rules if r.source == "guard").id.startswith("BR-GEN-")

def test_transition_without_from():
    ...
    assert "ANY --> CLOSED" in render_state_diagram(sm, {})

def test_ids_deterministic():                                          # AC-83 part
    assert [r.id for r in merge_rules(u, b)[0]] == [r.id for r in merge_rules(shuffled(u), b)[0]]
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_rules.py -v -p no:cacheprovider
- [ ] **Step 3: Implement fn_rules.py.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 20: Use cases — candidates, fields, step grammar, exceptions (FA §4.1)

difficulty: hard — DFS event order and slot rules drive H2.
Checks covered: AC-74, AC-81 (backend-only), AC-83 (ids stable); golden use_cases; Review Focus 7.

**Files:**
- Create: api/services/wiki/understanding/fn_usecases.py
- Test: tests/backend/understanding/test_und_fn_usecases.py

**Interfaces:**
- Consumes: Understanding, Entry, Brief (Tasks 1, 8); Rule, norm_target, STATUS_RE (Task 19); resolve_action_handler, norm_http_path (Task 5); text_for_key (Task 7).
- Produces:
  - STEP_ORDER = {"actor_action": 1, "validate_input": 2, "check": 3, "read": 4, "calculate": 5, "write": 6, "transition": 7, "notify": 8, "publish": 8, "call_external": 8, "result": 9}.
  - class Step(BaseModel): id: str, type: str, slots: dict[str, Any], facts: list[str] = [], evidence: list[str] = [] (labels), exact: bool = True.
  - class UCException(BaseModel): id: str, kind: Literal["guard","validation","permission","error_handler"], rule: str | None = None, field: str | None = None, condition: str = "", outcome: str, no_data_change: bool, facts: list[str] = [], evidence: list[str] = [].
  - class UseCase(BaseModel): id: str, kind: Literal["command","query"], cap: str, handler: str | None = None (qualified), entries: list[str], screen: str | None = None, entity: str | None = None, actors: list[str], trigger: dict[str, str], inputs: list[str] = [], preconditions: list[dict] = [], steps: list[Step] = [], exceptions: list[UCException] = [], postconditions: list[dict] = [], rules: list[str] = [], confidence: str = "confirmed", notes: list[str] = [], title: str = "", goal: str = "", reach: list[str] = [].
  - screen_graph(u) -> tuple[str | None, dict[str, list[str]]] — root screen = component of route / (or of its redirect_to route); edges screen → screen from ui.navigation facts (source screen = attrs.screen, or the screen whose .ts file holds the fact; target = component of the route matching attrs.to after replacing :x segments by {} on both sides).
  - nav_path(root, graph, screen) -> list[str] — BFS shortest path, neighbours in sorted order; [root] when equal; [] when unreachable.
  - walk(u, handler_id, rules) -> list[tuple[str, Fact | Edge]] — DFS from the handler over call and link edges (each function visited once); in each function the events are its facts (kinds rule.guard, data.effect, rule.calculation, rule.state_transition, notify.send, messaging.producer, contract.http.consumes) and its outgoing edges, sorted by (line, 0 for facts / 1 for edges, STEP_ORDER of the fact's step type); an edge recurses into its target at that point (PC-20).
  - build_use_cases(u: Understanding, brief: Brief, rules: list[Rule]) -> list[UseCase] — FA-UC-01..05 with these code rules:
    - candidates: write ui_action entries grouped by handler → command; read-only ui_action entries grouped by screen → query (entity = the entity with the largest summed weight, title slot "View/Search {entity}"); endpoint entries → command with actor External client; job → actor Timer; consumer → actor = attrs.broker or Message producer;
    - capability = the capability containing the entry; ids per capability: commands by handler qualified name, then queries by screen key (PC-21) → UC-<code>-<nn>;
    - actors = sorted subjects of auth.permission facts whose object is the action key, the screen key, the qualified name of an endpoint handler in reach (a function in reach that is the handler of a contract.http.provides), or that handler's class name; none → Any authenticated user if an auth.filter fact exists, else User (not determined);
    - trigger = {"screen": screen, "label": text of the action's label_key (or label)}; inputs = attrs.name of the screen's ui.field facts in line order when the action has attrs.form, else [];
    - preconditions in this order: {"kind": "permission", "roles": actors} when permissions exist; {"kind": "navigation", "path": nav_path(...)} for screen use cases when the path is non-empty; {"kind": "state", "entity", "field", "values"} = sorted from values of transition rules in reach (only when a status guard or a transition is in reach); {"kind": "enable", "condition": …} per ui.enable_condition of the action;
    - steps: actor_action {actor, label, screen, inputs}; validate_input {rules} = ids of validation rules with norm_target in the normalized inputs and enforced_at ∩ {ui, api} non-empty (sorted ids), only when non-empty; then events of walk: non-status guard → check {rule, subjects}; status guard → no step (PC-20); data.effect read of an entity other than the use case's primary entity → read {entity}; calculation → calculate {target, rule}; create/update/delete effect → write {entity, op}; transition → transition {entity, from, to}; notify.send → notify {channel}; messaging.producer → publish {topic}; consumes without an outgoing link → call_external {system: method + path}; finally result {screen: component of the handler's ui.navigation target, message: text of the handler's success/info ui.message} when either exists;
    - adjacent steps of the same type merge (slots become lists for entity); more than 12 steps → all check steps merge into one check {count: n, rules: [...]}; ids S1…;
    - exceptions: guards in walk order {kind: guard, rule, condition, outcome: message, no_data_change: the guard comes before every write step}; validations with a message on inputs merged by normalized field, outcome = messages joined "; " in rule-id order, no_data_change true; one permission (outcome "denied", true) when actors come from permissions; one error_handler per handler ui.message with severity error (no_data_change false); at most 15 (the rest counted in notes as "+N more in the rule catalogue"); ids E1…;
    - postconditions: write, transition, notify, publish, non-GET call_external steps as {"kind": type, …slots};
    - rules = sorted ids of rules having a fact whose fn is in reach, plus the validate_input ids; confidence = inferred when any step fact or walked edge is inferred; truncated entry → note "flow may be incomplete".
  - primary_entity(uc_entries) -> str | None — largest summed weight, ties alphabetical.

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_fixture_use_cases_golden():                              # AC-74
    u, _, _ = await fixture_understanding()
    rules, _ = merge_rules(u, u.brief)
    ucs = build_use_cases(u, u.brief, rules)
    for want, uc in zip(GOLDEN["use_cases"], ucs, strict=True):
        have = uc.model_dump()
        for k in ("id", "kind", "handler", "actors", "inputs", "preconditions", "postconditions", "screen", "entity", "entries"):
            if k in want:
                assert have[k] == want[k], (uc.id, k)
        if "steps" in want:
            assert [{"type": s.type, **{k: s.slots.get(k) for k in w if k != "type"}} for s, w in zip(uc.steps, want["steps"], strict=True)] == want["steps"]
            assert [{k: getattr(e, k) for k in w} for e, w in zip(uc.exceptions, want["exceptions"], strict=True)] == want["exceptions"]

def test_backend_only_use_cases():                                     # AC-81, Review Focus 7
    # endpoint POST /api/reports (handler ReportController.create → data.effect create Report), job.scheduled nightly in Cleaner.run
    ucs = build_use_cases(u_backend, build_skeleton(u_backend), [])
    assert [(uc.kind, uc.actors, uc.steps[0].type) for uc in ucs] == [("command", ["External client"], "actor_action"),
                                                                       ("command", ["Timer"], "actor_action")]
    assert all(uc.inputs == [] and uc.screen is None for uc in ucs)

def test_check_steps_merge_over_12():
    # handler walking 14 distinct non-status guards and one write
    ...
    assert len(uc.steps) <= 12 and next(s for s in uc.steps if s.type == "check").slots["count"] == 14

def test_ids_stable_after_rename():                                     # AC-83
    a = [uc.id for uc in build_use_cases(u, b, rules)]
    assert a == [uc.id for uc in build_use_cases(u, b, rules)]
    # renaming OrderListComponent#search → #find keeps the capability id (query use case id stays UC-ORD-03)
    ...
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_usecases.py -v -p no:cacheprovider
- [ ] **Step 3: Implement fn_usecases.py.** Golden mismatch → fix the code; if the golden contradicts a rule here, stop and report.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 21: Permission matrix and test scenarios (FA §4.5, §4.6)

difficulty: normal — table-driven generation.
Checks covered: AC-78, AC-79; golden permission_matrix, scenario_counts, boundaries, covered.

**Files:**
- Create: api/services/wiki/understanding/fn_matrix.py
- Test: tests/backend/understanding/test_und_fn_matrix.py

**Interfaces:**
- Consumes: UseCase (Task 20), Rule (Task 19), Understanding; ident_words, text_words, stem, STOPWORDS, overlap.
- Produces:
  - class PermissionMatrix(BaseModel): roles: list[str], use_cases: list[str], allowed: list[list[str]], ui_only: list[list[str]], statement: str | None = None.
  - build_matrix(u, ucs) -> PermissionMatrix — roles = sorted auth.role keys ∪ permission subjects; a cell [role, uc] is allowed when the role is in the use case's permission-derived actors; ui_only when every granting permission fact of that cell has layer == "ui"; no auth.* facts → statement = "No role restriction found in code" and empty lists.
  - class Scenario(BaseModel): id: str, uc: str, kind: Literal["main","exception","boundary","role","state"], title: str, given: str, expected: str, field: str | None = None, rows: list[list] = [], words: list[str] = [], covered_by: list[str] = [].
  - build_scenarios(u, ucs, rules, matrix, language: str = "en") -> dict[str, list[Scenario]] (FA-TST-01, PC-23): order main → one per exception except permission → one boundary set per input field having min/max/min_length/max_length rules (values from the server-side layer when layers disagree: first of api, domain, db, else ui; rows min−1 rejected, min accepted, max accepted, max+1 rejected for the bounds that exist) → one per role in matrix.roles without the use case (only when the use case has permission actors) → one per state of the precondition's state machine outside its from values (sorted); query use cases get the main scenario only; ids TS-<uc id>-<nn>; at most 30; titles/given/expected from the Task 22 templates (import lazily; until Task 22 exists use plain English strings with the same slots).
  - scenario_words(s: Scenario, uc, rules) -> set[str] — main: entity names of postconditions + words of the success message; exception: ident_words(condition) + text_words(outcome); boundary: field words; role: role name; state: field + state; all lower-cased, minus STOPWORDS, stemmed.
  - mark_coverage(u, ucs, scenarios) -> None — tests whose targets intersect the use case's reach; each test marks at most one scenario of the use case (FA-TST-02 v1.1): the one with the highest overlap(test words, scenario words) when that is ≥ 0.5, ties by higher jaccard, then scenario id (test words = attrs.words minus STOPWORDS, stemmed). A test whose raw attrs.words contain one of reject, fail, throw, invalid, deny, error, not, cannot, without, forbidden, unauthorized (compared stemmed) is never matched against the main scenario.

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_fixture_matrix_and_scenarios():                          # AC-78, AC-79
    u, ucs, rules = await fixture_model()          # helper in this test file: understanding + rules + use cases
    m = build_matrix(u, ucs)
    assert m.model_dump(include={"roles", "allowed", "ui_only"}) == GOLDEN["permission_matrix"]
    sc = build_scenarios(u, ucs, rules, m)
    mark_coverage(u, ucs, sc)
    assert {k: len(v) for k, v in sc.items()} == GOLDEN["scenario_counts"]
    b = [s for s in sc["UC-ORD-01"] if s.kind == "boundary"]
    assert {s.field: s.rows for s in b} == GOLDEN["boundaries"]["UC-ORD-01"]
    covered = [[s.id, t] for v in sc.values() for s in v for t in s.covered_by]
    assert covered == [[x[0], f"backend/src/test/java/com/acme/order/service/OrderServiceTest.java:{x[1]}"] for x in GOLDEN["covered"]]

def test_ui_only_permission():                                          # AC-78
    # button permission MANAGER (layer ui) on S#approve; endpoint handler without @PreAuthorize
    ...
    assert m.ui_only == [["MANAGER", "UC-ORD-01"]]

def test_no_auth_statement():
    assert build_matrix(u_no_auth, ucs_no_auth).statement == "No role restriction found in code"
~~~

(covered_by holds test fact keys, which are path:name.)

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_matrix.py -v -p no:cacheprovider
- [ ] **Step 3: Implement fn_matrix.py.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 22: Phrasing with step lock, slot check, templates, rule statements (FA-UC-06..08, FA-RUL-04)

difficulty: hard — validation of LLM output against the model is the core safety rule.
Checks covered: AC-75; H2 template share; FA-UC-08.

**Files:**
- Create: api/services/wiki/understanding/fn_phrase.py
- Modify: api/services/wiki/understanding/fake.py (add ECHO["uc.phrase"], ECHO["rule.phrase"])
- Test: tests/backend/understanding/test_und_fn_phrase.py

**Interfaces:**
- Consumes: Run, tok (Task 2); UseCase, Step, UCException (Task 20); Rule (Task 19); Brief; u.labels, top_business_label (Task 7); text_for_key.
- Produces:
  - TEMPLATES: dict[str, dict[str, str]] for en and vi (PC-25), keys and English text:
    actor_action "{actor} opens {screen} and chooses \"{label}\"." · validate_input "The system checks the entered data ({rules})." · check "The system checks that {subject} allows the action ({rule})." · read "The system reads {entity}." · calculate "The system calculates {target} ({rule})." · write "The system {op_verb} {entity}." (op_verb: create → "creates", update → "updates", delete → "deletes") · transition "{entity} changes from {from} to {to}." · notify "The system sends a notification by {channel}." · publish "The system publishes a message to {topic}." · call_external "The system calls {system}." · result "The system shows \"{message}\" and opens {screen}." · exc_guard "If the condition is not met, the system shows \"{outcome}\"." · exc_validation "If {field} is invalid, the system shows \"{outcome}\"." · exc_permission "If the user does not have the required role, the action is denied." · exc_error_handler "If the request fails, the system shows \"{outcome}\"." · rule_required "{label} is required." · rule_max_length "{label} must be at most {value} characters." · rule_min_length "{label} must be at least {value} characters." · rule_max "{label} must be at most {value}." · rule_min "{label} must be at least {value}." · rule_fallback "Condition: {condition}" · scenario templates ts_main "Perform the use case with valid data." / ts_exception "{condition_text}" / ts_boundary "Enter boundary values for {field}." / ts_role "A user with role {role} tries the action." / ts_state "{entity} is in state {state}."; the vi set translates each (actor_action "{actor} mở {screen} và chọn \"{label}\"." etc.; write all of them).
  - slot_text(uc, u) -> dict[str, dict[str, str]] — per step/exception id, the business wording of each slot: screens and fields by their top thing label, labels/messages as their text, entities by Brief business name, roles and states unchanged.
  - template_sentence(item: Step | UCException, slots: dict[str, str], language) -> str.
  - allowed_tokens(item, slots) -> dict[str, set[str]] — numbers (all integers in slot values), messages (slot message/outcome texts), states, roles.
  - slot_check(sentence: str, allowed: dict[str, set[str]], *, all_states: set[str], all_roles: set[str]) -> bool (FA-UC-08): every integer in the sentence is in numbers; every quoted text ("…", “…”, «…») is in messages; every token equal to a known state name is in states; every token equal to a known role is in roles.
  - class PhraseOut(BaseModel): title: str, goal: str, steps: list[IdText], exceptions: list[IdText] with IdText{id: str, text: str}.
  - build_phrase_prompt(uc, slots, digest, excerpts: dict[str, str], language) -> str — SYSTEM: "You write the business wording of one use case in {language}. One sentence per given step id and exception id, in the given order; do not add, remove or reorder ids; no code identifiers, file paths or framework names; keep numbers, quoted messages, states and roles exactly as given. JSON only: {\"title\": verb + object, \"goal\": one sentence, \"steps\": [{\"id\", \"text\"}], \"exceptions\": [{\"id\", \"text\"}]}." USER: <digest> + <use_case id kind actors trigger> + one line per step <step id="S1" type="check">slot=value; …</step> + exceptions <exception id="E1" kind="guard">…</exception> + <conditions> ±5 source lines per check/exception; the excerpts are dropped (largest first) until tok(prompt) ≤ 4000.
  - async def phrase_use_case(run, uc, u, brief, language) -> dict — call_json(step="uc.phrase", max_tokens=1000); step lock (FA-UC-07): ids of steps and exceptions must equal the model's ids in order → else one retry (second uc.phrase call) → else all template sentences (locked=False); each sentence failing slot_check → its template sentence; returns {"title", "goal", "steps": {id: text}, "exceptions": {id: text}, "templates_used": n, "retried": bool, "locked": bool}; title fallback = action label + entity business name; goal fallback = template of the result step.
  - async def phrase_rules(run, rules, u, language) -> None — validations of standard constraints get templates (label = top thing label of the target's field/column, else target); guards and calculations in batches of 20 per call_json(step="rule.phrase") with {"items": [{"id", "text"}]}; a missing or slot-failing sentence → rule_fallback.
  - ECHO: uc.phrase → title "Use case", goal "Goal of the use case.", every <step id=…> → "The system performs this step.", every <exception id=…> → "The request is rejected."; rule.phrase → every id "The condition must hold.".

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_step_lock_added_step_rejected_then_templates():          # AC-75
    added = {"title": "Approve order", "goal": "g", "steps": [{"id": f"S{i}", "text": "x"} for i in range(1, 8)],
             "exceptions": [{"id": f"E{i}", "text": "y"} for i in range(1, 5)]}           # S7 does not exist
    run = Run.create(FakeLLM({"uc.phrase": [json.dumps(added), json.dumps(added)]}))
    out = await phrase_use_case(run, uc_approve, u, u.brief, "en")
    assert not out["locked"] and out["retried"] and list(out["steps"]) == [s.id for s in uc_approve.steps]
    assert out["steps"]["S5"] == "The system sends a notification by email."
    assert sum(1 for s, _, _ in run.llm.calls if s == "uc.phrase") == 2

async def test_step_lock_reordered_rejected():
    ...

async def test_slot_check_replaces_sentence():                          # FA-UC-08
    good = {"title": "Create order", "goal": "g",
            "steps": [{"id": s.id, "text": "Fine."} for s in uc_create.steps],
            "exceptions": [{"id": e.id, "text": "Fine."} for e in uc_create.exceptions]}
    good["exceptions"][1]["text"] = "If the quantity is above 101, show \"Too many\"."
    out = await phrase_use_case(Run.create(FakeLLM({"uc.phrase": json.dumps(good)})), uc_create, u, u.brief, "en")
    assert out["locked"] and out["templates_used"] == 1
    assert out["exceptions"]["E2"] == 'If Số lượng is invalid, the system shows "Quantity must be at most 100; Quantity must be at least 1".'

def test_slot_check_rules():
    a = {"numbers": {"100"}, "messages": {"Insufficient stock for this order"}, "states": {"PENDING"}, "roles": {"MANAGER"}}
    kw = dict(all_states={"PENDING", "APPROVED"}, all_roles={"MANAGER", "SALES"})
    assert slot_check('Show "Insufficient stock for this order" when over 100.', a, **kw)
    assert not slot_check("Only SALES can do it.", a, **kw) and not slot_check("It becomes APPROVED.", a, **kw)

async def test_prompt_size_cap():                                        # H3
    run = Run.create(FakeLLM(echo=True))
    await phrase_use_case(run, uc_with_long_excerpts, u, u.brief, "en")
    assert run.meter.summary()["uc.phrase"]["max_in"] <= 4000

async def test_rule_statements():
    await phrase_rules(Run.create(FakeLLM(echo=True)), rules, u, "en")
    assert next(r for r in rules if r.id == "BR-ORD-02").statement == "Tên khách hàng is required."
    assert next(r for r in rules if r.id == "BR-ORD-05").statement == "The condition must hold."
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_phrase.py -v -p no:cacheprovider
- [ ] **Step 3: Implement fn_phrase.py and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

### Task 23: Functional pages, leak check, functional engine and task wiring (FA §5 at App. A scope)

difficulty: hard — page assembly, evidence rule, leak repair and task wiring.
Checks covered: AC-80; FA App. A "pages of documents 1, 3, 4, 6, 7, 9, 11 without RAG", "no page sentence without evidence"; H1–H3 inputs.

**Files:**
- Create: api/services/wiki/understanding/fn_pages.py, api/services/wiki/understanding/engine_functional.py
- Modify: api/services/wiki/understanding/run.py (functional branch), api/services/wiki/understanding/fake.py (add ECHO["fn.page"])
- Test: tests/backend/understanding/test_und_fn_pages.py, tests/backend/understanding/test_und_engine_functional.py

**Interfaces:**
- Consumes: Tasks 1–22; EngineResult, RepoUrlContext, post_process_wiki_content; validate.parse_citations/check (Task 17).
- Produces (fn_pages.py):
  - FN_SECTIONS = ["System", "Features", "Use Cases", "Business Rules", "Lifecycles", "Test Scenarios", "Open Questions"].
  - Page keys (FA-PRF-02): fn-overview, fn-feature--<cap id>, fn-uc--<uc id>, fn-rules--<cap id>, fn-lifecycle--<entity>, fn-tests--<cap id>, fn-open-questions.
  - @dataclass class FnPage: key: str; title: str; section: str; md: str; files: list[str]; importance: str; issues: list[str].
  - Notes (coverage, confidence) are written as >  blockquotes; Summary, Preconditions, Postconditions, Business Rules and actor lists are -  lists; every step, exception, list item and table row built by code carries the citations of its facts.
  - Evidence rule (PC-30): the LLM parts (overview narrative, feature description, one paragraph per lifecycle state) get numbered records [E1] … and must end every sentence with refs; code maps each ref to the record's evidence labels and writes them as [path:a-b](); sentences without a valid ref are removed and counted (removed_sentences). Code-built rows, steps and statements carry the labels of their facts.
  - LLM_PAGE_PROMPT = "SYSTEM You write {what} for business readers in {language}. Use only the numbered records. End every sentence with at least one reference like [E1]. No code identifiers, file paths or framework names.\nUSER <digest>{digest}</digest>\n<records>\n{records}\n</records>"; one run.call(step="fn.page") per LLM part.
  - Builders (each returns FnPage; outlines from FA-PRF-04; "screen" becomes "interface" when the repo has no ui.screen, FA-PRF-07):
    - overview_page(...) — "## Purpose and Scope" (LLM narrative from digest + capability records), "## Features" (table capability → description, linked to its feature page), "## Roles and Permissions" (PC-24: matrix table roles × use cases, allowed / UI only, or the FA-PRM-02 statement), "## Traceability".
    - feature_page(cap, ...) — What it is for (LLM) · Who uses it (actors) · Use Cases (table: id, title, actors; query use cases always here; concise: each command use case as an H3 section with the use case body) · Screens (table: screen label, route) · Data (entities with business names) · Rules (link to the catalogue) · Open Questions (when any) · Traceability.
    - use_case_page(uc, phrase, ...) — comprehensive only (≤ settings.max_use_case_pages, the rest stay sections of their feature page): Summary (id, goal, actors, trigger, confidence; a confidence note on top when inferred) · Preconditions · Main Flow (numbered steps with the locked sentences) · Alternative and Exception Flows · Postconditions · Business Rules (ids + statements) · Screens · Test Scenarios (links to fn-tests--<cap id>) · Open Questions (when any) · Traceability (table item → code location with citations; identifiers allowed only here).
    - rules_page(cap, rules) — table | Id | Statement | Class | Enforced at | Flag | (Inconsistency flag) + Traceability.
    - lifecycle_page(sm, ...) — Purpose and Scope · States (LLM paragraph per state) · Diagram (render_state_diagram) · No transition found in code (when no_incoming) · Traceability.
    - tests_page(cap, scenarios) — note "Coverage is estimated from test names." + one table per use case | Id | Scenario | Expected | Coverage | (coverage likely covered by <test name> / no matching test found) + boundary tables.
    - open_questions_page(unknowns) — table | Id | Kind | Subject | Question | Status | for Brief and functional unknowns.
  - find_leaks(md: str, u, snap) -> list[str] (FA-PRF-06): outside the ## Traceability section and outside code spans, in order of appearance, tokens matching [A-Za-z_][\w.]*[\w] that are written as identifiers (contain _, ., or a lower-to-upper case change) and whose ident_words equal the ident_words (≥ 2 words) of a function name, a function qualified name, a class name or a data.entity name; plus any token equal to a snapshot path.
  - async fix_leaks(run, page: FnPage, u, snap) -> FnPage — sentences with leaks → one step="repair" call for their section ("Rewrite without code identifiers: …"); leaks still present → each token replaced by its top business label (top_business_label(u.labels[id]), else the identifier words joined by spaces); Traceability unchanged.
  - render_citations(md: str, url_ctx) -> str — after validation, [path:a-b]() in functional pages becomes [evidence](<generate_file_url(...)>) (PC-24).
- Produces (engine_functional.py):
  - async def generate_functional(run, root, *, depth, repo_name, url_ctx, filters=None, readme=True, on_stage=None, on_page=None) -> EngineResult — understand → merge_rules → build_use_cases → build_state_machines + label_transitions → build_matrix → build_scenarios + mark_coverage → phrase_rules → phrase_use_case per command use case (parallel) → pages → fix_leaks → citation check (invalid citations removed with validate.check against the snapshot and the page's evidence labels) → render_citations → WikiPages; structure always has sections (FN_SECTIONS order, section-<i>), pages numbered in section order; at most settings.functional_max_pages (drop use case pages with the fewest steps first, they stay sections); report = {"engine": "functional", "depth", "pages", "use_cases", "templates_used", "steps_total", "removed_sentences", "leaks_fixed", "leaks_replaced", "unknowns": {kind: {"open", "resolved", "report_only"}}, "meter", "totals", "stats"}; functional_model = {"use_cases": [...], "rules": [...], "state_machines": [...], "permission_matrix": {...}, "scenarios": {...}, "unknowns": [...]} (all model_dump(by_alias=True)).
- run.py functional branch: status UNDERSTANDING → DETERMINING_STRUCTURE (after understand, via on_stage) → GENERATING → save with wiki_type="functional", engine="functional", brief, functional_model, run_report.
- ECHO["fn.page"] → one sentence per [E<n>] record: "Record {n} is part of the system [E{n}].", at most 5.

- [ ] **Step 1: Write the failing tests**

~~~python
# test_und_fn_pages.py
async def test_leak_repaired_or_replaced():                              # AC-80
    page = FnPage(key="fn-uc--UC-ORD-02", title="t", section="Use Cases", importance="high", files=[], issues=[],
                  md="## Main Flow\n\nThe system calls OrderService.approve to finish [x.java:1-2]().\n\n"
                     "## Traceability\n\n| Item | Code |\n|---|---|\n| S2 | OrderService.approve [x.java:1-2]() |\n")
    run = Run.create(FakeLLM({"repair": "## Main Flow\n\nThe system still calls OrderService.approve.\n"}))
    out = await fix_leaks(run, page, u, snap)
    body, trace = out.md.split("## Traceability")
    assert "OrderService.approve" not in body and "Duyệt đơn" in body and "OrderService.approve" in trace

def test_find_leaks():
    assert find_leaks("Use x.y and order_service and OrderService.approve here.", u, snap) == ["order_service", "OrderService.approve"]

# test_und_engine_functional.py
async def test_functional_on_fixture():                                  # FA App. A e2e (fake LLM)
    run = Run.create(fixture_fake(), Settings(language="vi"))
    res = await generate_functional(run, FIXTURE_ROOT, depth="comprehensive", repo_name="order_app",
                                    url_ctx=RepoUrlContext(type="local", repo_url=FIXTURE_ROOT, default_branch="main"))
    keys = set(res.pages)
    cap = GOLDEN["capabilities"][0]["id"]
    assert {"fn-overview", f"fn-feature--{cap}", "fn-uc--UC-ORD-01", "fn-uc--UC-ORD-02", f"fn-rules--{cap}",
            "fn-lifecycle--Order", f"fn-tests--{cap}", "fn-open-questions"} == keys
    uc2 = res.pages["fn-uc--UC-ORD-02"].content
    assert "## Main Flow" in uc2 and "## Traceability" in uc2 and "OrderService.approve" not in uc2.split("## Traceability")[0]
    assert "Inconsistency" in res.pages[f"fn-rules--{cap}"].content
    assert "stateDiagram-v2" in res.pages["fn-lifecycle--Order"].content
    assert "Coverage is estimated from test names." in res.pages[f"fn-tests--{cap}"].content
    for p in res.pages.values():                                          # no page sentence without evidence
        for para in body_paragraphs(p.content):                           # helper: paragraphs outside tables/code/headings/Traceability
            assert "[evidence](" in para or para.startswith(("|", ">", "-")), (p.id, para)
    assert res.report["meter"]["uc.phrase"]["max_in"] <= 4000 and res.report["meter"]["extract"]["max_in"] <= 8000

async def test_functional_concise_has_no_use_case_pages():
    ...
    assert not [k for k in res.pages if k.startswith("fn-uc--")]
    assert "### " in res.pages[f"fn-feature--{cap}"].content

async def test_run_task_functional(monkeypatch):
    # like test_run_task_saves_cache, with wiki_type="functional"
    ...
    assert c.wiki_type == "functional" and c.functional_model["use_cases"][0]["id"] == "UC-ORD-01"
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_pages.py tests/backend/understanding/test_und_engine_functional.py -v -p no:cacheprovider
- [ ] **Step 3: Implement** fn_pages.py, engine_functional.py, the functional branch of run.py and the ECHO entry.
- [ ] **Step 4: Run to verify pass**, then the **regression** command.
- [ ] **Step 5: Run the full new suite.**

---

### Task 24: Frontend — pass wiki_type and engine from the page URL

difficulty: normal — two small edits and one helper.
Checks covered: GA/FA App. A "existing frontend renders the pages unchanged"; selection of the new variants (PC-27).

**Files:**
- Modify: src/utils/wikiTask.ts, src/app/[owner]/[repo]/page.tsx
- Test: tests/frontend/wikiVariant.test.mjs

**Interfaces:**
- Consumes: WikiTaskSubmitRequest, submitWikiTask (existing), useSearchParams() (searchParams at line ~105 of page.tsx).
- Produces (wikiTask.ts):
  - TaskStatusValue gains | 'understanding'.
  - WikiTaskSubmitRequest gains wiki_type?: 'comprehensive' | 'concise' | 'functional'; and engine?: 'v1' | 'v2';.
  - export function wikiVariantFromParams(params: { get(name: string): string | null }): { wiki_type?: 'comprehensive' | 'concise' | 'functional'; engine?: 'v1' | 'v2' } — returns only recognised values; anything else is left out.
- page.tsx: const wikiVariant = useMemo(() => wikiVariantFromParams(searchParams), [searchParams]); next to the existing searchParams; ...wikiVariant, added at the end of the object passed to submitWikiTask({...}) (around line 484); if that code sits in a useCallback/useEffect with a dependency array, add wikiVariant to it; messageForStatus gets case 'understanding': return 'Understanding repository...'; before default. Nothing else changes (the existing comprehensive flag, cache keys and modals stay as they are).

- [ ] **Step 1: Write the failing test**

~~~js
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { wikiVariantFromParams } from '@src/utils/wikiTask.ts';

const p = (q) => new URLSearchParams(q);

test('reads known values', () => {
  assert.deepEqual(wikiVariantFromParams(p('wiki_type=functional&engine=v2')), { wiki_type: 'functional', engine: 'v2' });
});
test('drops unknown values', () => {
  assert.deepEqual(wikiVariantFromParams(p('wiki_type=other&engine=v9')), {});
  assert.deepEqual(wikiVariantFromParams(p('')), {});
});
~~~

- [ ] **Step 2: Run it** — node --test tests/frontend/wikiVariant.test.mjs. Expected: FAIL (export missing).
- [ ] **Step 3: Implement** the helper and the two page.tsx edits.
- [ ] **Step 4: Run** node --test "tests/frontend/*.test.mjs". Expected: PASS. (node_modules is absent in this clone, so npm run lint/tsc cannot run; if node_modules exists, also run npx tsc --noEmit -p . and report its result.)
- [ ] **Step 5: Run the full new suite** (backend) and the regression command.

---

### Task 25: Evaluation runner — both engines on the fixture and on deepwiki-open

difficulty: hard — orchestrates real runs, v1 instrumentation and metrics.
Checks covered: G1–G4, H1–H3; GA/FA App. A end-to-end runs; Review Focus 9.

**Files:**
- Create: api/services/wiki/understanding/evaluate.py
- Test: tests/backend/understanding/test_und_evaluate.py

**Interfaces:**
- Consumes: generate_v2 (Task 18), generate_functional (Task 23), GeneratorLLM, Run, Settings, tok; parse_citations, check (Task 17); read_repo_files; for v1: api.services.wiki.tasks.generate_repo_wiki, WikiTask, WikiTaskRequest, and the module attributes api.services.wiki.tasks._save and api.services.research.prompt_builder (patched for the run, restored after); api.utils.deepwiki_root.
- Produces:
  - CLI: .venv/Scripts/python -m api.services.wiki.understanding.evaluate [--targets fixture,self] [--engines v1,v2,functional] [--provider P] [--model M] [--context-window N] [--language en] [--out DIR].
  - async def main(argv: list[str] | None = None, *, llm_factory: Callable[[], LLM] | None = None) -> int and if __name__ == "__main__": sys.exit(asyncio.run(main())).
  - Preflight: Run.call("Reply with the word OK.", step="preflight") with a 60 s asyncio.wait_for; exception, timeout or empty answer → print exactly model not reachable (plus the exception class name, never config values) to stderr and return 2. --context-window below 16384 → print context_too_small and return 2.
  - Targets: fixture = tests/fixtures/order_app (golden available); self = the clone root with excluded_dirs adding fixtures.
  - Runs per target: v1 (local WikiTaskRequest(type="local", repo_url=<abs path>, owner="eval", repo=<name>, comprehensive=True, language); _save patched to capture pages; prompt_builder wrapped to record tok(prompt) per call and the output via the returned text of research_chat; failures recorded as {"error": "<class>: <message>"} and the evaluation continues), v2 concise, v2 comprehensive, v2 comprehensive with Settings.with_budget("writer", 10000) (G3), v2 comprehensive with readme=False (G1), functional comprehensive. Each run uses a fresh Run (so meters are per run) and default_branch="main".
  - Metrics (report.json, per target and run):
    - G1: components_covered = share of components that are a page scope or a node of the Architecture component diagram; endpoint_groups_covered = share of endpoint groups (first two path segments of contract.http.provides keys) named in some page's facts or content; for the README-less run too;
    - G2: v2 citations_raw and citations_final (valid/total, grounded/total); v1 valid/total of parse_citations over its pages against the snapshot (grounded is not defined for v1);
    - G3: largest prompt per step (meter.summary()[step]["max_in"]) and pages completed vs planned in the 10K run;
    - G4: per depth: page count, section count, component page count, H2 per page (max), diagrams per page (max);
    - H1 (fixture only): capability precision/recall against GOLDEN["capabilities"] matched by primary entity; removed_sentences;
    - H2 (fixture only): step accuracy = share of golden steps (type + listed slots, in order) found in the model; exception accuracy likewise; templates_used / (steps + exceptions);
    - H3: largest prompt and output per step; calls per file (extract calls / extracted files) and per use case (uc.phrase calls / use cases);
    - token/call totals per run (meter.totals()), wall time.
  - Output: --out default os.path.join(deepwiki_root(), "wikicache", "experiment", time.strftime("%Y%m%d-%H%M%S")) (PC-28); writes report.json, report.md (one table per target with the engines side by side, then G1–G4 and H1–H3), and one <target>_<run>.json WikiCacheData dump per run (repo token None); prints the output directory.

- [ ] **Step 1: Write the failing tests**

~~~python
async def test_eval_model_not_reachable(capsys, tmp_path):              # Review Focus 9
    class Down:
        async def __call__(self, prompt, *, step, temperature=None, max_tokens=None):
            raise ConnectionError("refused")
    code = await main(["--targets", "fixture", "--engines", "v2", "--out", str(tmp_path)], llm_factory=Down)
    assert code == 2 and "model not reachable" in capsys.readouterr().err

async def test_eval_fixture_with_fake(tmp_path):
    code = await main(["--targets", "fixture", "--engines", "v2,functional", "--language", "vi", "--out", str(tmp_path)],
                      llm_factory=fixture_fake)
    rep = json.loads((tmp_path / "report.json").read_text(encoding="utf-8"))
    fx = rep["fixture"]
    assert code == 0 and set(fx) >= {"v2_concise", "v2_comprehensive", "v2_g3", "v2_no_readme", "functional"}
    assert fx["functional"]["H1"]["recall"] == fx["functional"]["H1"]["precision"] == 1.0
    assert fx["functional"]["H2"]["step_accuracy"] == 1.0 and fx["functional"]["H2"]["exception_accuracy"] == 1.0
    assert fx["v2_comprehensive"]["G1"]["components_covered"] == 1.0
    assert fx["v2_g3"]["G3"]["pages_completed"] == fx["v2_g3"]["G3"]["pages_planned"]
    assert (tmp_path / "report.md").exists() and (tmp_path / "fixture_functional.json").exists()

async def test_eval_context_too_small(capsys, tmp_path):
    assert await main(["--context-window", "8192", "--out", str(tmp_path)], llm_factory=fixture_fake) == 2
~~~

- [ ] **Step 2: Run to verify failure.** .venv/Scripts/python -m pytest tests/backend/understanding/test_und_evaluate.py -v -p no:cacheprovider
- [ ] **Step 3: Implement evaluate.py.** Never print request tokens, .env values or generator config values.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite**, then the regression command, then node --test "tests/frontend/*.test.mjs".

**How to run the real experiment (after all tasks):** from the clone root, with the provider configured as deepwiki-open already uses it: .venv/Scripts/python -m api.services.wiki.understanding.evaluate --targets fixture,self --engines v1,v2,functional --language en. It prints the output directory; read report.md. With no reachable model it prints model not reachable and exits 2; the unit tests do not need a model. The v1 run needs deepwiki-open's embedder (it builds the RAG index); if that fails, the report shows the v1 error and the other runs still complete.

---

## Open issues for the algorithm author — answered

Answered by the algorithm author in FA v1.1 and GA v1.1 (2026-12-09). Tasks follow the specs and the PC list above.

| # | Issue | Answer |
|---|---|---|
| 1 | FA-TST-02 measure | Overlap coefficient ≥ 0.5 on stemmed words minus stop words; each test marks only its best scenario; a negative-word test never marks the main scenario (FA-TST-02 v1.1, PC-23, Task 21) |
| 2 | Status guards | No step: precondition + exception (FA-UC-04 row 3 v1.1, PC-20) |
| 3 | Events on one line | Ordered by step type number; facts before calls of the same line (FA-UC-04 v1.1, PC-20) |
| 4 | Label top 3 | Ranked by tier (user-visible wording first), then score, then text; the identifier label takes no place (FA-LBL-05 v1.1, Task 7 rule 6) |
| 5 | A9 citations | Invalid and ungrounded citations are both removed and counted (GA §10 v1.1, PC-18) |
| 6 | Glossary slot | Counted in the budget, dropped after A4 (GA App. A v1.1, PC-15) |
| 7 | Permission matrix | Section of System Overview in the experiment (FA App. A rule 3, PC-24) |
| 8 | Confidence of grounded facts | exact in the experiment; H1 read with that caveat (FA App. A rule 1, PC-4) |
| 9 | Small files | Every code file with ≥ 3 non-blank lines gets the extraction call (FA App. A rule 2, PC-2, Task 4) |
| 10 | Query use case ids | Commands first by handler name, then queries by screen key (FA-UC-02 v1.1, PC-21) |
| 11 | Rule numbering | Class, source kind, merge key; plain guards are class validation (FA-RUL-03, 05 v1.1, PC-22) |
| 12 | Validations "in reach" | Validations whose target is an input of the use case (FA-UC-05 v1.1, PC-21) |
| 13 | Cache key | Accepted for the experiment (FA App. A rule 4, PC-26); the product keys its store by run and profile |
