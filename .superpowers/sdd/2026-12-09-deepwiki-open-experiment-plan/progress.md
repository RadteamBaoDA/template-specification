# SDD ledger — plan: specification/code-wiki/2026-12-09-deepwiki-open-experiment-plan.md

Workspace: this directory. Code: d:/Project/AIProject/template-specification/deepwiki-open (clone at 327da97, NO commits there).
Briefs: task-N-brief.md (script task-brief), shared head: plan-head.md (plan lines 1-131). Reports: task-N-report.md.
Python: deepwiki-open/.venv/Scripts/python (venv built from api/poetry.lock pins; poetry absent). Baseline regression: 49 passed.

## Rulings
- Ruling: no commits in the clone, so no BASE/HEAD review packages; gate per task = controller runs the task's test file + full new suite + regression — user forbade commits there — a bad task is found by tests only until the final review.
- Ruling: no per-task reviewer; Opus reviews once at the end — user's routing ("opus review và verify cuối cùng") — defects surface late.
- Ruling: Haiku implements every task first; Sonnet takes a task only after Haiku fails it — user's routing ("haiku triển khai chính, sonnet backup") overrides the plan's hard=Sonnet label — possible retry cost on hard tasks.
- Ruling: root CLAUDE.md says reference clones are read-only; the user's explicit instruction this session allows editing deepwiki-open for this experiment; flagged to the user, no objection — if wrong, delete api/services/wiki/understanding, tests/backend/understanding, tests/fixtures/order_app*, .venv and revert 5 files with git diff.
- Ruling: planner's 13 open issues answered in FA v1.1 / GA v1.1; plan edited (PC-2 small files, Task 7 rule 6, Task 21 coverage, test commands -> .venv).
- Ruling: Task 10 (fixture files only) runs in parallel with Task 1; all other tasks sequential.

## Progress
Task 10: complete (fixture 21 files + golden + test_und_fixture; all 22 files verbatim vs brief, no CR/BOM; test passed)
Task 1: complete (textutil.py, model.py, files.py + tests; new suite 9 passed, regression 49 passed)
- Controller fix after security review: files.py drops symlinks and paths resolving outside the repo root (test_read_repo_files_skips_symlinks_leaving_the_repo, junction fallback on Windows; verified failing with the guard off). Product spec has no symlink rule at intake -> raise with owner.
Task 2: complete (llm.py, fake.py, test_und_llm.py 10 passed)
- Controller fix: removed broad `except Exception -> None` around the repair call in Run.call_json (it hid transport errors); FakeLLM now lets a `.repair` step continue the base step's script (what test_call_json_gives_none intends). Later briefs that script `<step>.repair` explicitly still work.
Task 3: complete (parsers.py, test_und_parsers.py 8 passed; deviations benign, see task-3-report.md)
Task 5: complete (graph.py, test_und_graph.py 8 passed; suite 35 passed; deviations in task-5-report.md: write flag counts unlinked non-GET consumers)
Task 7: complete (labels.py, test_und_labels.py 7 passed; identifier label recognised by lang=='' and origin==0.3)
Task 6: complete (rollup.py, test_und_rollup.py 6 passed; note: passes u.files as Snapshot to component_edges (duck-typed) — check in final review)
Task 4: complete (extract.py, test_und_extract.py; suite 57 passed) after controller ruling
- Ruling: plan defect in split_chunks (rule "indent <= 4" contradicted its own test; 20-line overlap with a 20-line window cannot progress). Boundary = shallow line that opens a block (next non-empty line deeper); overlap = min(20, window/4); test `big` limit 60 -> 300; line tokens counted with the NNNN| prefix. Plan text updated. Cost if wrong: chunk starts differ from planner's intent, no effect on fixture (files fit whole).
Task 12: complete (frame.py, test_und_frame.py 8 passed; suite 72; glossary slot never created but counted in budget; Slot.title English, planner localizes)
Task 15: complete (generated.py, test_und_generated.py 7 passed)
Task 8: complete (brief.py, model.py Brief records, test_und_brief.py 13 passed; controller: actor id slugged to actor-external-client; note: route/component capabilities unnamed until Task 9, device actors not built)
Task 14: complete (context.py, test_und_context.py 9 passed; suite 94; render(ctx, digest='') takes digest as argument; glossary block matches blocks 1,2,3,5,6)
Task 13: complete (planner.py, test_und_planner.py 7 passed; suite 101; fallback(lang=) extra kw; own make_u fixture in test)
Task 16: complete (writer.py, test_und_writer.py 13 passed; suite 114; note for Task 18: a section call that fails after retries propagates from gather — engine must turn it into the failed-page placeholder)
Task 9: complete (brief_naming.py, test_und_brief_naming.py 16 passed; suite 130; regression 49; unknown ids unk-<kind>-<n>)
Task 17: complete (validate.py, test_und_validate.py 8 passed; suite 138; notes: failing Mermaid -> text block with no issues entry; write_missing is a caller-supplied callable — Task 18 must pass it)
Task 11: complete (understand.py, order_app.extraction.json, fixture_llm.py, test_und_understand.py; suite 142 passed; Stage 1 golden matches)
- Implementer fix in brief_naming.raise_unknowns: ui_only_permission now per FA-BRF-30 (action's reached endpoint must carry the same role's permission) — check in final review.
- Ruling: FA-LBL-05 v1.1 "origin first" pushed the table comment (0.9, direct) behind three screen titles (origin 1.0, score 0.7); golden expects the comment. Rule changed to two tiers (origin >= 0.9 = user-visible wording, else rest), then score, then text. FA EN+VI, plan PC-10 / Task 7 rule 6, labels.py updated. Cost if wrong: only the order inside tier 1 changes.
== Stage 1 complete ==
Task 24: complete (wikiTask.ts helper + page.tsx 6 added lines; node --test 8 pass; tsc/lint NOT run — node_modules absent)
Task 19: complete (fn_rules.py, test_und_fn_rules.py 6 passed; golden rules + state machine match; Rule.cls alias 'class'; label_transitions duck-typed until Task 20)
Task 18: complete (engine_v2.py, run.py, schema fields, dispatch block in tasks.py; engine tests 3 passed, run tests 5 passed, regression 49) after controller rulings
- Ruling: context block 3 now shows each summary's sources (first 5) and only shown sources are citable (GA A6 "each with sources"); before, summary-only pages had nothing to cite and failed validation. Echo fake cites summary sources and fact-row labels too.
- Ruling: a resources-only component (no code/config file, e.g. i18n directory) gets no page; golden comprehensive_component_pages 8 -> 7 (controller edit of golden), engine test 8 -> 7, GA 6.3 comment added (EN+VI), plan updated. Cost if wrong: one fewer page in comprehensive.
- Note: generate_v2 has extra on_stage callback; run.py raises NotImplementedError("functional") until Task 23.
Task 20: complete (fn_usecases.py, test_und_fn_usecases.py 4 passed; suite 160; build_use_cases(language=) extra kw; unmatched entries -> capability GEN)
Task 21: complete (fn_matrix.py, test_und_fn_matrix.py 3 passed; golden matrix/scenarios/coverage match). OPEN: scenario titles are plain English, language unused — wire to Task 22 templates in Task 23
Task 22: complete (fn_phrase.py, test_und_fn_phrase.py 11 passed; suite 174; regression 49; transition rule statements not phrased — no template)
Task 23: complete (fn_pages.py, engine_functional.py, run.py functional branch, fn_matrix uses fn_phrase templates; suite 183; regression 49). For final review: citation check allows any label of the cited files (not per-page evidence set); render_citations drops line anchors; fixed headings English in vi.
Task 25: complete (evaluate.py, test_und_evaluate.py 4 passed; suite 187; regression 49). v1 wrapper untested end to end; self target not run; real model not run.
== All 25 tasks complete; final review pending ==
Final review A (Opus, understanding + engine v2): final-review-a.md — C1 (extraction output cut off by 1,500-token cap), I1-I10, 19 Minor. Verdict: not ready for a real model.
- Ruling: C1 fixed by a separate extraction output budget (extract_out 6000, chunk limit min(B - overhead, extract_out/2), split-on-truncation 2 levels, then salvage + partial flag) — output ~2.4x input on the fixture — cost if wrong: more calls per large file than needed.
- Ruling: on-disk extraction cache added in the fix wave (GA A1 cache key; not in the plan) — the e2e target has ~1,500 files and two wiki types must not pay extraction twice — cost if wrong: stale records if prompt changes without bumping EXTRACT_PROMPT_VERSION.
- Ruling: Minor findings of review A other than M5 are not fixed in this experiment — listed in final-review-a.md for the P1 build.
Fix wave A dispatched (Sonnet): fix-wave-a-brief.md -> fix-wave-a-report.md (pending)
Final review B (Opus, fn_* + evaluate + frontend): pending -> final-review-b.md
E2E prep: docker image build started (docker-build-1.log in scratchpad); target repo Umwelt-OS cloned at 31d120c (1,523 files to the model, 3.74M source tokens).
Final review B (Opus): final-review-b.md — C-1 (leak repair bypasses the step lock), I-1..I-15, 22 Minor. Deterministic core matches FA on the fixture.
- Ruling: slot check matches states/roles case-insensitively (I-1) — more template sentences when a state name is an ordinary word; template sentences are always correct — cost if wrong: flatter wording.
- Ruling: wave B also fixes Minor M-1, M-2, M-4, M-6, M-12, M-18 (they decide whether real-repo pages are readable and checkable: line anchors in citations, useState counted as a status field, HTML from repo text); the other Minor findings stay open for the P1 build.
- Ruling: both fix waves go to Sonnet, not Haiku — fixes span several modules and gate the first real-model run — cost if wrong: token price only.
Fix wave B dispatched (Sonnet): fix-wave-b-brief.md -> fix-wave-b-report.md (pending)
Docker image built from the pre-fix tree: OK, Next.js build type-checked the TS edit (docker-build-1.log). Rebuild needed after the fix waves.
E2E tooling (scratchpad): e2e_run.py (submit/poll/save evidence, refuses a default model that is not haiku-5-5), check_citations.py, slice_probe.py, compose.e2e.yml (DEEPWIKI_UND_PARALLEL=8). Evidence dir: deepwiki-open/experiment-evidence/umwelt-os/.
- Ruling: e2e language = en (fixed headings of functional pages are English only; review B M-3) — cost if wrong: one more run in vi.
- Ruling: e2e runs a slice first (included_dirs tasks,goals,auth,account: 64 files, 106k source tokens), then the full repo — first real-model run is likely to expose defects; a slice makes them cheap.
Baseline: existing v1 wiki of Umwelt-OS (anthropic / claude-haiku-5-5, 15 pages) saved as v1-baseline_wiki.json; citation check: 351 citations, file exists 100%, 27 line ranges outside the file (11.6%), 34% without line range.
Fix wave A: DONE_WITH_CONCERNS (fix-wave-a-report.md). Controller re-run: new suite 228 passed + 2 failed (both in wave B's in-progress test_und_fn_pages.py), regression 49 passed. I1 holds for Anthropic only (other streamers forward no output limit; _stream.py is an owner file).
Scoped re-review of wave A dispatched (Opus) -> rereview-a.md (pending)
E2E: image rebuilt with wave A, container up with DEEPWIKI_UND_PARALLEL=8. Service config read from the running container: default_provider anthropic, default_model claude-haiku-5-5. Driver sends that model explicitly.
E2E run 1 started 19:05: slice-design (engine v2, comprehensive, en, included_dirs tasks,goals,auth,account).
Security review (automated) on fn_pages.py: model-written text (llm_part, fix_leaks) is not HTML-escaped and the frontend renders with rehype-raw. OPEN: add escaping after wave B returns the file, before the functional real-model run. Spec proposal S2: sanitize at render (same class of risk exists in v1/v2 pages).
Fix wave B: DONE (fix-wave-b-report.md). Controller re-run: new suite 235 passed, regression 49 passed. Fixer's calls: job template wording; brief.py keeps its own looser STATUS_RE (not in wave scope); endpoint inputs depend on the request-type attribute name.
E2E run 1 (slice-design) FAILED after 163 s: every extraction call got 400 "`temperature` is deprecated for this model" (wave A's I1 fix sent temperature always). Evidence in experiment-evidence/umwelt-os/attempt-1-temperature-400/. The I2 guard worked: task stopped after the first 5 failed calls.
- Controller fix: GeneratorLLM overrides temperature only when the provider's config has one; max_tokens always sent. Test added to test_generator_llm_overrides.
- Controller fix (security finding): fn_pages.no_html escapes "<" in model text (llm_part sentences, repaired sections); test test_llm_part_escapes_html_from_the_model.
New suite 236 passed. Image rebuilt, container restarted. E2E run 2 (slice-design) started 19:12.
- Spec note for GA/FA: the model call layer must not assume sampling parameters are accepted (temperature rejected by the configured model); determinism has to come from prompts + code checks.
Re-review A (Opus): rereview-a.md — 0 Critical, 6 Important (R1 cut-off ending in "}" not detected; R2 failed chunk not marked partial and cached; R3 repair call outside try; R4 abort only while ok==0; R5 heading match by position; R6 single-segment component key), 5 Minor. Fix wave A2 dispatched (Haiku): fix-wave-a2-brief.md -> fix-wave-a2-report.md (pending). Minor ones left open.
Re-review B dispatched (Opus) -> rereview-b.md (pending)
E2E run 2 (slice-design) hung in "pending" for 400 s: fn_pages.py line 563 used a nested same-quote f-string (Python 3.12 syntax); the image runs Python 3.11, the lazy import in tasks.py raised before any try block, and the registry kept the task pending with no log line. Evidence: attempt-2-py311-syntax/.
- Controller fix: line 563 rewritten; whole package compiled under 3.11 inside the container (compileall exit 0). Gate added to the routine: after each build, import api.services.wiki.understanding.run in the container.
- Finding for the spec/plan: (1) CI must run on the deployment Python version; (2) an import or setup error of the engine must set the task FAILED with the error text (today: pending forever).
E2E run 3 (slice-design) started 19:18 on the image built 19:16 (wave A + wave B + controller fixes; wave A2 not yet in).
Fix wave A2 (Haiku): DONE (fix-wave-a2-report.md), R1-R6 fixed. Controller re-run: new suite 243 passed, regression 49, compile under Python 3.11 OK. Note: R4 streak counts per file.
Re-review B (Opus): rereview-b.md — 0 Critical, 6 Important (R-1 free-text repair accepts uncited sentences; R-2 state vocabulary from the Brief's first enum field; R-3 matcher exact, drops correct paraphrases / misses inflections; R-4 FastAPI endpoints get no inputs; R-5 citation form differs from the developer wiki; R-6 citations with [..] path segments treated as leaks), 6 Minor.
- Ruling (R-3): names in COMMON {user,new,open,done,active,any,all,none,default,system,public} match only in exact stored case; other names match case-insensitively with endings s/es/d/ed/ing — cost if wrong: an invented sentence using one of these words in lower case is not caught.
- Ruling (R-4): request types found from validation-target owners named in the handler's source lines; extraction prompt unchanged (keeps the extraction cache valid) — cost if wrong: endpoints whose body type is not named in the handler get no inputs.
Fix wave B2 dispatched (Haiku): fix-wave-b2-brief.md -> fix-wave-b2-report.md (pending). Minor ones left open. No further re-review round: the real-model runs are the check from here (skill: one fix wave; leftovers adjudicated).
Fix wave B2 (Haiku): DONE_WITH_CONCERNS (fix-wave-b2-report.md). Controller re-run: new suite 253 passed. R-1 "_foreign" half not applied.
- Ruling: R-1 accepted as partial — a repaired free-text section must keep the same citations in order and every sentence cited, so a new sentence cannot be added; only the wording of a cited sentence can change — cost if wrong: a reworded sentence in Purpose/What It Is For/States can name a state the records lack.
E2E run 3 (slice-design) COMPLETED in 506 s: 15 pages, 278 calls, 546,185 tokens in / 243,555 out, extraction 136 calls for 64 files (13 chunked, 1 partial), 710 facts kept, 26 dropped (14 ungrounded quote). Evidence: experiment-evidence/umwelt-os/slice-design_{wiki,run_report,citations,timeline,pages}.
Citation check (script): v2 slice 584 citations, file exists 100 %, line range valid 100 % (517/517), 88.5 % carry a line range. v1 baseline (full repo, same model): 351 citations, range valid 88.4 %, 66 % carry a range.
Real-run findings (not visible with the fake model):
- RR1 summarize.reduce: model returns key_symbols as strings; schema wants objects -> 17/17 repair calls.
- RR2 rollup.component: schema requires `key`, prompt does not ask for it -> 6/6 repair calls. rollup.repo 1/1, plan.A 1/1, plan.B 1/1 repair (cause to read from the trace).
- RR3 capability naming items show only the entry kind ("ui_action") when the handler has no business label -> names like "User-driven interface action workflow".
- RR4 brief.question excerpts are single lines (def line only) -> answers "not in the excerpts".
- RR5 page assembly: model writes section headings as H1 or repeats page title / "Purpose and Scope" in every section call -> validator reports missing sections, rewrites them, pages carry duplicate sections (overview, architecture).
- RR6 validate.PATH rejects parentheses: citations of Next.js route-group paths ("(workspace)") are not parsed.
- RR7 writer: 4 empty_output issues (core-auth x2, modules-tasks, key_flows).
Full real-model trace of engine v2 on the slice being captured (scratchpad real-trace-slice-v2.json) as input for fix wave C.
Real trace of engine v2 on the slice saved: experiment-evidence/umwelt-os/slice-design_real-trace.json. Causes read from it: plan.A used importance "required" (schema: high/medium/low); section calls answer with several sections, "# Title" lines, or "#" for "##"; one write.section answer empty.
- Ruling (general rule for JSON steps): prompts end with a literal skeleton, fields the code knows are filled by code, schemas accept near shapes and map unknown enum values; repair only for an unusable answer — measured 100 % repair on summarize.reduce, rollup.*, plan.* — cost if wrong: a wrong-shaped answer is accepted with defaults instead of being asked again.
- Ruling (RR5): a section answer keeps only the requested section; duplicate normalized headings on a page are dropped (first non-empty wins).
Fix wave C dispatched (Sonnet): fix-wave-c-brief.md -> fix-wave-c-report.md (pending). Extraction prompt and EXTRACT_PROMPT_VERSION frozen (cache reuse).
Image rebuilt 19:42 with A2 + B2 (suite 253 passed, import under 3.11 OK). E2E run 4 started: slice-functional (wiki_type functional, same slice).
E2E run 4 (slice-functional) COMPLETED in 246 s: 49 pages, 54 use cases, 225 rules, 7 state machines, 144 calls (158,922 in / 62,579 out), extraction cache hits 62. Evidence: experiment-evidence/umwelt-os/slice-functional_*.
Real-run findings, functional (algorithm level):
- FR1 40 of 54 use cases have one step; all 34 UI use cases are junk (unresolved prop/hook handlers such as onDelete, query.refetch; empty titles; all "query"). No use case for create/update/delete task or goal, accept plan.
- FR2 link rule: provider paths without router prefix ("/{goal_id}") + suffix match link getGoal -> get_task (wrong endpoint).
- FR3 handler resolution accepts a unique same-named function in another file (DeleteTaskDialog.onConfirm -> goal-detail.tsx::onConfirm).
- FR4 rule.phrase 7/8 and uc.phrase 10/22 first answers needed repair; 113 template sentences; rules shown as "could not be worded".
- Ruling (FA change, author): UI use cases for hook-based code come from client call sites (contract.http.consumes) not reached by a resolved action; screen by backward walk; trigger by word overlap with ui.action facts; unresolved or effect-less actions give no use case. Link rule: router prefix completion, equality first, suffix only when unique with >= 2 literal segments. Handler resolution same file only. — cost if wrong: on class-based UI code nothing changes (golden must hold); on hook code a use case can get the wrong trigger label (marked inferred).
Fix wave D dispatched (Sonnet): fix-wave-d-brief.md -> fix-wave-d-report.md (pending). FA v1.2 text to be written from it after the run.
Functional trace being captured: experiment-evidence/umwelt-os/slice-functional_real-trace.json.
Fix wave C: DONE_WITH_CONCERNS (suite 282 passed, regression 49). First answers now valid without repair: summarize.reduce 2/2, rollup.component 6/6, rollup.repo 1/1, plan.A 1/1. Concerns: one assertion changed (test_capability_items_order_and_exact); a section answer with headings but not the requested one is retried once then left out; a single reworded heading is accepted.
Measured in the container: the model returns a thinking block before the text and the provider counts it against max_tokens (300 allowed -> ~110 tokens of text; 1500 -> ~935). The streamer yields text only and has no switch.
- Ruling (output limit): GeneratorLLM sends max_tokens + DEEPWIKI_UND_OUT_HEADROOM (default 2048); budgets elsewhere unchanged — cost if wrong: on a model without thinking the answer can run up to 2048 tokens past the planned limit (cost only; truncation logic is unaffected). Not yet in the built image.
Owner feedback after run 4 (UI screenshots): (a) developer wiki gone from the UI; (b) functional pages show long citation lists and little content.
- Cause (a): one cache file per repo + language; the functional run overwrote the developer wiki. Both wikis are intact in experiment-evidence/umwelt-os/.
- Ruling (a): functional wiki cached under its own file prefix (deepwiki_fncache_), API and task registry variant-aware, UI switch Developer/Functional — cost if wrong: an old functional wiki saved under the default prefix is not found (none exists outside the evidence folder).
- Ruling (b): at most 2 citations per sentence or table cell, short form (file name:lines), identical citation sets not repeated in consecutive sentences, full evidence only in the Traceability section — cost if wrong: a reader must open Traceability to see every source of a sentence.
Fix wave E dispatched (Haiku): cache per wiki type + UI switch (io.py, routers/wiki.py, tasks.py submit, understanding/run.py save call, page.tsx). Citation compaction waits for wave D to release fn_pages.py.
Fix wave E: DONE_WITH_CONCERNS (controller re-ran: regression + variant cache + run tests 58 passed; node wikiVariant pass). Files: io.py (WIKI_FN_PREFIX, variant kwarg), routers/wiki.py (wiki_type query on GET/DELETE), tasks.py submit, understanding/run.py save call, page.tsx (variant on fetches, cache key, switch links), wikiTask.ts (wikiVariantHref). Not verified: TSX type check (runs in the Docker build). Switch uses plain <a> (full reload) because the load effect does not depend on the variant.
Live cache restored by hand: deepwiki_cache_…_en.json = slice-design evidence (15 pages, checked through GET /api/wiki_cache); functional slice moved to deepwiki_fncache_…_en.json. e2e_run.py now picks the cache file by variant.
Fix wave F brief written (fix-wave-f-brief.md): F1 citation limit 2 (Traceability unlimited), F2 short label (last two path segments), F3 no repeated citation run, F4 feature/overview paragraphs fed with use cases and rules, F5 actor names. Dispatch after wave D releases fn_pages.py.
Fix wave D: DONE_WITH_CONCERNS (suite 296 passed, regression 49, golden unchanged). Offline on the slice: 32 use cases, 28 commands (10 from client call sites: delete task, toggle task, create goal, accept plan, change password …), no empty title. link_http: getGoal -> get_goal only. rule.phrase first answers valid 2/8 -> 6/8, uc.phrase 7/17 -> 9/17 (remaining: 8 empty answers, 2 truncated — both from the old trace, before the output headroom). Concerns: (1) all /api/v1 routes fall in one capability (route prefix = first two segments); (2) trigger by word overlap can be weak (PATCH goals -> "retry"); (3) label keys do not resolve to texts; (4) extra rule: a path whose first segment equals the prefix's first segment is not prefixed; (5) D1/D2 tests written after the code.
Measured (controller): the repo's catalog is apps/web/locales/en-us/<namespace>.json (5,738 keys), code uses useTranslations('<ns>') + t('<key>'). Today 0 of 63 extracted label keys resolve; with file-namespace lookup 63 of 63 (19 exact, 44 via namespace).
- Ruling (FA-LBL change, author): i18n file pattern accepts a language directory; catalog key = <namespace>.<flat key>; language match on primary subtag; key lookup = exact, then the using file's namespaces (useTranslations/getTranslations argument, parsed from code without the model), then a unique suffix — cost if wrong: a key present in two namespaces and used in a file with no parsed namespace gets no text (falls back to identifier words, as today).
- Ruling (route prefix): leading api/rest/v<N> segments do not count: prefix = first max(2, k+1) segments — cost if wrong: capabilities split finer on APIs with deep static prefixes.
- Ruling: D concern 2 (trigger weak match) left open until the rerun with resolved label texts shows the real rate.
Fix wave F (Haiku, fn_pages.py) and fix wave G (Haiku, files/parsers/labels/model/understand/brief) dispatched in parallel on disjoint files: briefs fix-wave-f-brief.md, fix-wave-g-brief.md.
Docker build with wave E: front-end compiled and type-checked (wave E's open item closed). Container not restarted (image lacks F, G).
Owner instruction (20:07): the original deepwiki code-wiki generation logic must stay; the experiment only adds, never changes.
Checked: api/services/wiki/content.py, structure.py, prompts.py have no diff vs HEAD; schema default engine = "v1"; tasks.py only adds the dispatch for engine v2 / functional; io/router changes are keyword parameters with the old default. Gap found: engine v2 developer wiki saved into the original cache file (replaces the v1 wiki).
- Ruling: three cache files — deepwiki_cache_ (engine v1 only), deepwiki_v2cache_ (engine v2 developer wiki), deepwiki_fncache_ (functional); UI switch with three entries — cost if wrong: none for v1; a v2 wiki saved earlier under the default name is not found (only the experiment's own files).
Live cache now: default file = owner's original v1 wiki (v1-baseline evidence, 15 pages, checked through the API); v2 slice design and functional slice parked under their own prefixes.
Fix wave H dispatched (Haiku): v2 cache prefix + cache_variant helper + three-way UI switch. e2e_run.py: new variant "v1" (request without experiment fields) to prove the original path in the new image.
Fix wave G: DONE_WITH_CONCERNS (313 passed + 1 failing test owned by wave F in progress; regression 49; golden unchanged). Concern 1 (key-lookup callers outside its file list) closed by the controller: fn_usecases.py label/text_of_key and brief_naming.py two calls now pass the fact's path. Suite after that: 314 passed (wave F still editing). Concern 3: text_for_key returns the wanted language tag, as before (no effect on pages).
Fix wave F: DONE_WITH_CONCERNS (314 passed, regression 49; no assertion or golden changed). cites limit 2 (Traceability unlimited), short labels, repeated citation run cited once, feature/overview records with use cases and rules (rule text = r.statement, unworded rules skipped), actor names for cap.actors (uc.actors already hold names). Test checks citation runs, not lines (a paragraph is one line).
Fix wave H: DONE_WITH_CONCERNS (63 passed on the 7 files; node 12 pass). WIKI_V2_PREFIX + cache_variant(); GET/DELETE take engine; submit and run.py use cache_variant; three-way UI switch.
Controller gate after F+G+H: understanding suite 314 passed; services+routers+schemas 71 passed; node 12 pass; content.py/structure.py/prompts.py no diff vs HEAD; Python 3.11 compileall OK; Docker build OK (front end compiled and type-checked); container restarted, import gate OK; API serves three caches: default 15 pages (engine none = v1), engine=v2 15 pages, wiki_type=functional 49 pages.
E2E run 5 started: slice2-functional (dirs tasks,goals,auth,account,en-us), new image (waves C-H + output headroom).
E2E run 5 (slice2-functional, new image) COMPLETED in 205 s: 57 pages, 31 use cases (27 command, 4 query; 20 of 31 with >= 2 steps), 247 rules, phrase_errors 0, templates_used 50 (was 113), removed_sentences 18. Capabilities now split: Tasks, Goals, Auth session, Account deletion, Owner setup. Titles from catalog texts ("Delete task", "Change password", "Accept proposed plan", "Delete my account"). Feature pages: 270-510 words with 24-59 links (was mostly links). Evidence: experiment-evidence/umwelt-os/slice2-functional_*.
Findings of run 5: (1) trigger by word overlap mis-assigns client calls: createTask -> "Load current task", updateGoal -> "Retry", fetchGoals -> "New goal"; the wrong trigger becomes the title; (2) actor bullets repeat the same two citations; (3) some capability names are entity names ("AuthSession", "Owner"); (4) a message text shown as a screen label.
- Ruling (FA-UC change, author): a trigger candidate for a client-call entry must share a verb with the call (HTTP method class, first word of the client function, path words after a parameter); the use case title comes from the client function's name, not from the trigger — cost if wrong: a real trigger whose label uses an unlisted verb is reported "trigger not found in code" (honest gap instead of a wrong label).
Fix wave J dispatched (Haiku): fix-wave-j-brief.md (fn_usecases.py trigger/title, fn_pages.py actor bullets).
Owner instruction (20:16): one wiki; everything merged into the same wiki, not separate.
- Ruling: the functional pages are appended to the repository's single wiki cache under one parent section "Functional Specification" (ids fn-*); the code part is whatever engine v1 wrote and is never rewritten by the functional run; DELETE with wiki_type=functional strips only the functional part; the UI switch is removed; engine v2 developer wiki stays in its own file, reachable only by URL parameter (experiment) — cost if wrong: regenerating the code wiki (delete + generate) drops the functional part until it is generated again.
Fix wave I dispatched (Haiku): merge_functional / strip_functional / has_functional in io.py, run.py save step, submit, router, page.tsx.
Open after run 5: findings (3) and (4), to look at after the next rerun.
Run 5 meter: 100 calls, 113,203 tokens in / 47,227 out; extraction 8 calls (63 cache hits), partial_files 0 (was 1; output headroom works), phrase_errors 0. brief.capability 21 calls for 7 capabilities (3 votes each).
- Ruling (FA-BRF-12 change, controller edit in brief_naming.py): when the three name votes do not reach the 0.4 consensus but the medoid shares a word with another vote, its name is kept, confidence inferred, the open question stays; votes with no common word still fall back to the group hint (AC-72 test unchanged, new test test_loose_consensus_keeps_a_model_name) — cost if wrong: an inferred capability name that only one vote fully supports is shown (flagged by the open question).
Open: capability OTH ("Account", preferences/export calls) got a description about goals; AUT and AUTH are two capabilities for one area (entity group vs route-prefix group). To check after the next rerun.
Fix wave J: DONE_WITH_CONCERNS (CALL_VERBS, verb-compatible trigger, title from client function name, no citation on actor bullets; 8 new tests). Changed assertions: test_und_fixwave_d.py:202 "Delete task" -> "delete task" (J3); test_und_fixwave_f.py:84 "- MANAGER " -> "- MANAGER\n" (J4).
Fix wave I: DONE_WITH_CONCERNS (merge_functional / strip_functional / has_functional, functional save merges into the default cache, GET null without functional part, DELETE wiki_type=functional strips only, UI switch removed; WikiTreeView renders subsections recursively so the "Functional Specification" parent needs no UI change). Deviation accepted: a "Code Wiki" section is added only for base pages not reachable from the base's root sections. Concerns: a v1 regeneration overwrites the file and drops the functional part (accepted in the ruling above); strip returns []/{} where the base had None.
Controller gate after I+J+naming edit: understanding suite 323 passed; services+routers+schemas 79 passed; node 8 pass; v1 engine files no diff vs HEAD; Python 3.11 compileall OK; Docker build OK (type check passed); container restarted; import gate OK. Stale deepwiki_fncache_ file removed (identical copy in evidence as slice2-functional_wiki.json).
E2E run 6 started: slice-v1-proof (original engine, request without experiment fields). After it: restore the owner's v1 wiki, then run 7 slice functional (merge check).
E2E run 6 (slice-v1-proof, original engine, new image) COMPLETED in 270 s: 12 pages, no empty page, cache engine=None wiki_type=None, 13 model calls all claude-haiku-5-5 (0 other). The cache it replaced was byte-identical to v1-baseline (owner's original). Evidence: experiment-evidence/umwelt-os/slice-v1-proof_*.
Owner's v1 wiki restored to the default cache. E2E run 7 started: slice3-functional (merge into the owner's wiki).
E2E run 7 (slice3-functional, merge into the owner's v1 wiki) COMPLETED in 131 s: cache has 72 pages = 15 code pages byte-identical to the owner's v1 wiki + 57 functional pages; rootSections = 9 original + fn-root ("Functional Specification": System 1, Features 8, Use Cases 27, Business Rules 6, Lifecycles 7, Test Scenarios 7, Open Questions 1). 31 use cases; client-call titles now "Edit goal", "Create strategic goal", "Mark task state", "Delete task", "Accept proposed goal plan", "Submit task form" (create task). Capability names business-worded (7/7). 89 calls, 90,517 in / 30,600 out, phrase_errors 0, templates_used 42.
UI check (browser, localhost:3000): one wiki, sections tree shows the 9 code sections then Functional Specification with its 7 subsections; feature page "Owner task management" renders (headings What It Is For / Who Uses It / Use Cases / Screens / Rules / Traceability). Screenshot: experiment-evidence/umwelt-os/ui-merged-wiki-feature-page.png.
Full repo size (probe): 3,047 files in the snapshot, 1,435 sent to the model, 3,508,668 source tokens.
E2E run 8 started 20:35 detached: full-functional (whole repo, merge into the owner's wiki; previous cache copied to evidence as _previous-cache-before-full-functional.json). Log: scratchpad full-functional.out, timeline in evidence.
Accuracy audit dispatched (Opus, read-only): slice3 functional pages + slice-design pages vs source at 31d120c -> experiment-evidence/umwelt-os/accuracy-audit-slice.md.
Accuracy audit (Opus, 19 pages, 436 statements) -> experiment-evidence/umwelt-os/accuracy-audit-slice.md. Functional (16 pages, 299 statements): correct 56 %, wrong 21 %, unsupported 1 %, vague 23 %; citations OK 168 / near 45 / wrong 63 / none 23. Developer v2 (3 pages, 137): correct 66 %, wrong 9 %, vague 20 % — NOTE these developer pages are from run 3 (before waves C and D); to be re-audited on a fresh v2 run.
Worst errors: lifecycle "no state changes" for Task; accept plan / create / delete "No change to data", "No exception"; login rule 12–128 taken from recovery.py; router prefix "not stated" (old page). Worst gaps: no Goals rules page; no Edit task use case; task field limits, conflict handling (409 stale_revision), permissions, side effects absent.
Cause read from the extraction cache (controller): facts exist (schemas.py 22 rule.validation, public.py 28 rule.guard + 8 data.effect) but the call graph stops at the route handler: `public.create_task` from routes.py resolves to routes.py::create_task itself (same-file same-name rule) and is dropped; calls_exact 0 / inferred 434 / ambiguous 33 / unknown 1297. Schema classes are used as parameter types only, so their validation facts hang on no function. Templates assert absence when the walk is empty.
- Ruling (FA/GA change, author — PC-5 call resolution): import tables parsed from source by plain code (Python and TS/JS); a call through an imported module or symbol resolves to that file's function (exact) before any name-based rule; an import that resolves to a snapshot file but has no such function is unknown (never falls back to same file) — cost if wrong: an import form the regex does not parse leaves the call on the old rules (no worse than today).
- Ruling (type use): the classes a function mentions (imported or same file) attach their validation/guard facts to that function's walk — cost if wrong: a schema mentioned only in a response type adds its validation rules to the use case.
- Ruling (no absence statements): an empty subsection is not printed; a use case with < 2 main-flow steps or a truncated walk ends with one "coverage incomplete" line — cost if wrong: a reader cannot tell "none" from "not found" (the line covers the second case).
- Ruling (write sniffers): plain-code idiom table (session.add / delete, insert/update/delete(X) in execute, objects.create, prisma.x.create…) adds inferred data.effect facts the extraction missed — cost if wrong: an effect on the wrong entity when a variable is reused.
Fix wave K dispatched (Sonnet, hard, multi-module): fix-wave-k-brief.md -> fix-wave-k-report.md. Acceptance measured offline on the real extraction cache.
Open after the audit, not in wave K: one client call used by two triggers gives one use case (Edit task vs Mark task state); auth spread over three capabilities; developer-page gaps (authorization layer, commit path).
2026-12-10 09:37 session resumed. Found: container exited (255) overnight, E2E run 8 (full-functional) died in extraction at 578 of 1,435 files cached; wave K worker stopped mid-way (imports.py + graph/model/understand/parsers edited, no tests, no report; suite still 323 passed).
Container restarted (same image: waves C–J, import gate OK). E2E run 8 restarted 09:38 (extraction continues from the cache; pages will use the pre-K algorithm — the run is kept for the extraction cache, final pages come from a rerun after wave K).
Fix wave K re-dispatched (Sonnet) with the partial state described; same brief.
Fix wave K: DONE_WITH_CONCERNS (341 passed, services 79; no existing assertion changed, golden unchanged). Found on resume: K1, K2, K6 done; K3 partial; K4, K5 missing — finished. Offline acceptance on the slice: calls exact/inferred/ambiguous/unknown 0/436/43/1298 -> 122/335/22/1298; routes.py -> public.py edges for tasks and goals; POST /api/v1/tasks has TaskCreate checks + Task create write; DELETE has the soft-delete update; Goals rules 22 (4 from schemas.py); login rules 207+ -> 18, none from recovery.py; 0 of 60 pages contain "found in code". K6 fix: extracted function ranges stop short, enclosing function falls back to the nearest earlier one; fact key effect:<path>:<line>.
Concerns kept open: guards of a class method not attached through type use (validators only); types found by identifier scan; ownerless validation facts still matched by input name.
Controller gate: 341 + 79 passed, v1 files no diff, py3.11 compile OK, image built, container restarted, import gate OK.
Run 8 observation: 33 calls/min but only ~3 new cached files/min (578 -> 648 in 22 min): the remaining files are large (many chunks each) or partial (not cached). Run 8 restarted 10:01 on the wave K image (cache 648 files).
E2E run 9 (slice4-functional, wave K image) COMPLETED in 143 s: 31 use cases, steps histogram 1:3 2:9 3:3 4:11 5:3 6:2 (was 9 single-step), rules per capability TAS 31 / AUT 28 / GOA 22 / ACC 17 / AUTH 9 / OWN 7 / GEN 133, calls_exact 122, 0 "found in code" on pages, phrase_errors 0. Create-task use case now has the schema checks, the Task create write and the goal progress recalculation. Evidence: slice4-functional_*.
New defects on that page: use case filed under Goals (UC-GOA-02, "The system updates Goal"); screen label is a message text; trigger "action handle submit"; 16 checks in one sentence with raw keys; list repr in a calculation step; `shows ""`; 133 rules in GEN.
- Ruling (FA-UC/FA-BR presentation, author): capability = owner of the first entry; goal = first shallow write, later writes are side effects; screen label from title/route/component name only; unlabeled trigger worded "submits <screen>"; checks collapse to one "validates the request" step, each check listed once under rules/exceptions with deterministic wording per constraint type; rules without capability go to the capability whose walks pass through the rule's file — cost if wrong: a use case whose first write is bookkeeping (audit row) gets that entity as its goal.
Fix wave L dispatched (Sonnet): fix-wave-l-brief.md. Run 8 (full repo) restarted 10:05 on the wave K image, still extracting.
Cause of the slow cache growth: extract.py did not cache any record marked partial, which includes files cut at max_chunks and files with a salvaged truncated answer — the largest files were re-extracted on every run.
- Ruling (GA extraction cache, controller edit in extract.py `_cache_write`): only records with a failed or empty range, or degraded, stay out of the cache — cost if wrong: a truncated answer that a retry would have completed stays truncated until the file changes or the prompt version is bumped.
Patched into the running container by docker cp of extract.py only (wave L is editing other files of the package; no image build until it reports). Run 8 restarted 10:09.
Fix wave L: DONE_WITH_CONCERNS (354 passed + services 79; golden unchanged). GEN rules 133 -> 79; create-task use case UC-TAS-02 with Side effects: Goal; trigger "submits Task form"; validation wording ("Title must be between 1 and 500 characters long"); 0 pages with list repr / `shows ""` / raw keys. Changed assertions: test_und_fn_phrase.py::test_rule_statements (BR-ORD-02 = fact message), test_und_fn_usecases.py::test_check_steps_merge_over_12 (3 check steps + 14 exceptions). Concerns: L2 cause not reproduced (guard added); check wording differs from the brief; capability of a client call without provider entry chosen by entity ownership; guards from `except X` handlers read oddly.
E2E run 10 (slice5-functional, wave L image) COMPLETED in 140 s: 31 use cases, steps histogram up to 9, rules per capability AUT 53 / GOA 42 / TAS 31 / ACC 23 / AUTH 9 / OWN 7 / OTH 3 / GEN 79, phrase_errors 0. Evidence: slice5-functional_*.
Full-run diagnosis: a single-file probe in the container extracts fine (7 calls, not partial). The run cached 1 file in 14 minutes because extract_all starts every file at once and the shared call limit serves them breadth-first, so no file completes until the end.
- Ruling (GA extraction scheduling, controller edit in extract.py `extract_all`): at most parallel_requests files in flight — cost if wrong: none on throughput (calls are bounded by the same limit); small files wait behind large ones.
Patched by docker cp + restart; run 8 restarted 10:33: cache 650 -> 660 in 2.5 min.
Round-two accuracy audit dispatched (Opus) on slice5 pages -> accuracy-audit-slice-round2.md.
Round-two audit (Opus, slice5 pages, 17 pages) -> accuracy-audit-slice-round2.md. Functional: statements 299 -> 633; correct 55.9 % -> 61.6 %; wrong 20.7 % -> 13.7 %; unsupported 0.7 % -> 0; vague 22.7 % -> 24.6 %; citations OK 56.2 % -> 68.2 %, wrong 21.1 % -> 8.5 %. Absolute wrong statements 62 -> 87 (pages carry 2.1x the content).
Round-one items: fixed E2, E5; partly E3, G1–G4, G6–G9; still there E1 (task lifecycle empty), E6–E9 (auth rules: 12–128 password on login, wrong messages, backoff), G5 (permissions).
New error classes: (1) shared error-mapping wrapper attributed to every handler (create task lists "not found"/"conflict"); (2) rules merged across classes by field name; (3) list length worded as text length; (4) conditional far writes stated as certain; (5) inverted guards and error codes shown as messages; (6) rules naming an operation they do not belong to / wrong capability via the file criterion; (7) one client call from two screens = one use case; (8) no permissions.
- Ruling (FA-BR/FA-UC, author): M1 merge key = Class.field; M2 collection limits worded as item counts by code; M3 an exception-mapping guard is kept only when its exception is raised on the walk; M4 writes in another component or behind a guard are conditional ("may"), never in the goal/title; M5 guard statement = code frame `Rejected with "<message>" when <condition>`, message verbatim, model words only the condition clause; M6 rule capability by walk, then type use, then same-component file, else GEN, and "applies to" list bounds what a rule may name; M7 one use case per (screen, trigger) group of a client call, max 4; M8 FastAPI Depends/Security guards parsed by code into auth.permission facts shown as preconditions — cost if wrong: M3 drops a real exception whose raise the extraction missed (the rules page still lists the raising guard); M4 marks an unconditional cross-module write as "may".
Fix wave M dispatched (Sonnet): fix-wave-m-brief.md. Not in M (open): task/goal lifecycles (status assignments are not extracted as transitions), login details (Origin/CSRF, backoff formula), UI recovery flows after a conflict.
Fix wave M: DONE_WITH_CONCERNS (370 passed + services 79 = 449; golden unchanged). All of M1–M8 implemented. Offline acceptance: login keeps only the 1-char password rule; "Milestones may contain at most 100 items"; create task has no step from the shared error wrapper, goal write "may", Preconditions "Requires workspace write"; PATCH tasks gives two use cases (checkbox, form); 27 auth.permission facts in the slice; GEN rules 79 -> 134 of 260 (looser file criterion removed). Deviations accepted: Rule.merge_key keeps its form (owner split done at attachment); `except X` facts never shown as own items; only non-throwing guards make a later write conditional; parsers route regex fixed for `@router.post("")`. Changed assertions: test_und_fn_phrase.py (2), test_und_fixwave_d.py (1), test_und_fixwave_l.py (1) — listed in fix-wave-m-report.md.
Extraction of the full repo complete in the cache (1,434 records; the 57 uncached are 56 files under 3 non-blank lines + 1 file).
Controller gate: 449 passed, v1 files no diff, image built, container restarted, import gate OK.
E2E run 11 (slice6-functional, wave M image) COMPLETED in 153 s: 32 use cases, 260 rules (GEN 134, TAS 41, AUT 31, GOA 20, ACC 16, OWN 9, AUTH 9), phrase_errors 0, failed []. Evidence: slice6-functional_*.
E2E run 12 started 11:52: full-functional on the wave M image (extraction from cache).
Round-three accuracy audit dispatched (Opus) on slice6 pages -> accuracy-audit-slice-round3.md.
Lifecycle defect read from slice6 pages (controller): three Task machines (one per entity fact), a "state" named `datetime.now(UTC)` (deleted_at), Goal has only the initial state, empty States/Diagram/Traceability parts. Source: status is a Python `Literal` alias (no enum fact from extraction) and is assigned from the request (`task.status = next_status`), so there is no transition table to extract.
- Ruling (FA-STM change, author): one machine per (entity, field) across all declarations; states from an enumeration found by plain code (Python Literal/Enum, TS union/enum) and matched by declared type or `<Entity><field>` name; a transition target that is not a plain value is not a state; assignment of a non-literal to a state field is recorded as "free assignment" and worded by code ("can be set to any of the states … no order between the states"); guards that mention the state are listed on the page; empty parts are not printed — no extraction prompt change, cache stays valid — cost if wrong: a field set from an internal variable (not the request) is described as freely settable.
Fix wave N dispatched (Sonnet): fix-wave-n-brief.md.
Round-three audit (Opus, slice6 pages, 18 pages, 592 statements) -> accuracy-audit-slice-round3.md. Correct 55.9 -> 61.6 -> 65.4 %; wrong 20.7 -> 13.7 -> 14.0 % (flat); vague 22.7 -> 24.6 -> 20.4 % (partly because rules moved to the unsampled GEN page: 96 of its 134 rules belong to one feature); citations OK 66.9 %, wrong 10.1 % (every "Requires …" line cites the api.ts wrapper).
Fixed since round two: list item limits, session rotation, several wrong messages (N3, N5, N7, N8, N9). Still there: branch-only steps shown on create (N1), "current password 12–128" from another class (N2 new form), goal effects on update/delete silent while create hedges with "may" (N4), UC-TAS-04/05 bodies cloned from the list page without the provider walk, actor "External client" on web-driven auth use cases, title labels crossed ("Milestone title" for task and goal title), false Inconsistency flag, lifecycles (wave N in progress), login details, UI recovery after 409.
- Ruling (next wave O, author): (1) rule capability criterion 3 (same component as the rule's file) restored, bounded by the applies-to list; (2) per-(screen, trigger) use cases of one client call share the provider-side walk — only trigger, screen and title differ; (3) a use case reached through a UI client call has the human actor of its screen, "External client" only for endpoints with no UI caller; (4) a guard or step inside a branch on a request field is shown with its condition ("when a plan is accepted") or dropped from use cases whose trigger cannot set that field — first cut: shown with the condition; (5) the citation of a permission precondition is the guard's declaration at the handler, not the client wrapper; (6) a field label travels to a schema field only through a binding on the same entity (no cross-entity label by field name) — cost if wrong: (1) puts a shared-component rule under the wrong feature again (bounded: it lists no use case it is not on).
Fix wave N: DONE_WITH_CONCERNS (381 passed + services 79; v1 files no diff). Task: 1 machine, six states in source order, initial inbox, no deleted_at machine; Goal: 4 states, initial active, state-dependent rules listed; sniffers: 2 data.enum, 4 state.assign, 1 inferred transition; no false positive on the slice. Changed: test_i12 (status field now has a default), golden state order = enum source order. Deviations accepted: enum lookup also by `<table>.<field>`; a literal in a constructor gives no fact.
Not met: Task free_in empty. Cause (worker, read from the cache): 16 of 226 Python functions on the slice have a recorded range that ends early (update_task 569-582, real body past 630), so calls after the recorded end are not in the graph (`_apply_task_patch` never on a walk). Same cause explains missing effects/checks on update and delete (audit N4, G4).
- Ruling (GA A1 / FA-SIG, author): function ends are repaired by plain code after extraction (indentation for Python, brace matching for TS/JS; only extended) and the added lines are scanned for calls; cached records stay as they are — cost if wrong: a wrongly extended range attaches a neighbour's calls (bounded by the next function's start).
Fix wave O dispatched (Sonnet): fix-wave-o-brief.md (O0 range repair, O1 rule placement, O2 shared provider walk, O3 actors, O4 branch qualifiers, O5 precondition citation, O6 label/ownership crossing).
E2E run 12 (full-functional, whole repo, wave M image) COMPLETED in 1,567 s (26 min; extraction from cache: 1,434 hits, 1 call). Cache now 265 pages = 15 code pages byte-identical to the owner's v1 wiki + 250 functional pages (cap functional.max_pages) under fn-root: System 1, Features 26, Use Cases 99, Business Rules 25, Lifecycles 73, Test Scenarios 25, Open Questions 1. Model: 25 capabilities, 456 use cases (99 as pages, rest as sections), 201 entities, 479 entries, 10 actors; calls exact/inferred/ambiguous/unknown 7,821 / 9,513 / 3,156 / 26,369. Meter: 994 calls, 2,287,552 in / 477,276 out, largest prompt 21,921 (rollup.repo; others <= 8,909); all claude-haiku-5-5; failed [], phrase_errors 0, templates_used 3,390, removed_sentences 157. Citations (check_citations.py): file exists 100 %, range valid 99.94 %, with line range 99.73 %, names supported 51.4 % -> full-functional_citations.json. Evidence: experiment-evidence/umwelt-os/full-functional_*.
Open from run 12: rollup.repo prompt 21.9K exceeds the small-context target (8K); 73 lifecycle pages are from the pre-N algorithm; templates_used is high (3,390 sentences) — to check after wave O. Rerun the full repo after wave O (about 26 min).
Fix wave O: DONE_WITH_CONCERNS (392 passed + services 79 = 471; no golden changed). O0: 25 functions extended on the slice, 157 calls added (update_task 569-582 -> 569-665, reaches _apply_task_patch); O1: GEN rules 134 -> 88; O2: split use cases share the provider walk; O3: human actor for endpoints with a UI caller, non-access dependencies dropped; O4: update/delete task show the Task update + conditional Goal update, qualified exceptions "(only when …)" last; O5: precondition cites the handler's guard; O6: Inconsistency flags 11 -> 0, "Task title", no bound bleed on login/setup. Changed assertions: test_m2_collection_bounds_count_items ("Goal milestones may contain at most 100 items"), test_ui_only_rule_and_gen_capability (a single layer is not an inconsistency).
Concerns kept open: UC-GOA-05 trigger (file has no ui.screen fact); branch qualifiers for Python indentation only; TS scan has no regex-literal handling; auth endpoints with no UI caller stay "External client".
Controller gate after N+O: 471 passed, v1 files no diff, py3.11 compile OK, image built, container restarted, import gate OK.
E2E run 13 started 12:49: slice7-functional (waves N+O image).
E2E run 13 (slice7-functional, waves N+O image) COMPLETED in 135 s: 56 functional pages, 32 use cases, 189 steps, templates_used 53, phrase_errors 0, failed [], 85 calls (113,486 in / 31,627 out). Task lifecycle page: six states in order, inbox initial, free assignment in "Mark task state" and "Update a task from the task form", state rule "completed_at is only valid for a done task"; five lifecycle pages (was seven). Evidence: slice7-functional_*.
Seen on that page: the same citation repeated on every state bullet; a rule line ends with "states: complete, completed, done" (slot list leaked). Minor, open.
E2E run 14 started 12:53: full2-functional (whole repo, waves N+O image). Round-four audit dispatched (Opus) on slice7 pages -> accuracy-audit-slice-round4.md.
Round-four audit (Opus, slice7 pages) -> accuracy-audit-slice-round4.md. Main sample 798 statements: correct 63.8 % (65.4), wrong 15.4 % (14.0), vague 20.4 %; citations OK 68.2 %, wrong 5.0 % (10.1). Lifecycle group (5 pages, 54 statements): wrong 20.4 %. Catch-all sample (40 of 88 rules): 0 wrong, 13 vague.
Why wrong rose: update/delete/mark pages now carry the full server path (real checks, write step, goal effect are there) and with it 22 statements from internal guards that cannot fire on those paths; a slot list "complete, completed" leaked into state rules on 12 pages; two guard statements inverted (BR-TAS-26, BR-GOA-19); the free-assignment sentence overstates what the list screen can send.
Fixed since round three: precondition citations, title labels, false Inconsistency flags, non-access dependency as precondition, cloned use case bodies.
- Ruling (wave P, author; last algorithm wave before the spec is finalised): P1 no state-name list appended to a rule statement; P2 guard polarity read from the source line (`if <cond>: raise` gives the rejecting condition verbatim; an assert/require form gives the must-hold condition, negated by the frame) — the model words that condition and never chooses the direction; P3 free-assignment sentence says what the server accepts and that a screen may offer fewer values; P4 guards deeper than one call below the handler inside a function reached by three or more entries are "internal checks": listed in one collapsed line with their rule ids, no exception item, no test row — cost if wrong: P4 hides a user-facing rejection raised in a shared helper (it stays in the rule catalogue).
Fix wave P dispatched (Sonnet): fix-wave-p-brief.md.
E2E run 14 (full2-functional, whole repo, waves N+O image) COMPLETED in 1,498 s: cache 265 pages = 15 code pages byte-identical to the owner's v1 wiki + 250 functional (System 1, Features 26, Use Cases 121, Business Rules 26, Lifecycles 50 (was 73), Test Scenarios 25, Open Questions 1); 462 use cases, 2,481 steps (was 2,261); calls exact 8,429 (was 7,821); 910 calls, 2,209,901 in / 469,958 out, all claude-haiku-5-5; failed [], phrase_errors 0, templates_used 3,384. Citations: file exists 100 %, range valid 99.95 %, names supported 50.7 %. Largest prompts: rollup.repo 21,655, rule.phrase 9,270 (both over the 8K small-context target). Evidence: full2-functional_*.
Fix wave P: DONE_WITH_CONCERNS (407 passed + services 79; no golden changed). P1: state list no longer offered or printed (cause: `completed_at` matched as `completed`, and the slot list was echoed by the model); P2: new guards.py reads the guard's source form — 159 guard facts reject / 0 hold / 10 unrecognised on the slice; BR-GOA-19 prompt direction was FALSE before, now "rejected WHEN TRUE: not set(...).issubset(...)"; P3: "The server accepts any of the states above … A screen may offer fewer values." + "Mark task state (Task list) sends: done, todo" (task-list.tsx:349); P4: exceptions create task 10 -> 5, delete 9 -> 4, mark 15 -> 11, update 15 -> 11, one "Internal checks" line. Worker's addition accepted: a guard whose message quotes a request field stays an exception.
- Ruling (P4, controller edit in fn_usecases.py `_internal_check` + one test): a guard of class authorization, or whose message/code carries an access word (CSRF, origin, forbidden, unauthorized, permission, credential, password, sign-in, session), is never an internal check — the worker found the user-visible 403 "CSRF token is invalid" moved to internal checks on login — cost if wrong: an internal session-consistency guard shows as a user exception.
Controller gate after P: 487 passed, v1 files no diff, py3.11 compile OK, image built, container restarted, import gate OK. E2E run 15 started: slice8-functional.
E2E run 15 (slice8-functional, wave P image) COMPLETED in 125 s: 56 pages, 32 use cases, 189 steps, templates_used 51, phrase_errors 0, failed [], 83 calls. BR-TAS-26 now "Rejected when no goal is specified and no non-deleted task with the given identifier exists" (was inverted); no "complete, completed" on any page. Evidence: slice8-functional_*.
E2E run 16 started 13:32: full3-functional (whole repo, wave P image, final algorithm). Round-five audit dispatched (Opus) on slice8 pages -> accuracy-audit-slice-round5.md.
Regression found in run 15 (slice8): 20 rules "could not be worded" (0 before wave P). First guess (state word of another entity) was wrong: the count moved 20 -> 16 -> 2 between runs. Diagnostic log added (fn_phrase.py, `rule.phrase refused …`): with the source lines in the prompt (P2) the model writes clauses that use numbers, quoted literals and state words of those lines ("longer than 128 characters", `not "disabled"`), which the slot check refused because the allowed tokens came from the recorded message/condition only.
- Ruling (FA-UC-08 for guards, controller edit in fn_phrase.py `_phrase_batch`): numbers, quoted literals, state and role names found in the source lines shown for a guard are allowed in its clause; the prompt tells the model to use a status word only when it is in those lines — cost if wrong: a number of a neighbouring line (within 5 lines) passes the check.
Aborted: run 16 (full3) was stopped by the container restart; its partial evidence and the diagnostic slice runs 9–11 were deleted from the evidence folder.
Controller gate: 487 passed, v1 files no diff, image built, container restarted, import gate OK. E2E run 17 (slice12-functional): 0 "could not be worded", 3 refused clauses (numbers derived from constants; message kept). E2E run 18 started 13:48: full3-functional (whole repo, final algorithm).
Note: the round-five audit reads slice8 pages (with the 20 unworded rules); its vague share overstates the final state.
Round-five audit (Opus, slice8 pages — before the slot-check fix) -> accuracy-audit-slice-round5.md. Main sample 747 statements: correct 65.5 %, wrong 6.3 % (15.4), vague 28.0 % (20.4); citations OK 490 / near 146 / wrong 42 / none 69. Method note of the auditor: raw-code conditions, "could not be worded" and "Internal checks" lines count as vague; under round four's reading wrong would be 8.0 %. Lifecycle group: wrong 20.4 -> 11.5 % (Task and Goal pages have no error; the rest is on the two account-deletion pages). Catch-all sample: 0 wrong, 16 vague. No inverted "Rejected … when" remains; all state names valid.
The fall in wrong statements is mostly deletion, not correction: the "Internal checks" line hides rejections a user can trigger (BR-TAS-50 goal link missing or foreign, BR-GEN-72 goal not found, the 401 on change password), calculation rules are empty, 20 rules unworded (fixed after this audit: run 17 has 0).
- Ruling: algorithm waves stop here. Remaining error classes go into the spec as limits and open points: reachability of a guard per entry point (not per helper), order of checks and which message wins, what the client sends, calculation formulas, client mapping of errors to UI texts, actor and intent, cross-module invariants — the first five are plain static analysis the product's graph and packs can do; the last two are not in the code.
E2E run 18 (full3-functional, whole repo, final algorithm) COMPLETED in 1,451 s: cache 265 pages = 15 code pages byte-identical to the owner's v1 wiki + 250 functional (System 1, Features 26, Use Cases 121, Business Rules 26, Lifecycles 50, Test Scenarios 25, Open Questions 1); 462 use cases, 2,481 steps; 895 calls, 2,670,911 in / 440,665 out, all claude-haiku-5-5; failed [], phrase_errors 0, templates_used 2,706 (was 3,384); unworded rules on rules pages 139 (was 244); 0 "found in code"; 230 "Internal checks" lines. Citations: file exists 100 %, range valid 99.94 %, names supported 48.8 %. Largest prompts: rollup.repo 22,001, rule.phrase 11,937 (grew with the source lines of P2). API serves 265 pages. Evidence: full3-functional_*. Browser not re-checked after this run (last browser check: run 7).
FA v1.2 and GA v1.2 drafted in EN (uncommitted): FA-SIG-05..09, FA-LBL-06..08, FA-UC-09..21, FA-RUL-06..12, FA-STM-03..07, FA-PRF-09..11, AC-84..99, §8 (proposed D-37, D-38, Q-FA-1..6), Appendix A rules 4–6 and A.2 results; GA §2 rules, §11 output limit and one tree, Appendix A.1/A.2. VI not synced (waits for owner approval of EN). Not done: fresh engine-v2 developer wiki run and re-audit.
Owner (14:19): EN of FA v1.2 / GA v1.2 approved; fix the remaining weaknesses too.
- Ruling (wave Q, author): Q-A a guard is dropped from a use case only when the entry's call site proves it unreachable (argument omitted/None/literal, size test against a literal collection); otherwise it is an exception; "Internal checks" only for message-less invariant asserts — replaces the depth-and-entries heuristic of wave P (FA-UC-21); Q-B actor ladder: role subjects, "Signed-in user"/"User with <subject> access" from an access guard, "Visitor" for browser endpoints without sign-in, "External client" last; Q-C UI text of an error found by code literal near a translation key in the screen's files; Q-D calculation statements built by code from the source expression; Q-E prompts cut by tokens (rule batches, roll-up in levels); Q-F one repair call for refused clauses naming the offending token — cost if wrong: Q-A leaves unfireable guards as exceptions again (the round-four state for those lines); Q-C attaches a UI text of a neighbouring error within 6 lines.
Fix wave Q dispatched as two parallel workers on disjoint files (Sonnet): fix-wave-q1-brief.md (fn_usecases/fn_pages/…: A, B, C), fix-wave-q2-brief.md (fn_phrase/fn_rules/rollup/llm: D, E, F); common part fix-wave-q-common.md.
E2E run 19 (slice2-design, engine v2 developer wiki, wave P image) COMPLETED in 174 s: 15 pages (overview, architecture, key_flows, configuration, 6 component pages, 5 index pages), engine=v2, stored in the v2 cache file (the repository's wiki is not touched). Developer-page audit dispatched (Opus): v2 pages vs the original engine's pages (slice-v1-proof) -> accuracy-audit-developer-v2.md.
Developer-page audit (Opus) -> accuracy-audit-developer-v2.md. Engine v2 (7 pages, 774 units): correct 93.3 %, wrong 3.5 %, vague 2.5 %; citations about 158 OK / 24 near / 12 wrong of 195. Original engine (6 pages, 387 units, about 122 on the requested subjects): correct 95.3 %, wrong 0, but three of its pages describe other modules under titles that promise tasks/goals/auth; no goal routes, no write routes, no commit path. v2 errors: invented diagram edges, invented identifiers (error codes, job names, a facade), "function F does X" where another function does it, meta-text. Gaps of v2: module gating, task -> goal flow in Key Flows.
- Ruling (GA A9, author): validation removes a diagram edge between two known components/files/functions that no import or call backs, and a sentence whose code span names an identifier not found in the snapshot; meta-text and cut last lines are stripped — cost if wrong: a correct sentence naming a library symbol not in the snapshot is removed (bounded: tokens found in the page's allowed files pass).
Fix wave R dispatched (Haiku): fix-wave-r-brief.md (validate/writer/generated/context/engine_v2; disjoint from wave Q).
Fix wave Q1: DONE_WITH_CONCERNS (suite 517 with the other worker's tests; v1 files no diff). New reach.py, actors.py, ui_errors.py. A: guards dropped only when the call site proves them unreachable (idempotency checks gone from create task: key omitted at tasks/public.py:462; "more than 100 ids" gone where the caller passes `[task_id]`); BR-TAS-50, BR-GEN-72 and the 401 on change password are exceptions again; internal checks only for message-less asserts (one use case on the slice). B: actor ladder (login -> Visitor, task use cases -> User with workspace write access). C: only 1 of 181 exceptions got a UI text (429 on change password); the 409 conflict text sits 117-120 lines from the status test, the current-password raise (routes.py:671) has no guard fact in the extraction. Changed assertions: m8 actors, two wave P internal-check tests. Removed: "Any authenticated user" actor.
Open from Q1: MAX_EXCEPTIONS 15 now cuts live exceptions; reachability reads Python only; needs in fn_phrase.py (owned by Q2 until it reports): actor names out of the title/goal prompt, UC-GOA-01 step 4 wording.
Fix wave Q2: DONE (424 + 79; no assertion changed). New fn_calc.py: 12 of 13 calculation rules of the slice now code-built ("Completed at is `datetime.now(UTC)` when `payload.status == "done"`, otherwise `None`."); rule.phrase batches by tokens (largest prompt 11,937 -> 4,787); roll-up in levels (rollup.repo 22,001 -> 1,667 with rollup.group 7,902; rollup.component 8,903 -> 7,626 with parts 7,908) — measured offline on the whole-repo cache with synthetic summaries; one rule.phrase.repair call per batch for refused clauses (counters rule_repairs, rule_repairs_ok). Worker also edited fake.py (echo responders for the two new steps) — accepted. Not tried with the real model.
- Ruling (wave S, author): S1 guard sniffer for `if … raise/throw` forms the extraction missed (the current-password 403 has no fact); S2 UI text of an error follows the status flag/state name and error-key helpers; S3 generic actor words out of titles/goals; S4 exception cap 15 -> 25; S5 check-step wording keeps the guard's direction — cost if wrong: S1 adds guards for internal raises (more exceptions per use case, bounded by reach rule A and the cap).
Fix wave S dispatched (Sonnet): fix-wave-s-brief.md. Wave R (Haiku, developer validation) still running on disjoint files.
Owner (15:02): add mock screens to the feature pages; replace text by diagrams where possible — pages have too much text.
Checked: the front end renders raw HTML in Markdown (rehype-raw) and Mermaid 11; the cache has ui.field 363 / ui.action 600 / ui.text 820 / ui.screen 125 / ui.navigation 126 facts for the web app.
- Ruling (FA-SCR / FA-PRF, author): mock screen = low-fidelity HTML wireframe built by code from the screen's facts (title, hints, fields with control type and required mark, buttons), no model call, repository text escaped, an element table under it; diagrams all by code: sequence diagram per use case, exceptions as a table, feature map (actors -> use cases -> entities with C/R/U/D), screen navigation, ER diagram for Data, context map on the overview; paragraphs that repeat a table or diagram are removed — cost if wrong: a mock shows fields in source order, not in visual layout order; control types are a guess where the code hides them in a component library.
Wave T brief written (fix-wave-t-brief.md); dispatch after wave S releases fn_pages.py.

## Wave S: complete (DONE_WITH_CONCERNS) — report fix-wave-s-report.md
- Suites: understanding 461, services/routers/schemas 79. v1 diff empty.
- Slice (stub model): guards_sniffed 31, rules 261→289, exceptions 181→223 (max 22/use case, cap 25 cuts nothing), UI text on exceptions 1→11, routes.py:671 now UC-AUT-10 E10.
- Concern 1: status-only UI match is loose (any 409 guard gets the conflict text); 4 wrong on slice (UC-TAS-03/05 BR-TAS-46, UC-TAS-01 BR-TAS-23, UC-GOA-02 BR-GOA-10).
- Ruling: a status-only UI match is kept only when the use case has exactly one guard with that status; otherwise no UI text — a missing text is vague, a wrong text is wrong — costs some right texts on use cases with two same-status guards. Folded into wave T dispatch as T0.
- Concern 2: sniffer is line based (misses else branches, raises outside an if). Parked; note in FA as limit.
- S3/S5 checked by stub only; real-model check in the slice run after wave T.
- Wave T dispatched (Sonnet) with T0 added.

## Wave R: complete (DONE_WITH_CONCERNS) — report fix-wave-r-report.md
- Suites: understanding 461 (15 new in test_und_fixwave_r.py), other 79. v1 diff empty. New file page_checks.py; validate.py, generated.py, engine_v2.py edited. Two assertions changed in test_und_generated.py (|2|->|1|; fixture conf inferred->exact).
- Offline on 7 saved developer pages: diagram edges removed 5, identifier units removed 10 (7 invented names = audit WRONG 1, 7, 8), meta lines removed 8. Audit WRONG 2, 3, 4, 6, 9, 10 are claims, not reachable by validation. False removals 3 (2 from out-of-slice snapshot, 1 real: authorize_owner_write).
- Deviations accepted: R2 searches whole snapshot word index (page-files-only removed 90 mostly right units); R1 resolved call = exact, or inferred into caller's file / imported file, plus HTTP links and <=3 hops.
- Ruling: component diagram keeps no HTTP link edges — the existing fixture pins it and the edge check already accepts them in model diagrams — costs a thinner generated diagram; parked.
- Not verified: engine path with a real model; goes in the slice design run after wave T.

## Wave T: complete (DONE_WITH_CONCERNS) — report fix-wave-t-report.md
- Suites: understanding 476 (15 new), other 79. v1 diff empty. New fn_mock.py, fn_diagrams.py; edits fn_pages.py, parsers.py, understand.py, ui_errors.py, fn_usecases.py. Three assertions changed (listed in report).
- Offline slice: 9 mocks on 7 feature pages; diagrams 29 sequence, 8 flowchart, 5 ER, 0 navigation; prose words on use-case pages about -45 %; samples in experiment-evidence/umwelt-os/wave-t-samples/.
- T0 (my ruling "exactly one guard with that status") was WRONG: kept the two bad matches (single 409 guard each), dropped the right stale-revision texts of UC-TAS-05. UI text on exceptions 11 -> 6.
- Ruling (replaces T0): a client that tests only the status shows its text for every response with that status, so the count of guards is no signal. A status-only match is refused when (a) the matched test also names an error code that the guard does not carry, or (b) the matched line is outside the UI functions the use case reaches (or their direct UI callers; the screen file when no function contains the line). — why: (a) the client tells the cases apart by code, (b) the text belongs to another call — costs: a text that is semantically odd but really shown stays (correct by behaviour).
- Wave T2 follow-up dispatched (Sonnet): T0 replacement, actors of "Who Uses It" from use cases, entity names instead of brief sentences in diagrams, one primary button per mock.
- Security review finding (stored XSS): fn_pages.py:307 inserted a repository label unescaped into a page rendered with raw HTML. Fixed by controller: `no_html(_replacement(...))`. Check in the gate after wave U: suites, and that mock/diagram text from source is escaped (fn_mock uses html.escape — verify).

## Wave U: complete (DONE_WITH_CONCERNS) — report fix-wave-u-report.md
- Suites 481 + 79; v1 diff empty. UI text on exceptions 6 -> 11; rules (a)/(b) refuse nothing on the slice (unit tests only).
- Deviations accepted: translation key literal is not a code in (a); the use case's own screen component is in scope in (b); `_title` uses business name only when <=4 words and no final ".".
- BR-TAS-23 / BR-GOA-10 keep the 409 text: correct by behaviour (client tests status only). Stays.
- Next: gate (suites, py3.11 compile, build, restart, import), slice functional run with the real model.

## Gate after R+S+T+U: pass
- 560 tests (481 + 79), v1 diff empty, py3.11 compile OK, image built (docker-build-U.log), import OK.
- slice13-functional (real model haiku-5-5): completed 150 s, 71 pages (15 v1 + 56 functional), 32 use cases, 90 model calls, max prompt 4,532 tokens (rule.phrase), rule_repairs 3/3 ok, phrase_errors 0, guards_sniffed 31. Diagrams: 29 sequence, 8 flowchart, 5 ER, 3 state; 9 mocks.
- Browser (localhost:3000, feature "Owner goal and task management"): 4 Mermaid SVG rendered, 0 syntax errors, 4 mocks rendered. Screenshots slice13-feature-goals-browser.jpeg, slice13-feature-goals-mock.jpeg.
- Found in browser: (1) text inputs of the mock are invisible in the dark theme (site CSS removes input borders); (2) task form mock shows a Goal rule under Title and near-duplicate rules; a raw code "DueInstantOffsetRequired" as rule line; (3) "What It Is For" is still one dense paragraph of ~10 sentences.
- Ruling: mock controls drawn as bordered div boxes, not form elements — theme-proof — costs nothing. Field rules only from rules of the screen's own use cases, one per field and constraint kind, no bare code tokens. "What It Is For" cut by code to its first two sentences (rest is in tables/diagrams) — costs some summary detail.
- Wave V (Sonnet) dispatched for these; Opus audit round 6 dispatched on slice13 in parallel.

## Wave V: complete (DONE) — report fix-wave-v-report.md
- Suites 484 + 79; v1 diff empty. Mock controls are plain div/span; field rules only from uc.rules of the screen's use cases (real cause: rules have entity=None, so every rule on the same target passed), one per kind, no bare codes; cut_sentences on "What It Is For" (2) and overview purpose (3).
- Next: gate + slice14 (real model) + browser check; audit round 6 (on slice13) still running.

## Gate after V: pass; slice14-functional (real model)
- 563 tests, v1 diff empty, image built (docker-build-V.log), import OK. slice14: completed 169 s, 71 pages (15 + 56).
- Browser: 4 SVG, 4 mocks, 0 form tags in mocks; inputs visible in dark theme; Task form rules now only task rules; "What It Is For" = 2 sentences. Screenshot slice14-feature-goals-mock.jpeg.
- Open: the required mark `*` on Title (present in slice13) is gone in slice14 — likely came from a rule now filtered out. Check with audit findings.

## Audit round 6 (Opus, slice13) — accuracy-audit-slice-round6.md
- All elements 1090: C 71.5 %, W 6.6 %, V 21.6 %. Old element types (comparable, 791): C 69.8 %, W 7.2 %, V 22.6 % (round 5: 65.5 / 6.3 / 28.0).
- New elements C/W/U/V: exception rows 71/20/0/15; shown-to-user 7/1; sequence arrows 89/9/1/30; feature-map edges 43/1/0/9; ER attrs 39 C, relations 1 C 1 W; mock elements 41/2/0/2; mock rules 7/1/0/15; context map 9/0/0/6; sniffer rules 23/0/0/4; actor cells 12 C.
- Causes: (1) guard reachability per helper not per caller 28 W; (2) inner message instead of what the route returns 10 W; (3) sniffer guards attached by module 9 W; (4) test coverage column ignores existing unit tests 11 W; (5) account-deletion/owner lifecycles from string matches 7 W; (6) diagram/ER/mock items from names 6 W; (7) effects the create path never runs 4 W.
- Rulings for wave W:
  - (3) a sniffed guard joins a use case only when its function is on the use case's walk — bug fix, no cost.
  - (1) reach.py learns size bounds: an argument built as a collection display of k elements has at most k elements; a value passed through set()/dedupe has no duplicates; guards that need more / need duplicates are unreachable for that caller — costs: only these shapes, others stay.
  - (2) when the route handler catches the guard's exception type and raises another status/message, the exception row shows the route's result; an exception type no handler maps is shown as "unexpected error (500)" only if the walk proves no catch — else left as is.
  - (4) the tests page makes no "not covered" claim (same principle as no absence statements): the coverage cell lists tests found or stays empty — costs the gap list.
  - (6) mock: one control per label (field wins over button made from an aria label); required mark from the field fact or a required rule of the screen's use cases.
  - (5) lifecycle string-match pages: parked, goes to FA open points.

## Spec edits (controller, EN only, uncommitted)
- FA EN -> 1.3: FA-SIG-10/11, FA-UC-21 withdrawn, FA-UC-22..27, FA-SCR-02..06, §4.7 FA-DGM-01..08, FA-TST-02 edit, FA-PRF-04 edit + FA-PRF-12..14, FA-RUL-13/14, AC-100..115, Q-FA-1/6 updated, Q-FA-7..9. TODO: Appendix A.3 (round 6 + final numbers), Q-FA-3 update, check FA-UC-22 items 2-3 and FA-UC-25 against what wave W really delivered.
- GA EN -> 1.3: §3 roll-up rules, §10 checks, Appendix A.3.
- VI sync for both still to do (FA VI and GA VI are at 1.1).

## Wave W: complete (DONE_WITH_CONCERNS) — report fix-wave-w-report.md
- Suites 499 + 79; v1 diff empty. Two assertions changed (coverage wording; nullable FK cardinality).
- Offline slice: exception rows 223 -> 193; unreachable guards 8 -> 34 (16 caught by a catcher that does not re-raise, 8 uniqueness, 5 None/omitted, 4 size, 1 literal flag); test rows 301 -> 271.
- Audit items: cause 1 (reachability) 14 + rows 51-58 fixed, 5/7/10/18-20/41-44/50 not (data-dependent); cause 2+3 (route result / sniffer) 13 fixed, 21/23/59/60 (validator order), 30/34 not; "attached by module" was not the mechanism: the guard's exception is caught on the path. Cause 4 wording gone. Mock: 40, 46 fixed, `*` restored; 1, 48 not.
- New proof kind for FA-UC-22: a guard whose exception is caught on every path by a catcher that neither re-raises nor returns an error. Add to spec.
- Found and fixed by worker: regex with literal backspace bytes in fn_diagrams._nullable.
- Next: gate, build, slice15 functional + slice design (engine v2 with wave R checks), Opus recheck of the round-6 W list, full run.

## Gate after W: pass; real-model runs
- 578 tests, v1 diff empty, image built (docker-build-W.log), import OK.
- slice15-functional: completed 157 s, 71 pages. slice3-design (engine v2 with wave R checks): completed 169 s, 15 pages, citations 815/815 valid and grounded; removed by the new checks: identifiers 10, meta lines 12, diagram edges 0. Largest v2 prompts: write.page 14.2K, write.section 11.1K, plan.B 10.7K (over the 8K small-context target; open, GA).
- Running: full4-functional (whole repo, driver may hit the 10 min shell limit: if so, re-attach with the driver, it joins the task); Opus recheck of round-6 items on slice15 + developer pages on slice3-design -> accuracy-audit-slice-round6-recheck.md.

## full4-functional (whole repo, real model): complete
- 2,145 s; 265 pages = 15 v1 (byte-identical to v1-baseline) + 250 functional; 462 use cases; 1,127 calls, 3.24M in / 0.60M out; rule_repairs 293 (235 ok), phrase_errors 0.
- Largest prompts: rollup.component.part 7,908, rollup.group 7,870, rollup.component 7,626, brief.capability 7,508, brief.question 6,061, rule.phrase 5,931 — all under 8K.
- Diagrams: 415 sequence, 26 flowchart, 16 ER, 35 state; 72 mocks; 0 form/script tags in pages. guards_sniffed 1,138; controls_sniffed 1.
- Citations (check_citations): file exists 100 %, range valid 99.94 %, with line range 99.72 %.

## Recheck of round 6 on slice15 + developer slice3 (Opus) — accuracy-audit-slice-round6-recheck.md
- Main sample all elements: 1011 stmts C 70.5 / W 2.9 / V 26.6 (round 6: 71.5 / 6.6 / 21.6). Old types: 66.1 / 3.2 / 30.7. Exception rows 91: 69/9/0/13. Mock elements 43: 42/0/0/1.
- 72 W of round 6: 6 fixed, 30 removed (24 dropped guards all rightly removed), 11 vague, 25 still wrong; 4 new W (delete-conflict text on update goal page x2; two accept-plan rows that cannot fire).
- Lost facts: password-confirm rule not at the Confirm field; checkbox disabled condition; limits from the cut purpose text.
- Developer (3 pages, 398 units): C 93.0 / W 2.0 / V 4.8 (before 93.1 / 4.9 / 1.5).
- Ruling: stop fixing here — remaining wrong statements need data-flow or validator-order analysis (Q-FA-1, Q-FA-2, Q-FA-7); each further wave has cost more than it gained on the last two — costs 2.9 % wrong left in. Recorded in FA A.3.
- GA VI synced to 1.3 (+ recheck row added by controller in EN and VI). FA VI sync running; the recheck block at the end of FA A.3 was added to EN after its dispatch: verify VI has it.

## Close of this round
- FA VI synced to 1.3 (628 lines both, 247 table rows both); recheck block appended to VI by controller; FA-UC-05 "15" -> "25 (FA-UC-27)" in EN and VI.
- Translator's notes on EN left open: stale pointer in FA-PRF-10 to FA-PRF-01 wording; Appendix A rule (3) names a permission section the overview outline does not list; number format differs between FA VI (EN format) and GA VI (localized).
- Nothing committed. Live wiki cache = full4 (265 pages). v2 cache = slice3-design.

## Round 7 (user: "fix con lai chua sua dc")
- Ruling reversed by the owner: the "stop fixing" ruling of the recheck is withdrawn; the remaining items are to be fixed.
- Dispatched two Opus diagnoses (read only): fix-wave-x-diagnosis.md (functional: groups A1-A3, B1-B5, C, D, E, F, G, H, N, M) and fix-wave-y-diagnosis.md (developer v2: prompt budget, 8 W, vague). Controller rules the algorithms after they return; then waves X (functional) and Y (v2).
- Diagnosis Y returned (fix-wave-y-diagnosis.md). Rulings for wave Y (brief fix-wave-y-brief.md): IN = prompt cap 8000 in Settings.B with real-prompt test for page mode and plan.B packing; dotted names >=3 segments must exist in repo; declared-only events marked and out of external systems; exact duplicate sentence drop; meta patterns with code-span guard. OUT (no sound rule, known limits): function attribution, conditional-as-unconditional, enable/disable direction, "does not raise".
- Session ended mid-way: wave Y worker left partial edits (page_checks, validate, brief, context, model; no test file); diagnosis X wrote nothing. Both re-dispatched 21:06 (Y: Sonnet, told to audit the partial edits item by item; X: Opus, writes file incrementally).
- Owner goal: continue until no issue is left.
- FA EN+VI: FA-PRF-10 stale pointer fixed; System Overview outline now lists "Roles and Permissions".

## Wave Y: complete (DONE_WITH_CONCERNS) — report fix-wave-y-report.md
- Suites 586 (8 new in test_und_fixwave_y.py); v1 diff empty; image built (docker-build-Y.log), import OK. Two old pins updated (test_und_llm.test_budgets, q2 summarizer assertion).
- Finisher fixed: SyntaxError in writer._cut, circular import page_checks->writer, Y7 body-only duplicates.
- slice4-design (real model haiku-5-5): completed 166 s, 15 pages, 96 calls. Largest prompts: write.section 7,941, plan.B 5,696, write.page 4,873, repair 2,451 — all <= 8,000 (before 14.2K / 11.1K / 10.7K). Citations 980: file exists 100 %, range valid 100 %. Removed: identifiers 16, meta lines 16, sentences 39. No `tasks.emit` and no "provided material/text" left in pages.
- Open: Y6 covers producers only; identifier removals (16, was 10) not yet read for false removals -> Opus audit with the functional recheck.

## Diagnosis X returned (fix-wave-x-diagnosis.md, 675 lines) — rulings
- All "sound and cheap" and "sound but large" proposals are IN (owner goal: no issue left), split in two sequential waves on the same files: X1 (reachability, schema order, remaps: A1-a, A2, A3 label, B1a, B1b fallback, B2, B3, B4, B5, D-29, D-33) and X2 (C wording, D-1, D-37, E, F, G + one-hop, H1-3, N, M-a, M-b). Briefs fix-wave-x1-brief.md, fix-wave-x2-brief.md.
- Ruling: stored-data checks — a guard whose tested values come only from rows loaded from storage on the walk is shown in a separate table "Consistency checks on stored data", out of the diagram break arms, summaries and test scenarios; unproven origin stays a normal exception — why: replaces the large DB-CHECK bound proof (A1-b) and covers R3, 41-44 with one origin proof; the statement stays true (the check exists) and no longer claims a user can trigger it — costs: a stored-data guard that a user can in fact trigger through an earlier request (data written unvalidated) is shown as a consistency check.
- Ruling: A3 pre-empted guard = label "Normally pre-empted by E<n>", not dropped — no sound static proof (needs query predicates + row lock) — costs: the row stays, readers see one more line.
- Ruling: phase-like fields without a found order are listed as states without edges under one sentence "The order of these states is not determined from the code." — allowed absence statement because it qualifies a diagram.
- No sound rule, stays a known limit: removal of the conditional Goal effect on create (fresh id / stale progress); developer W on function attribution, conditional-as-unconditional, enable/disable direction.
- Dispatched: wave X1 (Sonnet); Opus audit of slice4-design -> accuracy-audit-developer-slice4.md. X2 after X1.

## Audit developer slice4 (Opus) — accuracy-audit-developer-slice4.md
- slice4: 395 = C 91.9 / W 2.0 (8) / U 0.3 / V 5.8 (slice3: 93.0 / 2.0 / 0.3 / 4.8). Of 8 old W: 4 fixed, 1 gone, 3 still; new W 5 (wrong caller/callee x3 total, reversed isAdminViewer, unconditional last_seen_at, GoalService as write path, invented multi_workspace_enabled condition, over-general outcome list).
- Regression of wave Y: 9 broken-text spots after code removals (orphan Sources lines, empty cell, fragments); 20 true statements missing vs slice3 (4 look code-side, 16 model rewording; unprovable, no removal log).
- Ruling: wave Y2 (Haiku; page_checks/validate/writer/engine_v2 only): tidy pass after removals; 2-segment dotted names must exist as written or as attribute of the named thing; call-pair check by body text two levels (keep when range unknown); more meta patterns; removal log in run report — costs: call-pair check can drop a true sentence when the call goes deeper than two levels.
- Dispatched Y2 in parallel with X1 (disjoint files).

## Wave X1: complete (DONE_WITH_CONCERNS) — report fix-wave-x1-report.md
- Suites 637 (32 new in test_und_fixwave_x1.py); v1 diff empty; no_html count 1.
- Offline slice: items 18, 19, 20, 30, 33, 34, 39, 49, 29 fixed; 41/42, 60/R4, 21/23/59, 61 labelled; 43/44 NOT (origin proof misses the loop over loaded rows); 50, R3 not exercised. Exceptions 193 -> 214 (new validator rows, shown with status 0); UC-ACC-03 7 -> 1 rows (B5).
- Controller checked UC-ACC-03 in source (core/auth/routes.py callback): every failure returns a prebuilt 303 to an error location -> removal is right but the visible outcome is lost.
- Rulings added to X2 (items 9-13): validator rows get the framework validation status (422, or app-level remap), never "0"; validators of non-parameter types are stored-data checks; loop variable over loaded rows is stored (43/44); D-29 action rendered in the Result cell of its row or not at all; Swallow whose handler returns literal 3xx + location becomes one row "Redirect to <location>" — costs: one summary row instead of per-check rows.
- Dispatched X2 (Sonnet), Y2 (Haiku) still running.

## Wave Y2: complete (DONE_WITH_CONCERNS) — report fix-wave-y2-report.md
- Suites 640 (22 new in test_und_fixwave_y2.py); v1 diff empty.
- Deviations accepted: orphan citation = citation with no prose above it (literal paragraph rule removed 174 good citations); call verb must start the gap between the two names.
- NOT proven: none of the 9 broken spots is fixed on the saved pages (the fix is in the sentence cutter, which runs before saving); "fails without the change" not observed. Verify on the real run: removed_units log + Opus read for fragments. Check the removed `AcceptPlanButton.onClick` sentence.

## slice5-design (real model, after Y2): completed 156 s, 15 pages, 94 calls
- Largest prompts: write.section 7,947, write.page 6,137, plan.B 5,595 (all <= 8,000). Citations: file exists 99.89 %, range valid 100 %.
- removed_units 42 (meta 22, identifier 18, duplicate 2). Controller read all 42: right removals include invented `authorize_owner_write`, `read_deletion_operation_by_receipt`, `reconcile_goal_count_guard` (grep: not in repo) and leaked fact keys (`ui.action:*`, `auth.*`, `table:*`). Wrong: path-like span `src/modules/` (real sub-path); three sentences with a fact + a meta clause removed whole; two logged units cut mid-word; dotted config-key table rows (to be decided from descriptor files).
- Ruling: clause-level meta removal (only the meta clause goes); path spans accepted as whole-segment sub-paths; raw pre-check page text stored in the run report — costs: a meta clause glued without one of the listed separators still takes its sentence.
- Dispatched Y3 (Haiku). X2 (Sonnet) still running.

## Wave Y3: complete (DONE_WITH_CONCERNS) — report fix-wave-y3-report.md
- Suites 671 (17 new). Of the 42 slice5 removals: right 28, wrong-now-fixed 8, wrong-not-fixed 6 (`ui.action:` prefix spans, 1 judgement case).
- Real cause of the "fragments": the writer's output is cut at its output limit and `writer._guarded` keeps the unfinished tail; the checks then removed the tail. Not a splitter bug.
- Ruling: on a length stop, one continuation call (last 1,500 chars, same cap), then cut back by code to the last complete unit; never keep an unfinished tail — costs one extra call per truncated section and, when still unfinished, the tail of the section.
- Ruling: a code span `<fact kind>:<name>` is rewritten to `<name>` and checked as a name; fact block rendered as columns so the prefix is not copied.
- Dispatched Y4 (Haiku).

## Wave Y4: complete (DONE_WITH_CONCERNS) — report fix-wave-y4-report.md
- Suites 703 (20 new, 14 seen failing first); v1 diff empty; extraction prompt hash pinned unchanged.
- Accepted: one line in llm.py (`write.continue` role = writer); fact columns done in writer.py; last-segment strip of kind prefixes.
- Limit: the LLM seam returns no stop reason (it lives in api/chat/_stream.py, an owner file that is not to be touched), so "stopped at the limit" is a token-count heuristic; the code-side cut to the last complete unit (b) works without it. Verify on the real run: `truncated_tails`, `write.continue` calls, no unfinished tails on pages.

## slice6-design (real model, after Y3+Y4): completed 167 s, 15 pages, 98 calls
- Largest prompts: write.section 7,965, write.page 6,599, plan.B 5,698. Citations: file exists 100 %, range valid 100 %. truncated_tails 5; no unfinished tail and no empty section on pages (index pages are headings by design). pre_check_pages stored (15).
- removed_units 59 (identifier 31, meta 24, tidy 3, duplicate 1). Most identifier removals are true statements carrying a synthesized fact key copied from the fact block.
- Ruling: fact block shows real tokens only (a key is real only if it occurs as written in the cited file); a leftover fact key in a page is rewritten (parenthetical dropped / table cell -> real name or "—" / "a check in `fn`") instead of removing the unit — costs: "a check in fn" is less specific than the invented name.
- Dispatched Y5 (Haiku).

## Wave X2: complete (DONE_WITH_CONCERNS) — report fix-wave-x2-report.md
- Suites 729 (40 new in test_und_fixwave_x2.py); v1 diff empty; no_html count 1. All 13 items done.
- Accepted deviations: one-hop caller from-sets joined by union (correct: any caller can be the origin); universe of states without an enum = states the code names; heading "Field Limits".
- Not exercised on the slice: `x is None` wording; navigation diagram (3 edges found, none from a feature screen of the slice) -> check on the whole-repo run.
- Note: brief cache missed in the replay (key changed by other edits) -> real run re-asks the brief.

## Wave Y5: complete (DONE_WITH_CONCERNS) — report fix-wave-y5-report.md
- Suites 729+11; replay on slice6 pre-check pages: of 31 identifier removals 30 kept by rewrite, 1 removed wrongly (config key without function).
- Concern: some rewrites read oddly ("runs `ProposalReview`"). Ruling (wave Y6, Haiku): last real segment first; UI action -> the "<label>" action in <component>; call-verb object -> "the handler in fn"; else drop span or unit — costs: less specific text.
## slice16-functional (real model, after X1+X2): completed 147 s, 71 pages; 0 form/script tags, no status 0; 12 pages with the stored-data table; 4 Field Limits tables; redirect row on the Google callback; "pre-empted" label present; no ANY edges. Opus audit round 7 dispatched -> accuracy-audit-slice-round7.md.
- 2026-12-10 23:55: Y6 worker and audit round 7 stopped by the account's 5-hour rate limit. Y6 left tests + partial code (suite 3 failed / 743 passed); audit wrote only its header.
- 2026-12-11 09:59: both re-dispatched (Y6 finisher Haiku; audit round 7 Opus, writes incrementally).

## Wave Y6: complete (DONE_WITH_CONCERNS) — report fix-wave-y6-report.md
- Suites 746 passed; v1 diff empty. 34 rewrites in replay.
- Open (owner stopped new waves 2026-12-11): generic last segment gives poor span (`shell.sign.out` -> `out`); 4 invented label keys kept because every segment is an ordinary word in the cited file; UI-action rewrite never fires (fact has label_key, not label); rule 6 has no verb test. Y6 not built into the image and not run with the real model.

## Audit round 7 (Opus, slice16 vs slice15) — accuracy-audit-slice-round7.md
- All elements: 1011 C70.5/W2.9/V26.6 -> 1064 C72.8/W1.9 (20)/V25.3. Old types: 719 C66.1/W3.2/V30.7 -> 785 C70.6/W2.5/V26.9.
- 83 old items: fixed 15, removed rightly 42, now vague 14, still wrong 3 (50, 61, R3), changed still wrong 8, removed-but-real 1 (item 36 filters break arm). New W 10.
- Remaining W causes: create-task goal effect (5), UI text copied across use cases (5), inner/remapped message (6), stored manifest bound (2), query check filed as stored (1), "or repeat" after dedupe (1); deletion phase lifecycle lists only `complete`.
- Owner (2026-12-11 10:04): "xong in kết quả review và stop" -> round closed, no new wave. Nothing committed. Y6 not in the image.

## Round 8 (owner 2026-12-11 10:49: "làm tiếp còn lại và report cho tôi")
- Rulings from audit round 7: wave X3 (Sonnet) = the 20 W causes (fresh-identity gate, Shown only from own client call, twin merge in BR lists, catch-and-reraise remap, unmapped exception = 500, stored provenance by write sites, request origin first (36/38 regression), dedupe clause in rule text, validator envelope, lifecycle states/order, non-literal fields not states); wave X4 (Sonnet, after X3) = losses + presentation defects; wave Y7 (Haiku, parallel to X3, disjoint files) = Y6 open points + writer hints (test-only callers, write conditions, disabled expressions) + call-pair recheck.
- Ruling (fresh identity, reverses the X diagnosis "no sound rule"): an id generated in this call cannot be in data loaded before; a gate made only of such tests is false for that use case — costs: a write that a later concurrent request could trigger is not shown on the create page (it is shown on the page of that other request).

## Wave Y7: complete (DONE_WITH_CONCERNS) — report fix-wave-y7-report.md
- Suites 777 passed (18 new); v1 diff empty. Call-pair removals on slice6: 0 -> 0.
- Not caught: tasks:56/57 (verb-object claims with no second function span); a subject-clause rule caused false removals and was reverted. "Used only by tests" not checkable (test files not in the call graph).
- Y6 outcomes changed: catalogue keys `shell.sign.out`, `account.change.password` kept as code spans; 4 invented keys rewritten or dashed; `tasks.id` becomes an em dash in a table cell (length >= 4 rule).
- Ruling: keep the catalogue keys as code spans — they are real i18n keys in the catalogue, a reader can search for them — costs: two spans that read like dotted names.
- Ruling: `tasks.id` -> dash is a loss; carry it to the developer audit and fix there if the audit counts it.
- page_checks.py/context.py changed on disk during Y7 (not by Y7). Check after X3 that the final diff keeps both waves.

## Wave X3: complete (DONE_WITH_CONCERNS) — report fix-wave-x3-report.md
- Suites with X3+Y7 together: 793 passed; v1 diff empty; no_html count 1.
- Partial: item 34 (BR-GEN-48 catalogue keeps the raised text, use cases disagree; login E6 still links it). Items 50, 7 fixed in data only, need a real-model run.
- Global changes accepted: parameter class kept after mutating calls; Catches.trees() reads app-wiring files outside the slice — wiring is app-wide, so reading it is correct.
- Ruling: rows that became 500 "The request could not be completed" (UC-ACC-02 E2, UC-AUT-01 E9, UC-OWN-01 E7) follow the X3 rule "unmapped exception = 500" — the audit checks each one against the source — costs: a row that does have a handler shows the wrong status.
- Rule ids for goals after BR-GOA-100 shift by one (ids are per run, no cross-run promise).

## slice7-design (real model, image with X3+Y7): completed 168 s, 15 pages
- Max prompt 7,944 (write.section). Citations: file 100 %, range 100 %, names_supported 71 % (6/21; slice6 8/8). removed_units 19, truncated_tails 4, rewritten 0.
- X4 (Sonnet) dispatched in parallel. Opus developer audit -> accuracy-audit-developer-slice7.md.

## Audit developer slice7 (Opus) — accuracy-audit-developer-slice7.md
- 15 pages, 938 elements: C 91.8 / W 2.2 (21) / V 6.0. Same 3 pages as slice4: W 8 -> 10 (3 fixed, 4 still wrong, 1 vague, 6 new).
- Removals: 0 false of 19. Side effects: dangling pronoun (configuration:75), orphan Sources line, meta halves left.
- The 6 citation-name flags are checker artefacts (names taken per paragraph, cites now per clause); claims correct. Ruling: leave check_citations.py as is, read names_supported with that caveat — costs: one noisy metric.
- Ruling: wave Y8 (Haiku, parallel to X4, disjoint files) = the 16 W with a sound rule + presentation (brief fix-wave-y8-brief.md). Out of scope: tasks:153, account:93/97, key_flows:194 (no sound rule).

## Wave X4: complete (DONE_WITH_CONCERNS) — report fix-wave-x4-report.md
- Suites 830 passed (37 new); v1 diff empty; no_html 1; no engine v2 file touched. 7 old assertions changed (listed in report; all follow brief behaviour).
- Not fixed: item 37 (UC-TAS-06 step 1), raw field names key/position/next/"Userinfo sub", min/max twin rules (L4 pins them). Goal-cell / template-goal only unit-tested (stub writes no goals).
- Ruling: accept find_ui_text accepting a status test whose error resolves to a call of the use case (1c) — the link is the call, not the component graph — costs: a status test in a shared component could be shown on a second use case that calls the same API.

## slice17-functional (real model, image with X3+X4+Y7, Y8 not yet): completed 156 s, 71 pages; 0 form/script tags; one "| 0 |" cell (fn-tests:97) and route-path placeholders on page-4/page-6 -> audit judges. Opus audit round 8 -> accuracy-audit-slice-round8.md.

## Audit round 8 (Opus, slice17 vs slice16) — accuracy-audit-slice-round8.md
- All: 1064 C72.8/W1.9/V25.3 -> 1021 C72.4/W3.5 (36)/V24.1. Old types: 785 70.6/2.5/26.9 -> 723 69.6/2.6/27.8. Without cause 1: W 1.3.
- Round-7 W: 11 fixed, 7 removed rightly, 2 still wrong (34, 50); regression 36 fixed; 3 round-7 losses restored.
- New W 34, of which 34/36 from three X3/X4 regressions: Shown bound by client function (23), merge by message across raise sites (6), Enabled/Disabled polarity (5). New losses: Edit goal E12, Accept E14, TS-UC-GOA-01-15, login throttle row, change-password 401 conditions, "Session not found when zero revoked".
- Ruling: wave X5 (Sonnet, parallel to Y8) = the three regressions + 34, 50, dead guards (same-name truthiness only), placeholders, L2 chain — brief fix-wave-x5-brief.md — costs if wrong: one more wave.

## Wave Y8: complete (DONE_WITH_CONCERNS) — report fix-wave-y8-report.md
- Suites 893 passed (49 new); v1 diff empty. Replay removals 19 -> 34; non-meta fires all W except one C (verb rule on authorize_account_erasure) and one unverified count change (core-auth four -> six tables).
- Missed: tasks:162, account "four endpoints" (understanding holds 4 of 10 pairs), core-auth:55, goals:85 (same-file __init__ caller).
- Ruling: accept whole-sentence removal for verb/raise/exclusive/dangling-label claims (a clause cut leaves a broken subject) — costs: true parts of the sentence lost; the next audit counts them.
- Ruling: verb-family rule fires only when neither callees nor X's own body carry the verb stem or object noun (inline checks are real) — wave Y8b (Haiku).
- Ruling: an outline H2 emptied by removals stays, with the fixed line "Not covered by the indexed sources." — the outline is fixed by GA, and the slice really does not include those files — costs: a thin section.

## Wave Y8b: complete (DONE_WITH_CONCERNS) — report fix-wave-y8b-report.md
- Suites 920 passed; v1 diff empty. Replay removals 34 -> 31; the authorize_account_erasure false fire is gone; the Build and Deployment H2 is kept with the fixed line.
- Ruling: accept the miss on key_flows:202 (the body has `goal` tokens), with no special case — a missed W is cheaper than a false removal of a true claim — costs: one W stays.
- Open (small): _callee_names counts the function's own def-line name as a callee -> fold into the next developer wave if the audit shows a miss from it.

## slice8-design (image with Y8+Y8b): completed 170 s, 15 pages; max prompt 7,947; citations file/range/names 100 %; removed_units 43, truncated_tails 1. Opus audit -> accuracy-audit-developer-slice8.md.

## Wave X5: complete (DONE_WITH_CONCERNS) — report fix-wave-x5-report.md
- Suites 929 passed (45 new; no old assertion changed); v1 diff empty; no_html 1. All items done; item 4 only unit-tested.
- Ruling: accept edits to textutil.py and lifecycle.py as functional path — engine v2 does not call the changed functions (checked by grep) — costs: none seen.
- Ruling: accept item 3 conservative flip (word flips only when the source expression matches) and item 6 `x is None` = falsy — costs: empty-string edge case.

## slice18-functional (image with X5+Y8b): completed 176 s, 71 pages. Opus audit round 9 -> accuracy-audit-slice-round9.md.

## Audit developer slice8 (Opus) — accuracy-audit-developer-slice8.md
- 986 elements: C 90.2 / W 1.6 (16) / V 8.2 (slice7 91.8/2.2/6.0). slice7 W: 10 fixed, 7 still, 1 removed rightly, 3 vague. 8 new W (2 from count rewrite).
- Removals: 2 false of 41 (#22 validate_entity_references_for_write, #23 due_at_must_be_aware validator); both count rewrites wrong; ~10 dangling sentences after whole-sentence removal.
- Ruling: remove the count rewrite entirely (no sound scope rule; 2 of 2 fires wrong) — costs: arch:75 / account:58 count W stay.
- Ruling: wave Y9 (Haiku) = count rewrite out, raise check reads the body + validators (keep when unreadable), guard exit wording, registered-handler callers, caller attribution, exclusivity phrasings, dangling ordinals, near-duplicates — brief fix-wave-y9-brief.md.

## Audit round 9 (Opus, slice18 vs slice17) — accuracy-audit-slice-round9.md
- All: 1021 C72.4/W3.5/V24.1 -> 1035 C74.9/W0.4 (4)/V24.7. Old types: 723 69.6/2.6/27.8 -> 758 72.0/0.5/27.4.
- Round-8 36 W: 20 fixed, 11 removed rightly, 1 still (34), 4 vague, 0 removed-but-real. Round-8 losses restored except Field Limits title min 1, some break arms, create-task Shown cells.
- New W 3 (locator operand worded as request input). New losses: 12 Shown cells (X5 trigger filter drops sibling error panels), 55P03 condition on remapped rows, template goals back.
- Ruling: wave X6 (Sonnet, parallel to Y9) = Shown via mutation error value through props, remapped rows keep raise-site condition, item 34 rule id off remapped use cases, operand origin tags, restated "when" drop, remaining losses — brief fix-wave-x6-brief.md. Template goals: no sound rule.

## Wave Y9: complete (DONE_WITH_CONCERNS) — report fix-wave-y9-report.md
- Suites 965 passed (38 new; 4 count tests removed by item 1; 1a assertion flipped per brief); v1 diff empty. Replay: 0 audit-C removals; both Y8 false removals restored; count rewrites gone.
- Ruling: accept that items 3/5 miss their audit cases (no guard fact for core-auth:235 / web tasks:91; prose objects on overview/key_flows) — fixing needs guard facts from the frozen functional path or prose parsing with no sound rule — costs: ~5 W stay.
- Ruling: accept "fails" narrowed to "fails with"/"fails (an) error" ("fails closed" is a true claim).

## slice9-design (image with Y9; X6 in progress): completed 180 s, 15 pages; max prompt 7,972; citations file/range 100 %, names 97.9 %; removed 40, truncated_tails 5. Opus audit -> accuracy-audit-developer-slice9.md.

## Wave X6: complete (DONE_WITH_CONCERNS) — report fix-wave-x6-report.md
- Suites 978 passed (15 new; no old assertion changed); 3 consecutive runs green (the one Y9 failure seen mid-run was the concurrent edit). v1 diff empty; no_html 1.
- Root causes: screens without ui.screen fact gave an empty trigger set (Shown); X4 equal-statement merge ignored owner entity (Task title limit); arms keyed by client text collapsed (break arms).
- Ruling: item 2 partial — un-remapped catalogue statement keeps the message alone (3 tests pin the fallback; message alone is V, not W) — costs: vague catalogue rows.
- Ruling: keep the slice dirs unchanged for comparability; create-task Shown shows "—" because modules/shared is outside the slice (full-repo run fills it).
- Security review (automated) flagged fn_pages.py:795 boundary rows unescaped (value/result from repo text). Fixed by controller: cell() on both columns, as sibling rows. Suites 978 green. slice19-functional was built before this fix; the next image includes it.

## slice19-functional (image with X6, before the boundary-row escape fix): completed 178 s, 71 pages. Opus audit round 10 -> accuracy-audit-slice-round10.md.

## Audit developer slice9 (Opus) — accuracy-audit-developer-slice9.md
- 984: C 91.2 / W 1.7 (17 sites, 14 items) / V 7.1. slice8 W: 10 fixed (all by model rewording), 6 still. False removals 1 of 40 (#30 TaskFields dueAt row; the duplicate row stays).
- Y9 meaning checks fired on no W in this run. Verdict: 4 sound rules left (path-form exclusivity, endpoint count drop-only, zero-caller path, "not stored") + dangling openers; after that ~1 % W is prose paraphrase with no sound rule.
- Ruling: wave Y10 (Haiku) = the last developer wave; after it the developer track stops — remaining W go to the spec as "no sound rule" — costs: ~1 % W accepted.

## Audit round 10 (Opus, slice19 vs slice18) — accuracy-audit-slice-round10.md
- All: 1035 C74.9/W0.4/V24.7 -> 1040 C74.7/W0 (0)/V25.3. Old types 758 72.0/0.5/27.4 -> 746 71.2/0/28.8.
- Round-9 W all fixed (locator, item 34 list, N34). Losses NL1-NL5, Field Limits, mark-task arms restored. New W: none.
- New losses: NL7 13 BR-list entries (X6 item 3 over-reach), NL8 3-4 rows without condition, NL9 7 bare-local statements, NL10 3 model rewordings. Verdict: no more accuracy rules needed.
- Ruling: wave X7 (Sonnet, parallel to Y10) = last functional wave, completeness only (NL7, NL8, NL9, N41) — after it the functional track stops — costs: NL6/NL10 model wording stays.

## Spec update EN 1.4 (Sonnet) — spec-update-r7-r10-report.md
- FA: FA-SIG-12..16, FA-UC-28..37, FA-SCR-07, FA-RUL-15..19, FA-STM-08..09, FA-TST-04, FA-PRF-15..16, AC-116..133, D-39, D-40, Q-FA-10..13, A.4. GA: §6.2/§7/§8/§10 checks 4..21, D-41, §13 AC-134..150, A.4. VI untouched.
- D numbering checked: main spec ends at D-36, FA proposes D-37/38 -> D-39..41 consistent.
- Open: (unverified) marks on X7/Y10 rules until their reports and the final run; the closing line of A.4 awaits the final run row.

## Wave X7: complete (DONE_WITH_CONCERNS) — report fix-wave-x7-report.md
- Suites 1050 passed (23 new; no old assertion changed); v1 diff empty; no_html 1. All 4 items done; item 2 shown by unit test only.
- Ruling: accept item 2 deviation (a rule without a "when" clause contributes its raise-site condition as a code span, not its guard statement, which read badly) — spec FA-RUL-19 must say this — costs: a code span in the condition.
- Ruling: read = call made on or given the session (avoids "the secret value is not found").

## Wave Y10: complete (DONE_WITH_CONCERNS) — report fix-wave-y10-report.md
- Suites 1050 passed (49 in y10 file); v1 diff empty. 2 assertions changed (own def name no longer a callee; decorated route handlers kept).
- Replay slice9: removals 40 -> 91 (32 are Sources merges with all citations kept). Non-merge fires: W 6, V 7, C 1 (getGoal path: caller outside the indexed dirs).
- Ruling (D-41): "no reference" rules (zero-caller path, test-only) fire only on a whole-repository run; on a partial run they are off — costs: those W stay on slice runs. Orphaned Sources citations merge into the previous paragraph. Wave Y10b (Haiku).
- Accepted misses: decorated route handlers exempt (change_password sentence); near-dups J 0.47/0.73 with different spans; module-level exclusivity.

## slice20-functional (image with X7; Y10 in, Y10b not): completed 177 s, 71 pages; 0 form/script; 8 single-rule rows keep the old template 'If the condition is not met' (8-12 in slice17-19; V, not W). Opus audit round 11 (final) -> accuracy-audit-slice-round11.md.

## Wave Y10b: complete (DONE_WITH_CONCERNS) — report fix-wave-y10b-report.md
- Suites 1060 passed (10 new); v1 diff empty. Replay slice9: getGoal kept; api.ts citations kept; routes.py citations dropped (no paragraph above in its section, by the rule).
- Ruling: whole repo = no included_dirs and no included_files; excluded_dirs do not make a run partial (exclusions are vendor/build dirs by default) — costs: a user exclusion of a source dir could let a zero-caller rule fire wrongly.
- Open (small): orphan-citation merge only in strip_meta, not in duplicate/identifier removals.

## slice10-design (final image, X7+Y10b): completed 182 s, 15 pages; max prompt 7,962; citations 854, file/range/names 100 %; removed_units 81 (incl. Sources merges), truncated_tails 5. Opus final developer audit -> accuracy-audit-developer-slice10.md.

## Audit round 11 (Opus, slice20 vs slice19) — accuracy-audit-slice-round11.md
- All: 1040 C74.7/W0/V25.3 -> 1055 C75.5/W0.1 (1)/V24.5. Old types 746 71.2/0/28.8 -> 761 72.1/0.1/27.7. Without tests: 79.0/0.1/20.9.
- NL7 restored 13/13 (list and Rule cells agree on all pages); NL8 4/4; NL9 4/7; N41 restored.
- NW1: lifecycle "rules that depend on the state" matched by state name in the model statement. Losses NL11-15 (no-message rules -> "could not be worded"; 55P03 on un-remapped rule; compound bare local; model qualifier; step names outcome). Lead-in echo "when The request is rejected when" 21x (presentation).
- Verdict: accuracy ceiling for code rules reached; the rest is optional completeness.
- Ruling: wave X8 (Sonnet, small, closing) = NW1 + one-rule joined condition + no-message fallback + compound parts + lead-in strip — costs: one more run; scoped Opus re-check instead of a full audit.
- Owner decision needed: 55P03 condition on un-remapped rules (reverses X4 M5).

## Wave X8: complete (DONE_WITH_CONCERNS) — report fix-wave-x8-report.md
- Suites 1079 passed (19 new); v1 diff empty; no_html 1. One X7 assertion changed (one-rule rows now get a clause; intended). engine_functional.py one line (functional engine, accepted).
- 7 of 8 one-rule rows get a condition; BR-GOA-91 stays (unknown form, no guess). BR-GOA-64 span lacks the duplicate check (shortened by X5 dedupe proof) -> scoped re-check judges it.

## slice21-functional (final image, X8): completed 172 s, 71 pages; 'If the condition is not met' 8 -> 1; lead-in echo 21 -> 0; 'could not be worded' 0; form/script 0. Scoped Opus recheck -> accuracy-audit-slice-round12.md.

## Audit developer slice10 (Opus) — accuracy-audit-developer-slice10.md
- 958: C 90.6 / W 0.8 (8 sites, 7 items) / V 8.6. slice9 W: 8 fixed (1 by a Y10 rule, rest by model), 4 still, 1 removed rightly, 1 vague.
- Merges safe (34, 0 citations lost). False removals 7 of 81 (all from older identifier and call_pair checks; Y10 rules caused none); 2 true facts lost (fetchTasksByIds, get_entity_refs delegation).
- Ruling: wave Y11 (Haiku) = precision of identifier (dotted props, globs, D-41 outside dirs) and call_pair (both defined in snapshot), dangling after all removals, citation label fixes, meta patterns, 2 small W rules — last developer wave.

## Audit round 12 (Opus, scoped, slice21 vs slice20) — accuracy-audit-slice-round12.md
- All: 1055 C75.5/W0.1/V24.5 -> 1054 C76.9/W0 (0)/V23.1. Old types 761 72.1/0.1/27.7 -> 760 74.1/0/25.9. Without tests 80.6/0/19.4.
- NW1 fixed; 7 of 8 one-rule rows get a true condition (BR-GOA-91 stays V); BR-GOA-64 span C (the duplicate test cannot fire: all callers dedupe). New losses C->V 3 (BR-GOA-66 locator read as "task not found" — Task.goal_id None for a task without goal; UC-GOA-08 E7; UC-OWN-03 step 5). New W none.
- Ruling: functional track closed (W 0, best C). BR-GOA-66 recorded as a known limit of the not-found wording (a nullable column read is not a lookup) in the spec — costs: one V.

## FA EN 1.4 finalized (Sonnet) — spec-update-fa-final-report.md
- New: FA-STM-10, FA-RUL-20, AC-151..153, Q-FA-14 (nullable column not-found), Q-FA-15 (55P03 owner decision). FA-RUL-17/19, FA-SCR-07 unverified marks removed; A.4 rows rounds 11-12.
- Verified by controller: functional slice21 largest prompt 4,888 tokens (rule.phrase) -> "under 8K" true.
- Still (unverified): FA-SIG-11, FA-SIG-12, FA-UC-36, FA-DGM-04, A.4 point 7 (no whole-repo run this round).

## Wave Y11 (Haiku) — fix-wave-y11-report.md — DONE_WITH_CONCERNS
- page_checks.py, validate.py + test_und_fixwave_y11.py (35 tests). Suite 1114 green (controller re-ran), v1 gate empty, no_html gate 1.
- Replay slice10: removals 75 -> 84; all 7 audit false removals kept. New fires classed meta/guard/stored/label.
- Concerns: 4e (Sources line after later paragraph) not reproduced — realign_sources by design; 4c repair LLM may still glue names (live check); 4a fires 0 offline; 4b misses bare "Sources:" + unlinked item; D-2 added 2 claim-shape rules to call_pair; D-3 keeps names from unindexed import packages on partial runs (wider than D-41).
- Ruling: accept; D-2/D-3 deviations accepted (safer: keep over remove, consistent with D-41) — cost if wrong: a few W sentences survive. Verify 4a/4c/4e on live slice11.

## slice11-design run (post Y11)
- Image rebuilt, health OK, import OK. 169 s, 15 pages, max prompt 7,942 (write.section). Citations 799: file 100 %, range 100 %, names 68/83 (15 problems "no named identifier in cited lines" — narrow cites inside function bodies; slice10 30/30).
- removed_units 88 (sources-merge 37, meta 29, label 5, identifier 5, duplicate 4, sources 4, dangling 1, verb 1, count 1, tidy 1); truncated_tails 5.
- Opus recheck dispatched: audit-developer-slice11-brief.md -> accuracy-audit-developer-slice11.md.

## Audit developer slice11 (Opus) — accuracy-audit-developer-slice11.md
- n 932: C 90.3 / W 1.7 (16 sites, 10 items) / V 7.9. False removals 3/88 (slice10 7/81), 1 small fact lost (TaskFields due-offset). 15 citation-name problems: 0 real (checker heuristic). Slice10 broken-text classes all 0; new: merge moves Sources line up (2), dangling after meta/merge (5).
- W drivers: component path drops `src` (4 sites, engine), Y11 guard/stored rules miss wording, 2 slice9 regressions (model).
- Ruling: one more wave Y12 (Sonnet: cross-module, item 1 touches writer/diagram/index) = audit must-fix 1-3 + optional 4a/4b + repair-pass cite drop. Component id/slug unchanged (functional depends on it). Then slice12 + scoped recheck; this is final developer wave regardless — cost if wrong: residual W ~1.1 % model paraphrase reported as limit.

## Wave Y12 (Sonnet) — fix-wave-y12-report.md — DONE_WITH_CONCERNS
- Suite 1138 green (controller re-ran), v1 gate empty, no_html gate 1, protected user files untouched. Replay slice11: removals 82 -> 75; guard (!latest) and stored (goal progress) sites now removed; overview/architecture Sources stay under own paragraph; #35 #62 #72 kept.
- Off-list edits accepted: evaluate.py G1 label match; test_und_fixwave_r r1 label strings (edges untouched) — needed by item 1 label change.
- Concerns: item 1 live-only; rollup/repo summary prompts still carry component id (may still say apps/web/modules) — check on slice12; item 5 unit-tested only; 4a via ContextVar ONE_SUBJECT.
- Image rebuilt, health/import OK. slice12-design running.
- slice12-design: 170 s, max prompt 7,951, citations 949 (file/range 100 %, names 94.1 %, 3 problems), removed_units 83 (guard 2, stored 1 fired), tails 4. `apps/web/modules` left only in 3 page titles + index labels (from component id); prose clean. Opus recheck dispatched (audit-developer-slice12-brief.md).

## Audit developer slice12 (Opus) — accuracy-audit-developer-slice12.md
- n 965: C 90.2 / W 1.3 (13 sites, 8 items) / V 8.5. False removals 7/83 (diagram containment #6-8 = Y12 regression, trigger #23 #24, verb #29 #41); 1 true fact lost (web add-milestone >= 100). Web path gone from prose/diagrams/summaries; no upward Sources move; repair cites kept. Broken: 3 section-anchor cites, ~10 dangling.
- W trend 0.8 -> 1.7 -> 1.3: mostly model paraphrase, varies run to run.
- Ruling: Y13 (Sonnet) = precision + Y12 regression only (must-fix 1-6), no new W rule, optional items skipped. Then slice13 + scoped recheck and CLOSE developer track regardless; residual W reported as model limit — cost if wrong: W stays ~1 % on some runs, documented.

## Wave Y13 (Sonnet) — fix-wave-y13-report.md — DONE_WITH_CONCERNS
- Suite 1162 (controller re-ran below), v1 gate empty, no existing assertion changed. Replay slice12: all 7 false removals kept, no new false removal, new fires right (3 dangling, 1 section-anchor, 1 Sources with removed paragraph).
- Concerns accepted: 3b limited to sentences with no other code span (Y10 test binds); mid-sentence/later-line tails not caught; items 5 (repair) and 6 (titles) live-only.
- slice13-design running (post Y13). GA EN final dispatched (Sonnet, spec-update-ga-final-brief.md); slice13 row left "pending" for controller.
- slice13-design: 178 s, max prompt 7,959, citations 906 (file/range 100 %, names 86.9 %, 8 problems), removed_units 97, tails 4. 0 apps/web/modules anywhere (titles fixed), 0 section-anchor cites. Opus closing audit dispatched (audit-developer-slice13-brief.md).

## GA EN 1.4 final (Sonnet) — spec-update-ga-final-report.md — DONE_WITH_CONCERNS
- AC-154..AC-166 added; check 22 (triggers); component display path rule in §9. D-41 + whole-run flag stay author's call. Unverified marks removed: reconciles family, stored, endpoint counts, dangling openers; kept (with reasons) on 12 rules.
- Ruling: Sources-line text follows code (no upward move; downward realign allowed) — spec matches build; cost if wrong: one wording edit.
- Pending: slice13 row + A.4 points 6-7 after Opus closing audit (controller).

## Owner delegation (user, 2026-12-11 20:43): "trừ commit ra thì làm theo best solution" — decide open points, no commit.
- Ruling D numbering: keep D-39/40 (FA), D-41 (GA): main spec ends D-36, no clash. D-41 accepted (drop "proposed", keep author's call). GA wording "Y11 D-3" renamed to avoid clash with main-spec D-3.
- Ruling Q-FA-15: narrow exception — error-code comparison conditions (sqlstate/pgcode/errno/code vs literal) kept as code span on non-remapped rows; X4 M5 otherwise stays. Cost if wrong: one extra clause on a few rows.
- Ruling Q-FA-14: build the narrowing — not-found wording only for entity lookups, not column selects. Cost: BR-GOA-66 shape gets generic condition wording.
- Order: X9 (Haiku) -> functional slice22 + scoped Opus check -> FA EN update -> GA slice13 fill -> VI sync FA + GA (Sonnet). No commit.

## Wave X9 (Haiku) — fix-wave-x9-report.md — DONE_WITH_CONCERNS
- 1180 green (controller re-ran), v1 gate empty, no_html 1. Deviations accepted: PK `id` column counts as lookup (keeps BR-GOA-41/42); `code` attr in error-code set (adds true condition span; harmless).
- functional slice22: 195 s, 71 pages. 55P03 condition now on all 9 rows (model-worded "PostgreSQL reports a nowait owner-lock contention"). BR-GOA-66 correct. not-found 24 -> 22 (many rows now model-worded, look C). BR-GOA-46 "no goal ID is given" suspicious. Scoped Opus check dispatched (audit-functional-slice22-brief.md -> accuracy-audit-slice-round13.md).

## Audit developer slice13 (Opus, closing) — accuracy-audit-developer-slice13.md
- n 984: C 89.8 / W 0.91 (9) / V 9.2. False removals 2/97 (#63 verb clause, #82 guard return None). Broken: 3 dangling after meta clause; 4 Sources merged into later paragraph. Residual W: 5 model paraphrase, 4 rule-catchable (silent guard wording, count from table, export list); W without them 0.51 %. 1 wrong-file cite (model).
- Verdict: close with conditions — must-fix 1-4 by unit tests, no further live audit.
- Ruling: Y14 (Haiku) = must-fix 1-4 only; optional rules D/I/J skipped (new W rules risk new false removals; residual recorded as limit). Developer track CLOSED after Y14 green.

## Audit round 13 (Opus, scoped, slice22 vs slice21) — accuracy-audit-slice-round13.md
- 55P03 rows 9/9 C (model wording; X9 error-code span fired 0 times — code path untested live). Not-found rows C 20 / V 2 (BR-GOA-66 V->C = Q-FA-14 fixed; BR-GEN-65 C->V, 4 of 8 tombstone checks). BR-GOA-46 C ("given" wrong about origin; FA-RUL-17 `_says_supplied` not per operand).
- Totals est. all 1054: C 811 (76.9) / W 0 / V 243; old types 74.2 / 0 / 25.8. New W outside sample: NW2 BR-GEN-70 "not goals" (code checks != "tasks"; old wrong citation to goals export guard). `&lt;=` literal in 8 code spans.
- Ruling: functional stays closed. X10 (Haiku) after Y14 (no parallel implementers): per-operand "given" check, partial condition must not replace fuller one, code spans built before escaping (XSS escaping outside spans kept), BR-GEN-70 rule merge/citation. Verify by unit tests + slice23 functional + controller grep of target rows; no full audit — cost if wrong: an unseen regression in non-target rows.

## Wave Y14 (Haiku) — fix-wave-y14-report.md — DONE_WITH_CONCERNS
- 1195 green (controller re-ran), v1 gate empty. Replay slice13: removals 97 -> 95; #63 #82 kept; sources-merge 41 -> 36; 3 dangling sites removed rightly.
- Rulings: (1) return-None exemption only for functions annotated None/Optional (Y9 test binds; #82 is annotated) — cost: unannotated true sentence may still go. (2) Sources lines under a table never move; no move into a paragraph with its own line — down-move otherwise allowed (Y8-7a/Y12 tests bind). (3) whole-file cite public.py:1-1262 dropped on overview Main Flows accepted (low value; repair covers section). (4) Their/Those in general pronoun chain accepted.
- DEVELOPER TRACK CLOSED (slice13 W 0.9 %, false removals 2/97, closing fixes by unit tests + replay).

## Wave X10 (Haiku) — fix-wave-x10-report.md — DONE_WITH_CONCERNS; functional slice23 live check
- 1209 green, gates ok. slice23: BR-GEN-65 full 8-part condition (fixed); BR-GEN-50 55P03 code span (X9 path live); BR-GEN-41 &lt; in spans gone (2 &lt; left in plain table cells = entity, renders fine); split BR-GEN-68/70 text right but BR-GEN-70 cites goals file (lookup by shared key); BR-GOA-46 still "no goal is given". not-found 22 -> 5: rows model-worded, sampled 4 all true (BR-GOA-42 fuller). No regression counters (cond-not-met 1, couldnot 0, rejected rows 174 = slice21/22).
- Ruling: X10b (Haiku) = citation by own fact + "given" by stem; verify by unit tests + slice24 grep.

## Wave X10b (Haiku) — fix-wave-x10b-report.md; live slice24-functional + slice14-design
- 1213 green. slice24: BR-GEN-70 cites tasks/public.py:154-155 (fixed); BR-GOA-46 "no goal link is present" (fixed); counters unchanged (cond-not-met 1, couldnot 0, rejected 174, raw keys 73).
- REGRESSION from X10b unique_fact_keys (repo-wide): entity Task (types.ts + models.py) split -> fn-lifecycle--Task_1/_2, Task#1 in open questions; `#n` suffix visible in Traceability.
- slice14-design: citations 918 file/range 100 %, names 92.7 %, removed 78; overview :31 :36 `apps/web/modules/*` (Y12 concern 1: rollup/repo summary use component id; slice13 0 by chance).
- Ruling: Z1 (Haiku) = suffix only validation facts + hide suffix; rollup/repo summary use component_dir. Verify by slice25/slice15 grep.

## Wave Z1 (Haiku) — fix-wave-z1-report.md; live slice25-functional + slice15-design
- 1219 green. slice25: 71 pages (Task lifecycle one page again), no #n in text (7 hits are CSS colours), counters unchanged. slice15: apps/web/modules 0, citations 867 file/range 100 %, names 96.2 %, removed 52, max prompt 7,958.
- Still: BR-GEN-70 cites goals file (citation lookup by key, not id — Z1 moved the suffix to the id); BR-GOA-46 "no goal is given" not rejected (X10b check does not fire on this sentence).
- Ruling: Z2 (Haiku) with an end-to-end renderer test; verify on slice26.

## Wave Z2 (Sonnet) — fix-wave-z2-report.md; live slice26-functional + slice16-design
- 1223 green, gates ok. slice26: BR-GEN-68 -> goals/public.py:173-174, BR-GEN-70 -> tasks/public.py:154-155 (rows + Traceability); BR-GOA-46 code-built ("goal_id is None and the query … returns no row") — true; remaining "given/supplied" are payload operands (correct). 71 pages, no #n, counters unchanged (cond 1, couldnot 0, rejected 174).
- slice16: apps/web/modules 0, citations 883 file/range 100 %, names 93.9 %, removed 81.
- BOTH TRACKS CLOSED. Next: spec closing update (FA + GA EN), then VI sync. No commit.

## Spec closing EN (Sonnet) — spec-update-closing-report.md
- FA: FA-RUL-21..25, FA-RUL-17 changed, Q-FA-14/15 resolved, AC-167..172. GA: Y14/Z1 rules, AC-173..177. No AC duplicates across FA+GA (controller check). EN FA 769 lines, GA 625.
- VI sync dispatched in parallel (Sonnet ×2, vi-sync-brief.md).

## VI sync (Sonnet ×2) — vi-sync-functional-algorithms-report.md, vi-sync-generation-algorithms-report.md
- FA VI 770 = EN 770, GA VI 626 = EN 626 (controller script): line kinds 0 mismatch, IDs equal, code spans equal, table pipe counts equal. CRLF like all spec files (autocrlf). Limit: reused VI lines matched by ID/heading; wording-only EN changes on reused lines without IDs/spans not machine-checked.
- ALL WORK DONE. Not committed (owner: no commit). Final report sent.

## Final round (user 2026-12-12: "làm như đề xuất")
- Plan: Z3 (Sonnet, developer: citation re-point, silent-guard by structure, table count, export list, scope hint prompt-only) -> X11 (Sonnet, functional: qualifier Q-FA-11, BR-GOA-91 try/except form, NL15 step text) sequential -> rebuild -> live slice17-design + slice27-functional -> full Opus audits both -> spec EN (remove verified unverified marks) -> VI sync. No commit.
- Z3: DONE_WITH_CONCERNS. Controller verify: suite 1254 passed (1223 + 31, test_und_fixwave_z3.py), v1 gate empty, no_html gate 1. Replay slice13 96->98 + 4 right new fires (table count, silent guard, export claim, wrong-file cite dropped), 0 false; slice16 0 new fires. Ruling: accept concerns (export rule drops whole sentence = coverage cost not accuracy; guard heuristic by shared word; scope hint unmeasured -> live slice17 measures) — cost if wrong: a few true sentences lost, seen in audit.
- X11: DONE_WITH_CONCERNS. Controller verify: suite 1261 (+7, test_und_fixwave_x11.py), gates clean, protected files untouched. Items: qualifier refusal (token_hash), try/except-raises form (BR-GOA-91), UC step names rule. Ruling: accept concerns (expires_at uncovered — single-word tail; 5-letter prefix match; item 3 applies to all template condition steps) — live slice27 + audit verify.
- Next: rebuild, live slice17-design + slice27-functional.
- Rebuild OK (Docker Desktop had to be started). slice17-design: 194 s, 15 pages, cites 891 (file/range 100 %, names 98.8 %), removed 75, max prompt 7,960, 0 apps/web/modules. slice27-functional: 197 s, 71 pages, cites 2,738 (range 98.97 %, 27 bad all on v1 page-N, same as slice3). X11 spot: BR-AUT-13 hash kept, BR-GOA-91 try/except form, UC-AUT-08 step5 names BR-AUT-18.
- Opus audits dispatched in parallel (read-only): audit-developer-slice17-brief.md -> accuracy-audit-developer-slice17.md; audit-functional-slice27-brief.md -> accuracy-audit-slice-round14.md.
- Functional audit round 14 (slice27, 18-page sample): 1,053 elements C 78.5 / W 0.1 / V 21.4 (old types 760: 76.6 / 0 / 23.4; no tests 927: 82.5 / 0.1 / 17.4). Wave checks 15: C 14 / V 1 (BR-GEN-65 shows 4 of 8 checks — FA-RUL-23 no visible effect this run; slice26 had it). X11 46 steps: C 36 / V 10 (bare message). New W model wording: NW3 "AI-proposed plans" (goals/tools.py:3-4), NW4 UC-ACC-04 step 2 (deletion_worker.py:172-184, outside sample). Verdict: track closes. Open: BR-GEN-65 fuller condition, Q-FA-10 template goals worse. Ruling: no more fix waves (final round per proposal) — record both as open points in FA; cost: residual V stays.
- Developer audit slice17 (finished by a second Opus after cut-off): 968 units C 88.3 / W 1.03 (10) / V 10.6; false removals 3/75 (#17 caller ambiguous delete_task, #53 identifier on expression span, #54 dangling chained). Bars missed: W >1 % by 1 site (item L 4 sites core-auth :69 file-attribution list; slice11-5 back :208), false removals 3 > 2, broken text (Within those, this client, blank-line run, Not named in source cells). Auditor: code-only fix + replay on slice17/slice13 pre_check_pages; close on replay if W<1 % and <=2 false.
- Ruling: one more code-only wave Z4 (Sonnet) + replay, no new live run — cheap, auditor-proposed closing path; cost if wrong: replay estimate not a live run (stated in spec).
- FA EN final round done (Sonnet): FA-RUL-26, FA-RUL-27, FA-UC-38, Q-FA-16, AC-178..180, A.4 round 14 row + point 15; 779 lines; controller restored CRLF (agent wrote LF). GA starts at AC-181 after Z4.
- Z4: DONE_WITH_CONCERNS. Controller verify: suite 1290 (+29), gates clean. Replay slice17 75->79: #17/#53/#54 kept; W removed core-auth :69 (4) + :208 (1); dangling :30/:31 removed; Not named cells -> —; blank run collapsed; 1 new false (chained dangling after :208 removal). slice13: 0 new fires. Estimate slice17 after Z4: n ~963, W 5 (~0.5 %), false removals 1. Ruling: developer track closes on replay estimate (auditor's closing path), stated as replay not live — cost if wrong: a live run may differ (model paraphrase varies).
- FA VI synced (Sonnet): 779=779, kinds 0, ids/spans equal, CRLF; controller re-checked.
- GA EN final round done (Sonnet): §10 checks 23-34 (Z3 23-27, Z4 28-34), AC-181..192, A.4 slices 14-17 + Z4 replay row, points 10/12/13; controller restored CRLF. Next: GA VI sync.
- GA VI synced (Sonnet): 659=659, kinds 0, ids equal, spans equal per line (backtick-pair split; regex check false alarm at line 485), CRLF all 6 FA/GA/main files.
- FINAL ROUND COMPLETE. Suite 1290. Functional closed (round 14 W 0.1 model wording). Developer closed on Z4 replay estimate (W ~0.5 %, false 1). Nothing committed; awaiting owner.

## Round 15 (user 2026-12-12: "làm hết các phần có thể làm")
- State: fork RadteamBaoDA/deepwiki-open branch code-wiki-experiment (cb9c8b2, 729a594) pushed; spec 805f25f on origin/main. Commits in clone now allowed (user asked fork commits).
- Plan: (1) rebuild with Z4 + live slice18-design -> Opus audit (confirm developer close live); (2) Opus analyst traces Q-FA-16, Q-FA-10, NW3/NW4, scope-hint effect from existing evidence -> analysis-round15.md; (3) Sonnet wave X12 on what is fixable; (4) live slice28-functional + Opus audit; (5) spec FA/GA EN then VI; (6) commit+push fork, commit spec.
- Rebuild with Z4 OK (health, IMPORT_OK). Live slice18-design (label saved as slice18_*, renamed to slice18-design_*): 211 s, 15 pages, cites 889 (file/range 100 %, with range 86.8 %, names 4/5), removed 64, tails 5, 0 apps/web/modules. Opus audit dispatched: audit-developer-slice18-brief.md -> accuracy-audit-developer-slice18.md. Analyst (Opus) running: analysis-round15-brief.md -> analysis-round15.md.
- Analysis round 15 (Opus; harness blocked its report file, content in chat, key points here): Q-FA-16 premise wrong — slice26 shows 4 checks (8-check form only model wording in slice23/25); cause = fn_phrase.rule_missing uses fact's recorded 4-part condition, not rule's 8-part (bug, fixable). Q-FA-10 = code fallback (generic_actor refusal, 19/25 in slice27; actor slot printed in prompt), 22-26 of 32 per run since slice16, no trend (round-14 "worse" = 9-case sample). NW3 from brief domain line (README via repo summary), check possible. NW4 model wording, no sound check. Scope hint: no measurable effect (un-indexed folder claims 0 in slice13-18; apps/web/modules removed by Z1 before Z3); side effect run-scope meta 0 -> 16-18 sentences/run. Developer chain false removal: same-pronoun exemption.
- X12 (Sonnet) dispatched: fix-wave-x12-brief.md items 1-4 (rule_missing, goal neutraliser + fallback, AI-claim check, chain exemption + replay).
- X12: DONE_WITH_CONCERNS. Suite 1299 (+9). Replay slice13 0 diff, slice17 -1 (true "It also returns None" kept), slice18 0 diff. Old tests edited: y13/z4 inputs reworded to "does the same/does so" (chain coverage kept), x4 actor User->Member (User now generic). Controller fix: generic-actor fallback gave "Create goal Goal." -> now skip chooses-mode actor branch for generic actor, keep "The system ..." template, neutral_actor on goal_fb (+ collapse double space). Suite 1299 green.
- Developer audit slice18 (Opus, live): n 961 C 87.3 / W 1.04 (10) / V 11.7; false removals 2/64 (#41 chained after none_claim, #62 strip_meta chain); broken text left (empty "()", orphan list intro, tail stubs, shifted Sources). Replay estimate did not hold live. NOT closed.
- Ruling: fold auditor must-fix list into round 15 as wave Z5 (Sonnet) — user "làm hết các phần có thể làm"; no round 16. Then rebuild once, live slice28-functional + slice19-design, Opus full functional audit + targeted developer audit. Cost if wrong: one more live run that may still vary.

## Round 15 — Z5 result (2026-12-12)
- Z5: DONE_WITH_CONCERNS. Suite 1324 passed (+25 test_und_fixwave_z5.py). Gates clean, protected files untouched.
- Replay: slice13 98->100 (sources-merge only), slice17 80->87 (6 sources-merge + guard D wording), slice18 63->68 (#41/#62 kept, "()" gone, generalisation x2, silent claim x1, soft-delete x1, Sources realigned). No cite lost.
- Test edits accepted: y14 paragraph-line test asserts move+merge; x12_3 uses "It then defines" (narrow "It also" after code-span exemption).
- Residuals (record as open points, no new wave): overview Main Flows last Sources line merges under wrong paragraph (cites kept); tail-cut stub (item 7) not done.
- Ruling: accept Z5, rebuild, live slice28-functional + slice19-design — no round 16 — cost if wrong: residuals go to spec as Q-n.
- Live (rebuilt image after Z5): slice28-functional 186 s, 71 pages, cites file 100 / range 98.97 / names 47.1 %; goal fallbacks 9/32 (generic_actor 2; was 22-26/32); 0 "AI-proposed". slice19-design 187 s, 15 pages, cites file 100 / range 100 / with-range 86.3 / names 92.2 %; removed 96; tails 4.
- Dispatched Opus audits (parallel, read-only): audit-functional-slice28-brief.md -> accuracy-audit-slice-round15.md; audit-developer-slice19-brief.md -> accuracy-audit-developer-slice19.md.
- Functional audit round 15 (slice28): sample 1054 C 79.4 / W 0.1 (1) / V 20.5 (r14 78.5/0.1/21.4). X12 checks C9/W0/V2. BR-GEN-65 8/8 parts. 0 AI claims. NW5 (BR-GOA-80 merged rule "under a row lock" on get_task row, rule-merge cause, borderline) + NW6 overview "username" (model wording). New V regressions: BR-GEN-45 empty condition, BR-AUT-08 circular, BR-AUT-10 "active" lost, 2 dangling ("both", "The check"). neutral_actor gaps: UC-GOA-06 garble, "with account write access" leftover.
- Ruling: functional track does NOT strictly close (NW5 is code-caused, not model wording); spec states real figures, NW5 -> FA-RUL-19/25 open point, residuals -> Q-FA-10/11/16 + FA-RUL-18 candidates. No new wave (stop rule) — cost if wrong: one known W class ships documented, not fixed.
- Dispatched FA EN spec update (Sonnet): spec-update-round15-brief.md -> FA v1.5, ACs from AC-193. GA brief waits for developer audit slice19.
- Developer audit slice19: n 931 C 90.0 / W 1.07 (10) / V 8.9 (slice18 87.3/1.04/11.7). False removals 5/96 (#24 #25 tidy whole Purpose paragraphs; #40 chain after "Those checks"; #9 identifier `id=tasks`; #55 file_attribution "re-exports"). Broken text left: 2 dangling, 1 orphan intro, empty overview Purpose, configuration plain-text cite lists dropped, 3 uncited paragraphs. Z5 held: #62, no "()", item D, realign stable; generalisation/silent/soft-delete not exercised (no fire either way).
- Ruling: developer track does NOT close (all three bars missed); no round 16 (stop rule). GA states live figures, Z4 replay estimate withdrawn as closing basis, residuals 1-8 recorded — cost if wrong: owner may want another wave; spec shows exact gap.
- FA EN done: v1.5, AC-193..AC-195 (spec-update-round15-report.md). CRLF ok.
- Clone committed ce12384 (X12+Z5 code/tests) + 65e84e0 (round 15 evidence), pushed fork/code-wiki-experiment. Dispatched GA EN update (AC from AC-196) and FA VI sync in parallel.
- GA EN v1.5 (AC-196..AC-201, Q-GA-1..8; controller added point 17: why bar missed + 4 builder options; renamed GA-OP-n -> Q-GA-n). VI sync FA + GA done; vicheck clean (GA span artefact pre-exists at HEAD).
- Spec committed (main repo, not pushed). Round 15 closed. Token log: run_report totals/meter already exist; e2e_run.py now prints them. Awaiting owner: (a) spec only, or (b) one run with stronger write model.
- Owner: 'làm theo đề xuất'. Ruling: spec part = D-42 code-first developer pages + check 41 optional verify pass (rewrite not remove), AC-202..203, dispatched Sonnet (spec-update-d42-brief.md). Stronger-model run NOT started: owner's haiku-only rule needs explicit exception + model choice — asked.
- D-42 + check 41 committed (EN+VI, vicheck clean but known artefacts). Stronger-model run still awaiting owner.
- Owner: real code will be taken from the fork ('openwiki' read as the deepwiki-open fork). Dispatched Opus reference-map draft (reference-map-brief.md -> reference-map-draft.md) for main-spec Appendix B. Added experiment-tools/ (e2e_run.py parameterised --owner/--repo/--model, check_citations.py) to fork: 7c196bd pushed. Appendix pin will be 7c196bd.
- Appendix B inserted in main spec EN (v1.7, pin 7c196bd, B.6 tools in fork), §22 pointer, companion headers 'aligned with v1.7' (CRLF restored after sed). Opus flagged: endpoint_table exists repo-wide (D-42 = extend); extract.py makes facts by LLM vs spec S3 by code (adapt); page cap 80 vs spec 120. VI sync of main spec dispatched.
- Main spec v1.7 Appendix B committed (EN+VI, vicheck clean).
