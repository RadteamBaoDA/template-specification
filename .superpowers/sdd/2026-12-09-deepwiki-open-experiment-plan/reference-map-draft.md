## Appendix B. Implementation reference: experiment fork (file map)

This appendix tells the builder which file of the experiment fork to take for each part of this spec, how much of it, and what is missing. It is a reference, not a requirement: the spec and its companions win on conflict. Paths are relative to the fork root.

### B.1 Pin and status

- Repository: https://github.com/RadteamBaoDA/deepwiki-open, branch `code-wiki-experiment`, commit `65e84e0`. Base: upstream deepwiki-open `327da97` (Appendix A). Changed files: `git diff --name-status 327da97 65e84e0 -- api src tests`.
- What it is: an experiment engine inside deepwiki-open. Engine v2 builds the developer wiki (GA A1–A10); the functional track builds the System Brief and the functional wiki (FA §1–§5). Both run as a deepwiki-open wiki task (`engine: v2`, `wiki_type: functional`) and share one stage-1 understanding.
- Tests: 81 test files (79 under `tests/backend/understanding`, 1 under `tests/backend/services`, 1 under `tests/frontend`), a fake-LLM fixture helper and a Spring + Angular fixture app. Last suite result: 1324 passed.
- Audits: 15 audit rounds of live runs on a web application, with one small model for every call and an 8,000-token prompt cap (GA Appendix A, FA Appendix A).
- What it is not: no PostgreSQL, OpenSearch or S3 persistence (§19); it writes deepwiki-open's JSON file cache (`wikicache/`). One LLM provider path (deepwiki-open's `ChatStreamer`, one provider and model per task). No authentication, tenancy, settings API, job queue, skill packs, graph import or redaction.
- Language coverage: the route parsers know Spring, FastAPI, Angular and Next.js; the reachability analyses (`reach`, `catches`, `fresh`, `provenance`, `lifecycle`, `origins`) read Python only (stdlib `ast`). Other languages get the LLM-extracted facts and the neutral fallbacks.
- `ponytail:` comments in 21 modules name a known ceiling of a simplification (for example "indentation only", "Python only"). The builder SHOULD read them before taking a module.

### B.2 Pipeline map

| Spec stage | Entry function(s) | File(s) |
|---|---|---|
| S0 Admit (§12) | none | not in the fork (B.4) |
| S1 Import (§5.2) | none: the call graph is built in-process from extracted functions and parsed imports | `graph.py`, `imports.py` |
| S2 Detect (§7.2) | none: framework route parsers are hard-coded | `parsers.py` |
| S3 Facts, S3b Signals (FA §1) | `run_parsers`, `sniff_writes`, `sniff_permissions`, `sniff_enums`, `sniff_assigns`, `sniff_guards`, `resolve_message_constants`, `sniff_navigation`, `sniff_controls`; `extract_all` (LLM, quote-grounded facts); `repair_function_ranges`; `unique_fact_keys` | `parsers.py`, `extract.py`, `ranges.py`, `understand.py` |
| S4 Link (single repo) | `resolve_calls`, `link_http`, `complete_provider_paths`, `bind_templates`, `compute_type_uses`, `resolve_test_targets`, `fan_in`, `find_entries`, `build_components` | `graph.py` |
| S4b Labels (FA §2) | `compute_labels` | `labels.py` |
| S5 Summaries: A1 file summaries | `extract_all` (the file summary comes with the extraction call) | `extract.py` |
| S5: A2 roll-up | `summarize_components`, `summarize_repo` | `rollup.py` |
| S5b System Brief (FA §3) | `build_skeleton`; `build_brief` (naming, verification, unknowns, self-resolution, digest) | `brief.py`, `brief_naming.py` |
| Stage-1 orchestration | `understand` | `understand.py` |
| S6 Plan: A3 frame, A4 rank and budget | `build_frame`, `rank_components`, `budget` | `frame.py` |
| S6: A5 planner | `plan_wiki` (`pass_a`, `pass_b`, `post`, `fallback`) | `planner.py` |
| S7 Assemble: A6 | `assemble`, `render` | `context.py` |
| S8 Write: A7 | `write_page`, `write_section`, `finish_answer` | `writer.py` |
| A8 generated parts | `render_parts`, `insert` | `generated.py` |
| S9 Validate: A9, checks 1–40 | `validate_page` (calls the checks of `page_checks.py`, then one repair round) | `validate.py`, `page_checks.py` |
| Developer wiki engine | `generate_v2` | `engine_v2.py` |
| S5c Functional model (FA §4.1–§4.6) | `merge_rules`, `build_use_cases`, `build_state_machines`, `label_transitions`, `build_matrix`, `build_scenarios`, `mark_coverage`, `phrase_rules`, `phrase_use_case` | `fn_rules.py`, `fn_usecases.py`, `fn_matrix.py`, `fn_phrase.py` (+ analyses in B.3.3) |
| FA §4.7 diagrams, §4.2 mock screens | `use_case_flow`, `feature_map`, `screen_navigation`, `data_model`, `system_overview`, `render_state_diagram`; `render_mock`, `mock_table` | `fn_diagrams.py`, `fn_rules.py`, `fn_mock.py` |
| FA §5 profile functional@1 | `PageBuilder.shells`, `fix_leaks`, `check_citations`, `render_citations` | `fn_pages.py` |
| Functional engine | `generate_functional` | `engine_functional.py` |
| S9b, S11 Evaluate (§14) | none | not in the fork (B.4) |
| S10 Publish: A10 | `run_understanding_task` → `save_wiki_cache` (file cache); `merge_functional` (one tree, FA-PRF-10); citation links by upstream `post_process_wiki_content` | `run.py`, `api/services/wiki/io.py` |
| Task entry | `generate_repo_wiki` routes `engine: v2` and `wiki_type: functional` to `run_understanding_task` | `api/services/wiki/tasks.py` |

### B.3 File table

`Take`: **as is** = take the logic unchanged, rewire imports only; **adapt** = take the logic, change the named part; **skip** = do not take. Every module of `api/services/wiki/understanding/` (package below, written `und/`) appears once. "fw" in the Tests column = `tests/backend/understanding/test_und_fixwave_<name>.py`; other test names drop the `tests/backend/understanding/test_und_` prefix.

The common adaptation for every `und/` module: the `Understanding` and `Snapshot` records live in memory and in the file cache; the module MUST read and write the §19 tables instead (facts, components, summaries, wiki pages) through the builder's storage layer. This is not repeated per row.

#### B.3.1 Shared core

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/__init__.py` | empty package marker | – | skip (empty) | – |
| `und/model.py` | Pydantic records of all stages: `Fact`, `Function`, `Edge`, `Component`, `Entry`, `Label`, `FileSummary`, `RepoSummary`, `Brief` and its items, `Understanding` | FR-FACT-01; GA §1 records; FA §3.1 Brief record | adapt: `Understanding` is one in-memory object; split it into the §19 rows (fact, component, summary, brief) and add `run_id`, `repo_id`, `pack`, `confidence` | used by almost every test |
| `und/llm.py` | the single LLM seam: step → role map, `Settings` (budgets from `context_window`, minimum 16K, prompt cap), `Meter`, `Run.call`/`call_json` (retries, schema repair, JSON salvage), `GeneratorLLM` | FR-LLM-02; FR-LLM-03 (budgets from `context_window`); FR-LLM-08 (16K minimum); FR-GEN-70 (stateless calls); §16.4 "Llm object"; GA notation `call(role, …)`, B(role), out(role) | adapt: replace `GeneratorLLM` (deepwiki-open `ChatStreamer`, one provider) with the LiteLLM client and model per role of §16.5; replace `Settings.from_env` (`DEEPWIKI_UND_*`) with the settings model; add the judge and embed roles | `llm` |
| `und/files.py` | repo reader with deepwiki-open's filters, file kinds, test paths, component id (`component_of`) and display directory (`component_dir`), scope hints for partial runs | FR-IN-03; FR-FACT-20 (components); GA §9 component display path; GA check 27 (scope hint, D-41) | adapt: read through the Source adapter (§5.1) and the redacted copy (FR-IN-01), not the local clone; keep `component_of` unchanged (the functional wiki depends on it) | `files` |
| `und/textutil.py` | words, names, stems, Jaccard, BM25, condition words, `ai_unsupported` | helpers; FA-RUL-29 (unsupported AI claim) | as is | `textutil` |
| `und/imports.py` | import tables and module resolution, regex based | FA-SIG-05 (calls through imports); GA checks 2, 17 (import backing) | adapt: the Graph adapter (§5.2) gives import edges; keep this as the fallback for a graph without them (FR-IN-11) | fw `k` |
| `und/parsers.py` | code parsers: i18n catalogues, test names, Spring/FastAPI/Angular/Next routes, doc headings; sniffers for writes, permissions, enums, state assignments, guards, message constants, navigation, form controls | §6.2–§6.4; FA §1 FA-SIG-03, -04, -07, -08, -09, -10, -11, -12, -13; FA-LBL-06 | adapt: move each parser into the skill pack that owns its framework (§7, companion SP); the fork hard-codes them | `parsers`, fw `g`, `k`, `m`, `n`, `o`, `s`, `t`, `x2`, `x4` |
| `und/extract.py` | one LLM call per file (or chunk): quote-grounded facts, functions, file summary; chunking; truncated-answer salvage; extraction cache keyed by prompt version, model, path, sha256 | A1 (FR-GEN-10..15); FR-GEN-72 (split rules, file chunking); FR-LLM-02 | adapt: the spec makes facts by code (§6, S3 has no LLM) and summaries with the summarizer (A1). Split the call: keep the summary part as A1; keep the fact part only as an optional, quote-grounded supplement for languages without a pack (author's call); move the cache to the §19 `summary` table key | `extract`, fw `a2`, `c`, `y`, `y4` |
| `und/ranges.py` | extends function ranges cut at a chunk boundary and adds the calls found in the added lines | FR-IN-11 (derived ranges) | adapt: needed only when ranges come from chunked LLM extraction; with graph ranges it becomes the fallback | fw `o` |
| `und/graph.py` | template binding, call resolution through imports, HTTP links (FE→BE), fan-in, entries, reach, components and component edges, test targets | §6.3 FR-FACT-20; §6.5 FE→BE link within one repo; FR-FACT-12 (fan-in); FA-SIG-05, -06 | adapt: import the graph of §5.2 instead of building it; keep `link_http`, `find_entries`, `build_components`, `compute_type_uses` on top of it; cross-repo links (FR-FACT-40..42) are not here | `graph`, fw `b2`, `d`, `j`, `k`, `l`, `m`, `q1`, `w`, `x1`–`x3` |
| `und/understand.py` | stage-1 orchestrator: files → parsers → extraction → ranges → sniffers → graph → components → roll-up → labels → Brief; stats | §9.1 S3, S3b, S4, S4b, S5, S5b | adapt: becomes the job chain repo.facts → run.link → repo.summarize → repo.rollup → repo.brief (§12, FA §7 Jobs); one function call today | `understand`, `fixture`, fw `a`, `g`, `x10b`, `z1`, `z2` |
| `und/fake.py` | deterministic fake LLM | §16.4 ("tests use a fake") | skip as module code; take into the test tree (B.5) | used by about 30 test files |
| `und/labels.py` | business labels moved along the graph with per-hop weights; screen names; label lookup by key | FA §2, FA-LBL-01..08; S4b | as is | `labels`, fw `g`, `l`, `o` |
| `und/brief.py` | System Brief skeleton by code: actors, capabilities (stable ids and codes), entities, external systems, key flows, deployment units, stack, glossary candidates | FA §3.2, FA-BRF-01..07 | as is (stack and deployment units SHOULD come from the preset once packs exist) | `brief` |
| `und/brief_naming.py` | Brief naming by votes and consensus, claim verification, unknowns, self-resolution, glossary, purpose, digest | FA §3.3–§3.6, §3.8: FA-BRF-10..15, -20..24, -30..33, -50; AC-71..AC-73 | adapt: unknowns and answers MUST go to `brief_question` and the exception queue API (FA §7); stability across runs by previous-run matching (FA-BRF-40, `brief_alias`) is not here | `brief_naming`, fw `a`, `a2`, `c`, `x12` |

Both engines use `labels.py`, `brief.py` and `brief_naming.py`: the Brief digest goes into every planner and writer prompt of engine v2 (§9.1 S5b).

#### B.3.2 Developer wiki engine v2

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/rollup.py` | reduce file summaries into component and repository summaries (merge by code, pack, reduce) | A2; §9.2 FR-GEN-10..15 | as is | `rollup`, fw `c`, `q2`, `z1`, `z3` |
| `und/frame.py` | frame of page slots (core pages, one page per ranked component, grouped "other" pages), component ranking, page budget by depth | A3, A4; §9.3 FR-GEN-20..24; AC-19 | adapt: core page lists are hard-coded per depth (`CORE`); they MUST come from the profile engine (§8, FR-PROF); the Glossary slot is dropped from the frame (FR-GEN-55 missing, B.4) | `frame`, fw `a`, `a2`, `c`, `r`, `y`, `y2`–`y5`, `y12`, `y13` |
| `und/planner.py` | planner pass A (structure) and pass B (file selection) as LLM calls; post-processing; code fallback; page cap | A5 (GA §6.1–§6.3); FR-GEN-25..29; AC-13 | adapt: the page cap uses `Settings.max_pages` = 80, the spec default is 120 (§16.5); profile-required pages come from `frame.py`, not from a profile | `planner`, fw `c`, `y`, `y13` |
| `und/context.py` | deterministic context of one page: seven blocks with token caps, roll-over to block 4 (symbol bodies), body trimming, allowed citation labels | A6; §9.4 FR-GEN-30..35; FR-GEN-75 | as is | `context`, fw `c`, `r`, `y`, `y2`–`y5`, `y7`–`y10`, `y12` |
| `und/writer.py` | page mode or section mode (one call per H2, then a purpose call); fence strip, empty and repetition guards, one continuation call, tail cut to the last complete unit (`finish_answer`); `fact_shower` shows real names only | A7 (GA §8 rules 1–3); §9.5 FR-GEN-40..44, FR-GEN-71, -73; §9.8 FR-GEN-74, -76; GA check 5 (real names in the prompt) | adapt: add GA §8 rule 4 (D-42 code-first sections) and Z5 item 7 (tail-cut stub); both are missing (B.4) | `writer`, fw `c`, `y`, `y4`, `y5`, `y8` |
| `und/generated.py` | A8 parts: `component_diagram` (edges backed by an import or a resolved call), `endpoint_table`, `insert` at `<!-- gen:id -->` markers or at the end of the assigned section | A8; FR-GEN-50 (HTTP endpoints only), FR-GEN-51; AC-14 | adapt: `endpoint_table` is repo-wide with columns Method, Path, Handler, Source; D-42 asks for one table per component with guard ids. Add the missing parts of B.4 (`function_table`, `guard_table`, catalog tables, service map, flow, ER, glossary) | `generated`, fw `r`, `y12` |
| `und/engine_v2.py` | developer wiki engine: understand → frame → plan → per page (context, write, generated parts, validate, post-process); code-built index pages; v1 error placeholder on a failed page; run report (`removed_units`, `rewritten_units`, `pre_check_pages`, `truncated_tails`, meter, stats) | §9.1 S6–S9; FR-GEN-41; GA check 21; §12 (one page never stops the wiki) | adapt: one `asyncio.gather` today; it MUST become per-page jobs on the queue (§12) and write pages to `wiki_page` (FR-PUB-01) instead of returning them | `engine_v2`, fw `a`, `y2`–`y5`, `y10`, `z3` |

#### B.3.3 Functional wiki

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/fn_usecases.py` | use cases from entries: candidates, ids, steps from a fixed grammar, exceptions, postconditions, screen graph and navigation paths, client-call variants | FA §4.1: FA-UC-01..05, -09..18, -27..32; AC-74, AC-81, AC-87..AC-90, AC-99, AC-116..AC-120 | as is | `fn_usecases`, many fw (`b2`…`x8`) |
| `und/actors.py` | actor of a use case from the handler chain (access guard, browser check, no screen, UI only) | FA-UC-20, FA-UC-23, FA-UC-39 (neutral actor); AC-97, AC-105 | as is | fw `q1`, `s`, `x12` |
| `und/branches.py` | condition of the branch a guard sits in, read by indentation; values sent at call sites | FA-UC-19 (branch qualifier); AC-96 | as is (Python and formatted TS/JS only, see its `ponytail:` note) | fw `o`, `p` |
| `und/guards.py` | direction of a guard (reject / hold / neutral) from its source lines | FA-RUL-11, FA-UC-26; AC-98 | as is | fw `p`, `x11` |
| `und/reach.py` | which guards, steps and effects a use case can reach, from the arguments on its walk; size and uniqueness bounds (`Shape`); dead facts | FA-UC-22, FA-UC-34, FA-UC-37; AC-101..AC-104, AC-121 | as is (Python only) | fw `q1`, `w`, `x1`–`x3`, `x6`–`x9` |
| `und/fresh.py` | fresh identity: an id generated in this call never equals a stored value (methods attached to `Reach`) | FA-UC-33; AC-125 | as is | fw `x3` (through `Reach`) |
| `und/provenance.py` | size bound of a stored value from all its write sites; repository classes a route builds (methods attached to `Reach`) | FA-SIG-16, FA-UC-37; FA-SIG-15 **(unverified)** | as is | fw `x3` (through `Reach`) |
| `und/catches.py` | what a rejection becomes between its guard and the entry: swallowed, or remapped to an HTTP status and message | FA-UC-15, FA-UC-25, FA-UC-30, FA-UC-35; AC-89, AC-108, AC-128 | as is (Python only) | fw `x3` |
| `und/ui_errors.py` | text a person sees for a rejection, found in client code and resolved through the catalogue; enable conditions of controls | FA-UC-24, FA-UC-36; FA-SCR-07, FA-SIG-14; AC-106, AC-107, AC-123, AC-126 | as is | fw `q1`, `s`, `x1`, `x2`, `x4`, `x5`, `x7` |
| `und/origins.py` | from-states of a state assignment by dominance in the same function; guard operands and missing parts | FA-SIG-02, FA-STM-09; FA-RUL-17, FA-RUL-28 **(unverified)** | as is | fw `x2`, `x6`–`x9` |
| `und/lifecycle.py` | states and order of a lifecycle field from the code that uses it | FA-STM-08; AC-93, AC-131 | as is (Python only) | fw `x5` |
| `und/fn_rules.py` | business rule merge, rule classes and capabilities; entity state machines, state-dependent rules, state diagram | FA §4.3: FA-RUL-01..03, -05..07, -10, -15, -16, -25; FA §4.4: FA-STM-01..07, -10; FA-DGM-07; AC-76, AC-77, AC-122, AC-127, AC-151, AC-172 | as is | `fn_rules`, many fw |
| `und/fn_calc.py` | what a calculation rule computes, read from the fact's own lines (character scanner) | FA-RUL-13; AC-115 | as is | fw `q2` |
| `und/fn_phrase.py` | phrasing of use cases and rules: templates (en, vi), step lock, slot check, statement repair and fallbacks | FA-UC-06..08, -11, -38, -39; FA-RUL-04, -08, -09, -12, -17..24, -26..28; AC-75, AC-91, AC-109, AC-130, AC-152, AC-153, AC-167..AC-171, AC-178..AC-180, AC-193, AC-194 | as is (other languages fall back to en templates; FR-SET wiki.language MAY need more template sets) | `fn_phrase`, many fw |
| `und/fn_matrix.py` | permission matrix; test scenarios per use case; coverage by existing tests | FA §4.5 FA-PRM-01, -02; FA §4.6 FA-TST-01..04; AC-78, AC-79, AC-114 | as is | `fn_matrix`, fw `f`, `m`, `t`, `x1`, `x4` |
| `und/fn_mock.py` | low-fidelity mock screen as one line of escaped inline-style HTML, and its element table | FA §4.2 FA-SCR-02..06; FA-PRF-14; AC-110, AC-111 | as is | fw `t`, `w`, `x2`, `x4`, `x5`, `x7` |
| `und/fn_diagrams.py` | Mermaid diagrams by code: use case flow, feature map, screen navigation, data model, system overview | FA §4.7 FA-DGM-01..06, -08; AC-112 | as is | fw `t`, `w`, `x4`, `x6` |
| `und/fn_pages.py` | functional page builders (`PageBuilder`, `Shell`), evidence rule for LLM-written parts, code-leak check and repair, citation check and display | FA §5: FA-PRF-02, -04..09, -11..16; AC-80, AC-94, AC-113, AC-133 | adapt: page outlines are hard-coded; they MUST come from the profile functional@1 definition (§8, FR-PROF-01..05) | `fn_pages`, many fw |
| `und/engine_functional.py` | functional engine: understand → rules → use cases → lifecycles → matrix → scenarios → phrasing → pages → leak check → citations; page cap with folding of small use cases | FA §5, FA-PRF-03; FA §7 job repo.functional | adapt: one function today; MUST become the repo.functional job and per-page jobs (§12, FA §7 Jobs) | `engine_functional` |

#### B.3.4 Validation and checks

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/validate.py` | A9 for one page: citation parsing (all forms), valid and grounded counts, removal, internal links, Mermaid light check, required sections, `[F:]` markers, the clean step (runs the checks of `page_checks.py` in order), one repair round per section, removal log | A9; §10 FR-VAL-01..07; FR-GEN-78; AC-11 | adapt: Mermaid is checked by light rules only (`mermaid_ok`); FR-VAL-04 asks for the Mermaid parser when available; add check 41 (B.4) after the clean step | `validate`, fw `a`, `a2`, `c`, `r`, `t`, `y2`–`y4`, `y8`–`y13` |
| `und/page_checks.py` | GA checks that need the Understanding or the snapshot, by code, each returning the cleaned text and a count | GA §10 checks 1–20, 22–26, 28–40 (map below); D-41 (`whole_repo` flag) | as is | fw `r`, `x12`, `y`, `y2`–`y14`, `z3`–`z5` |
| `und/evaluate.py` | experiment runner: runs v1, v2 and functional on the fixture and on the clone, measures the experiment metrics G1–G4 and H1–H3, writes `report.json`, `report.md` and cache dumps | GA and FA Appendix A (experiment only) | skip: experiment-only; §14 evaluation (L0–L3, judge) is a different design (B.5) | `evaluate` |

Check → function map for `page_checks.py` (GA §10; the order of calls is in `validate.py`, function `_clean_page`):

| GA check | Function(s) |
|---|---|
| 1, 4, 5, 29 identifiers, names, fact-key rewrite, expression spans | `check_identifiers` (with `real_name`; rewrites go to `rewritten_units`) |
| 2 diagram edges | `check_diagrams` (with `import_pairs`, `resolved_calls`) |
| 3, 6 meta-text | `strip_meta` |
| 7 duplicates | `drop_duplicate_sentences` |
| 8, 9 tidy pass, orphan Sources lines | `tidy_after_removal` |
| 10, 32, 35 dangling text | the sentence-removal helper with `_PRONOUN_LED` **(unverified: exact function)** |
| 11 raise claims | `check_raise_claims` |
| 12 call pairs, verb checks | `check_call_pairs`, `check_verb_families` |
| 13 exclusivity | `check_exclusive` |
| 14 zero callers | `check_way_claims`, `check_unused_paths`, `has_callers` |
| 15 "not stored" | `check_stored_claims` |
| 16 endpoint counts | `check_endpoint_counts` |
| 17, 28 attribution, symbol lists, ambiguous caller | `check_caller_claims`, `check_listed_symbols` |
| 18, 24, 31, 38 guard exit and silent claims | `check_guard_exits` |
| 19, 40 Sources lines, realign | `strip_sources_prose`, `merge_sources`, `realign_sources` |
| 20, 34, 36 internal labels | `strip_raw_labels`, `strip_internal_labels` |
| 21 removal log | `validate.py` (log) and `engine_v2.py` (`removed_units_report`, `pre_check_report`) |
| 22 triggers | `check_triggers` |
| 23 wrong-file citation | `repoint_citations` |
| 25 count against a generated table | `check_table_counts` |
| 26 export list | `check_export_claims` |
| 27 scope hint (prompt only) | `files.scope_hints`, used by the context and writer prompts |
| 30 file attribution | `check_file_attribution` |
| 33 blank-line runs | `collapse_blank_runs` |
| 37 generalisation | `check_generalisations` |
| 39 soft delete | `check_soft_delete` |
| 41 verify pass | not in the fork (B.4) |

#### B.3.5 Integration with deepwiki-open

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `und/run.py` | task runner: clone or open the repo, status UNDERSTANDING → DETERMINING_STRUCTURE → GENERATING, run engine v2 or the functional engine, save the file cache (functional part merged into the default cache) | A10 order of work; FR-PUB-01, -04, -05 (file-cache stand-in); FA-PRF-10 | skip: replace by the job chain (§12) and publish to the §19 store (FR-PUB-01..05); keep the stage order as the reference | `run` |
| `api/services/wiki/tasks.py` | `generate_repo_wiki` routes `engine: v2` or `wiki_type: functional` to `run_understanding_task`; cache-hit test per variant | §12 (stand-in) | skip: deepwiki-open task registry; the module uses its own queue (§12) | `run`, `tests/backend/services/test_wiki_variant_cache.py` |
| `api/services/wiki/io.py` | cache variant (`deepwiki_v2cache_` prefix for v2), `merge_functional` / `strip_functional` (functional wiki as one extra section tree of the default wiki), `has_functional` | FA-PRF-10 (one wiki tree); AC-95; FR-PUB-06 pattern | adapt: keep the merge and strip logic of the tree for FA-PRF-10 and AC-95; the storage MUST be `wiki_page` and `publication` (§19) | `tests/backend/services/test_wiki_variant_cache.py` |
| `api/routers/wiki.py` | `wiki_type` and `engine` query parameters on GET and DELETE `/api/wiki_cache`; DELETE with `wiki_type=functional` removes only the functional part | none in §16.3 (B.4) | skip: deepwiki-open endpoints; the module exposes §16.3 | `tests/backend/services/test_wiki_variant_cache.py` |
| `api/schemas/repo.py` | `WikiTaskRequest.engine` (v1, v2), `wiki_type` (comprehensive, concise, functional), `depth`; `TaskStatus.UNDERSTANDING` | §16.1 depth, wiki.profiles (stand-in) | skip: replaced by the run request of §16.3 and the settings model | `run`, services test |
| `api/schemas/wiki.py` | `WikiCacheData` gains `engine`, `wiki_type`, `brief`, `functional_model`, `run_report` | §19 `brief`, `wiki_page`, `eval_result` (stand-in) | skip: shows what a run stores; the §19 tables replace it | services test |

#### B.3.6 Frontend

| File | Role | Spec sections / ids | Take | Tests |
|---|---|---|---|---|
| `src/utils/wikiTask.ts` | `wiki_type` and `engine` in the submit request; `wikiVariantFromParams` reads them from the URL; status `understanding` | none (deepwiki-open UI) | skip: the web app team builds the screens (D-22); §17 mock UI is separate | `tests/frontend/wikiVariant.test.mjs` |
| `src/app/[owner]/[repo]/page.tsx` | passes the variant to the cache and task calls; separate local cache key for v2; "Understanding repository..." status text | none (deepwiki-open UI) | skip: as above | – |

#### B.3.7 Tests

| File(s) | Role | Take |
|---|---|---|
| `tests/backend/understanding/test_und_<module>.py` (27 files) | unit tests per module, named after the module | adapt: keep as regression tests; replace the file cache and in-memory records with the builder's storage fakes |
| `tests/backend/understanding/test_und_fixwave_<wave>.py` (52 files) | regression tests of the fix waves; each holds the cases that one audit wave found | adapt: keep the cases; rename or regroup them by behaviour (the wave names mean nothing outside the experiment) |
| `tests/backend/understanding/fixture_llm.py` | fake LLM with canned per-file extraction for the fixture app; stage-1 helpers | adapt: test support, with `und/fake.py` |
| `tests/fixtures/order_app/`, `order_app.extraction.json`, `order_app.golden.json` | Spring + Angular order app with golden facts and canned extraction | adapt: a seed for the pack fixtures (AC-60..AC-68) and the functional tests (AC-70..AC-83) |
| `tests/backend/services/test_wiki_variant_cache.py` | cache variants, functional merge and strip, task cache hits | adapt only the merge and strip cases (FA-PRF-10, AC-95); the rest tests deepwiki-open plumbing |
| `tests/frontend/wikiVariant.test.mjs` | URL variant parsing | skip (deepwiki-open UI) |

### B.4 Not in the fork (the builder writes these new)

Developer wiki, decided after the experiment:

| Item | Spec | Note |
|---|---|---|
| `function_table` | GA §9 (D-42); AC-202 | new in `generated.py`; rows from facts and the call graph (`fan_in`, test targets) |
| `endpoint_table` per component, with guard ids | GA §9 (D-42) | extend the repo-wide `generated.endpoint_table` |
| `guard_table` | GA §9 (D-42) | new; exit kind can reuse `guards.guard_form` and the guard-exit reading of `page_checks.check_guard_exits` |
| Writer rule 4 (code-first sections) | GA §8 rule 4 (D-42) | new in `writer.py` section mode: list the section's generated parts in the prompt; sentence limits |
| Check 41 verify pass, setting `validation.verify_pass` | GA §10 check 41 (D-42); AC-203 | new step in `validate.py` after the clean step; off by default |
| Z5 item 7, tail-cut stub | GA Q-GA-7 | `writer.finish_answer` cuts the tail; the stub for the lost content is not built |

Generation parts of §9 with no code in the fork:

- Catalog tables other than HTTP endpoints: screens, jobs, topics, entities, config keys (FR-GEN-50).
- Service map (FR-GEN-52, AC-12), developer flow diagram (FR-GEN-53), developer ER diagram (FR-GEN-54). The functional track has its own sequence and ER diagrams (`fn_diagrams.py`); they are not the §9.6 parts.
- Glossary page (FR-GEN-55): `frame.py` drops the glossary slot; the Brief glossary feeds only context block 7.
- Wireframes (FR-GEN-56, FR-FACT-31): `fn_mock.py` is the functional mock screen, not the developer wireframe.
- Merged workspace wiki (FR-GEN-60), incremental update data (§9.9).

Platform and pipeline:

- §19 data model and its storage: PostgreSQL schema `codewiki`, OpenSearch indices `cw_chunks`, `cw_facts`, `cw_symbols`, `cw_code`, S3 exports. The fork writes JSON files under `wikicache/` (pages, Brief, functional model, run report) and an extraction cache under `wikicache/understanding/`.
- FA §7 data: `brief`, `brief_alias`, `brief_question`; Brief stability across runs (FA-BRF-40, -41).
- S0 admission, limits, estimate, job queue, workers, leases, cancel, rollback (§12, FR-JOB). The fork runs one in-process task per repo with an `asyncio` semaphore (`parallel_requests`).
- S1 graph import and the Graph adapter (§5.2, FR-IN-10..14); the Source adapter and the redacted source copy (§5.1, FR-IN-01, -02); triggers (§5.3).
- S2 detection, skill packs, presets, app units, overlays (§7, FR-PACK, companion SP). Route parsers are hard-coded in `parsers.py`.
- Build units (FR-FACT-10) and config facts (FR-FACT-13). Components in the fork are directories (`component_of`), with the first path segment as the unit, and no split by `components.max_files` or `min_files`.
- Cross-repo links and flows (FR-FACT-40..42, S4 across repos).
- Redaction of secrets and PII, the redaction glossary (NFR-01, FR-SET-04, AC-10, AC-10a).
- Profile engine with profiles as data (§8, FR-PROF-01..05); profiles are code in `frame.py` and `fn_pages.py`.
- Evaluation L0–L3, judge strategy, calibration, gates, badges (§14, FR-EVAL; FA §6 FA-EVAL-01..03). Brief metrics in the run report (FA-EVAL-04) exist in part as `brief.stats` **(unverified: not checked field by field)**.
- Publishing to the store and the search index, publication pointer, commit-pinned links, exports (FR-PUB-01..06). Citation links are built by upstream `post_process_wiki_content` as host links with branch anchors.
- Agent-readable read contract (§15, FR-READ).
- LLM catalogue, model per role, locality gate, judge and embed roles, reserved interactive slots (FR-LLM-06..10). The fork uses one provider and model per task; roles only select budgets and output limits.
- Mermaid parser validation (FR-VAL-04): light checks only.

§16 interfaces against the fork:

| §16 item | In the fork |
|---|---|
| §16.3 HTTP API | none of its routes exist. Nearest stand-ins: `POST /wiki/tasks` with `engine` and `wiki_type` (≈ POST runs), `GET /wiki/tasks/{id}` and `/stream` (≈ run status and events), `run_report` inside the cache file (≈ GET runs/{id}/report), `GET`/`DELETE /api/wiki_cache` with `wiki_type` and `engine`. No settings, schema, detection, library, estimate, cancel, rollback, feedback, events, read API, metrics or health routes of §16.3; no FA §7 Brief and exception-queue routes |
| §16.4 Python API | equivalents exist for `build_components` (`graph.build_components`), `link` (single repo: `graph.link_http`, `resolve_calls`), `summarize` (`extract.extract_all` + `rollup`), `plan` (`planner.plan_wiki`), `render_generated` (`generated.render_parts`), `assemble_context` (`context.assemble`), `write_page` (`writer.write_page`), `validate_page` / `repair_page` (`validate.validate_page`, repair inside). Missing: Source and Graph adapters, `import_graph`, `detect`, `load_pack`, `validate_pack`, `run_extractors` (`parsers.run_parsers` is a stand-in), `publish_repo`, `evaluate`, `estimate`, the queue functions, `read_*`. LLM-calling functions take a `Run` that wraps an `LLM` protocol, so a fake can be passed, as §16.4 asks |
| §16.5 deployment configuration | none of the file. Environment variables `DEEPWIKI_UND_CONTEXT_WINDOW`, `DEEPWIKI_UND_PARALLEL`, `DEEPWIKI_UND_PROMPT_MAX`, `DEEPWIKI_UND_EXTRACT_OUT`, `DEEPWIKI_UND_CACHE_DIR`, `DEEPWIKI_UND_OUT_HEADROOM` (output headroom for reasoning models, GA §11) |
| §16.5 workspace defaults and FA §7 settings | in `llm.Settings`: `file_max_tokens` 6000 (= summaries.file_max_tokens), `retries` 2 (= writer.retries), `min_chars` 800 (= validate.min_chars), `flows_max_depth` 6, `consensus_votes` 3, `max_questions` 20, `max_use_case_pages` 150, `functional_max_pages` 250, `language`; `max_pages` 80 differs from the spec default 120. Depth and profile come from the request (`wiki_type`), not from settings. `brief.review`, `merge`, `eval.*` and `components.*` are absent |

### B.5 Do not take

| File(s) | Why |
|---|---|
| `api/chat/_stream.py`, `api/clients/anthropic.py`, `api/rag/pipeline.py` | the owner's local changes to run the experiment against one provider; not module code |
| `api/config/embedder.json`, `api/config/generator.json` | the owner's local provider and model configuration; §16.5 replaces it |
| `tests/test_token_budget_embeddings.py` | tests the owner's local embedder change, not the module |
| Engine v1: `api/services/wiki/content.py`, `structure.py`, `prompts.py`, the v1 path of `tasks.py` | the upstream engine, unchanged; §22 already says what to port from it (citation regexes, Mermaid rules, error placeholder pattern). The new code imports `RepoUrlContext`, `post_process_wiki_content` and `_citation_link` from `content.py` and `language_name` from `prompts.py`: the builder ports those pieces per §22, not the files |
| `und/evaluate.py` | experiment runner for the audit metrics (G1–G4, H1–H3) on the fixture and on the clone, with a preflight call; §14 defines the module's evaluation |
| `und/fake.py`, `tests/backend/understanding/fixture_llm.py` | test doubles: keep them in the test tree only, never in the shipped module |
| `und/run.py`, `api/services/wiki/tasks.py` (v2 routing), `api/routers/wiki.py`, `api/schemas/repo.py`, `api/schemas/wiki.py`, `src/` changes | deepwiki-open plumbing for the experiment (task registry, file cache, cache variants, URL flags); the module has its own queue, store, API and the web app's screens. Exception: the tree merge and strip logic of `io.py` (B.3.5) |
| Run-report fields `pre_check_pages`, `removed_units`, `rewritten_units`, `truncated_tails` (in `engine_v2.py`) | audit aids for the experiment; GA check 21 says they are for engineers. The builder MAY keep them behind a debug setting **(author's call)** |

### B.6 Experiment tooling (planned, not in the fork)

| Tool | Status | Role |
|---|---|---|
| e2e driver | planned (`experiment-tools/`); run from a local scratch folder in the experiment | posts a generation request for a repository, waits for the task, saves the pages and the run report |
| citation checker | planned (`experiment-tools/`); run from a local scratch folder in the experiment | checks every citation of the saved pages: the file exists, the line range is inside the file, and the cited lines name the symbols the sentence names |
