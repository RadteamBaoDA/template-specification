# Fix wave Y8 report (developer wiki, engine v2)

Source: `experiment-evidence/umwelt-os/accuracy-audit-developer-slice7.md`, brief `fix-wave-y8-brief.md`.
Code: `deepwiki-open/api/services/wiki/understanding/` (page_checks, context, writer, llm, engine_v2, validate).
Tests: `tests/backend/understanding/test_und_fixwave_y8.py` (49 tests, written first, all passing), plus two
assertions changed (listed below).

## Status

DONE_WITH_CONCERNS. Gates green; v1 diff empty. Several audit W items are still missed (see table and Concerns).

Gate: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> **893 passed, 0 failed**, 106 warnings (baseline at start of wave: 829 passed).
`git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` -> empty.

## Per-item table

Verdicts for replay fires: W = the audit lists that text as wrong (removal correct); C = the audit does not list it (false removal).

| Item | Status | Evidence |
|---|---|---|
| 1a raise claim needs a reachable raise (own body or one hop); except-only does not count | partial | `check_raise_claims` / `_raise_bad` in page_checks. Tests: fire (no raise), except-only fires, one-hop kept, unreached fires. Replay: 0 fires. tasks:144/162 not caught (see Concerns: name `validate_export_fences` is defined in two modules, so the subject does not resolve). |
| 1b "does not raise" removed when body has a raise | partial | Same check. Test: body raise removes the claim; no-raise body keeps it. Replay: 0 fires; the one `does not raise` sentence on tasks is the ambiguous-name case above. |
| 1c guard hint `exit: return|raise`, "returns without an error", writer sentence | done (unit) | `context._guard_exit`, `_hints`; `writer.SYSTEM_PAGE` has "A guard whose hint says it returns without an error must not be described as an error." Tests: return guard gets both hints; raise guard gets `exit: raise` only; prompt text. Not a replay item (hint is writer input). |
| 2a "X through/via/using Y" with no call edge to Y -> clause removed | done | `check_call_pairs` via-rule (`_VIA_TAIL`, `_one_hop_unbacked`, `_OBJECT_LEAD`). Tests: no edge fires, edge kept, non-code subject never checked. Replay: 0 fires. Tightened after first replay: a span that is itself the object of through/via/using/from/with cannot be the subject (removed a false fire on the goals components). |
| 2b verb-to-callee families ("reconciles", "validates/checks" + noun) | partial | `check_verb_families` / `_family_bad`. Tightened: the verb must lead the clause; singular noun "check" ignored; code spans ignored (removed a false fire on `validate_linked_tasks`); functions with no callees keep their claim. Replay 3 fires: `create_task_in_uow ... reconciles goal links` (tasks; audit tasks:40 family, W), `create_task_in_uow ... validate entity and goal references and reconcile` (key_flows:202, W), `authorize_account_erasure checks the durable operation scope` (C: callees do not name valid/check/scope; the audit does not list it). |
| 3 "the only place / only <file> reads|writes / exclusively" vs facts outside the file | done | `check_exclusive`. Tests: fact outside removes, all inside keeps. Replay: 2 fires, both W (core-auth:34 and :135). |
| 4 counts of endpoints/routes/route modules/tables/models recomputed | partial | `check_counts`. Component endpoints: "calls/consumes" counts consumed pairs, "exposes/provides" counts provided pairs; tables/models count distinct data entities; qualified counts ("16 inventory tables") left alone. Replay 2 fires: architecture "three route modules -> four" (W, arch:75); core-auth "four tables -> six tables" (no audit verdict, unverified). NOT caught: account "four backend HTTP endpoints" (W, truth 10; the understanding holds only 4 consumer pairs for that scope). |
| 5 read facts carry their `if` ("only when ..."); "On each request" + conditional handler removed | partial | `context._hints` (read added to write ops; `enclosing_condition` from page_checks); `check_triggers`. Tests: read under if gets hint, read outside gets none; conditional handler removed, unconditional kept. Replay: 1 fire, key_flows "On each request, `auth_session` reads ..." (W, key_flows:103). The second trigger in the audit (key_flows:111) is not present in the pre-check text in this form. |
| 6a in a sentence that lists code spans and cites one file, keep only spans in that file | partial (unit) | `check_listed_symbols` / `_list_fix`. Tests: absent names dropped, all present kept. Replay: 0 fires. core-auth:55 is not caught because its own sentence cites no file (the file is named in the previous sentence). |
| 6b caller-less class/function: hint "no callers found; do not describe as a used path"; sentence calling it a path removed | partial | `check_unused_paths` (`_defined_in_snap` added: a class defined in the snapshot counts even when its methods were not extracted); `context._hints`. Tests: caller-less facade removed, facade with an outside caller kept, hint emitted. Replay: goals:85 kept, because the call graph has an `__init__` in the same file that calls into GoalService (the audit counts zero external callers; the rule counts any caller). |
| 6c registrations / value references are callers; no "used only by tests" for them | done (unit) | `_test_only` adds `referencing_files` non-test value references (`_get` in a dict registry). Tests: registered handler gets no test-only hint; test-only function keeps it. Not a replay item. |
| 6d removed unit leaves a pronoun-led next sentence -> remove it too | done | `strip_meta` with `_PRONOUN_LED`. Replay: "It has no build scripts, container definitions, ..." (configuration:75, W) removed. Tests cover removed-antecedent and kept-antecedent cases. |
| 7a Sources line holds only citations; shifted Sources lines re-attached | partial | `strip_sources_prose` (prose out; bare `[path:a-b]` kept as a citation, found by replay), `realign_sources` (from earlier in this wave). Unit tests pass. Replay: strip logs 0 fires after the bare-citation fix; realign does not log, so the arch:77-93 shift is not measured here. arch:30 model prose is not present in the pre-check text. |
| 7b `table:` / `fact:` / `context:` tokens stripped | done | `strip_internal_labels` per sentence (`_label_sentence`). Replay: 1 fire, architecture "... is in table:http_endpoints." (W, arch:75). A sentence left dangling ("... is.") goes whole. |
| 7c `[context:none]()` cite dropped | done | Replay: "Sources: [context:none]()" removed (configuration:77, W), logged under meta. |
| 7d meta phrases: "available material", "sources do not show", "snippet does not show", "the provided (code|context|snippets)" | done | `_META_SENT2`. Replay: 7 additional meta removals on top of the baseline 16: overview x2 ("available material ..."), account x2 ("snippet does not show ..."), web tasks x2 ("sources do not show ..."), configuration "It has no build scripts" (6d). Each is an audit survivor (W) or the dangling sentence. |
| 7e empty paragraph with an orphan Sources line -> both removed | done | Replay: core-auth "Sources: [core/auth/__init__.py:1-1]()" removed with its sentence (W, core-auth:91-92). |
| 7f `truncated_tails` in the run report is the list of cut tails (page, text up to 300 chars) | done | `llm.PAGE` contextvar, `Run.tails`, `finish_answer` appends `{page, text}`, `engine_v2` sets `PAGE` per page and reports `truncated_tails` as the list. Test `test_7f` (page and text). Existing Y4 assertion changed (see below). |

## Replay (slice7 `pre_check_pages`, 15 pages)

Harness: `scratchpad/y8/replay2.py` runs the real `validate._clean` on each page's `pre_check_pages` text, with allowed citation labels taken from the text. The understanding is built offline with the same model id as the earlier replay (`anthropic:claude-haiku-5-5`). The planner is not run offline, so component page files are taken from the component scope (`_in_scope_paths`). Output: `scratchpad/y8/replay2_after.json`.

Removal counts:
- Before: 19 `removed_units` (the real slice7 run; `scratchpad/y8/replay.py` reproduces the 19 with the pre-Y8 chain).
- After: **34** removal units through `_clean`: meta 23, count 2, exclusive 2, verb 3, trigger 1, label 1, identifier 1, tidy 1.

Non-meta fires with verdicts:

| Check | Fires | Verdict per fire |
|---|---|---|
| count | 2 | architecture three->four route modules: W. core-auth four->six tables: unverified (no audit entry). |
| exclusive | 2 | core-auth:34 and :135: W, W. |
| verb | 3 | tasks create_task_in_uow reconciles: W (tasks:40 family). key_flows:202 validate/reconcile: W. key_flows authorize_account_erasure checks scope: C. |
| trigger | 1 | key_flows:103 auth_session "On each request": W. |
| label | 1 | architecture:75 table:http_endpoints (sentence removed, the token left it dangling): W. |
| identifier | 1 | tasks "contract.http.provides" (pre-existing check): W. |
| tidy | 1 | configuration "## Build and Deployment" heading dropped once its content was all meta (see Concerns). |

Meta fires: 23, verdict W for the audit's meta survivors and the baseline 16 (all W per the audit's Task 3, which lists no false removals); the one open meta-level item is the empty heading above.

False fires (C): 1 certain (key_flows authorize_account_erasure verb), 1 unverified (core-auth tables count).

Missed W (audit items the replay does not remove): tasks:162 (`validate_export_fences does not raise`; name defined in two modules), account "four endpoints" (truth 10), core-auth:55 symbol list (no file cite in its own sentence), goals:85 facade (same-file `__init__` caller), key_flows:111 (not present as a trigger in pre-check text).

## Assertions changed

1. `tests/backend/understanding/test_und_fixwave_y4.py:237` (`test_run_report_has_truncated_tails_count`): `res.report["truncated_tails"] == 0 == run.counters["truncated_tails"]` -> `res.report["truncated_tails"] == [] and run.counters["truncated_tails"] == 0`. Reason: brief 7f requires the report to hold the list of cut tails. `run.counters["truncated_tails"]` is unchanged, so the other Y4 assertions are untouched.
2. `tests/backend/understanding/test_und_fixwave_y8.py::test_7b_internal_label_is_stripped` (my own test in this wave, written first): the first draft expected `"The routes are in table:x."` -> `"The routes are."`, which is broken prose. It now expects `"Lists are shown in table:x below the summary."` -> `"Lists are shown below the summary."`, and a new test expects a sentence the token leaves dangling to go whole.

## Concerns

- Missed audit W items (listed above): raise rule cannot resolve a name defined twice (`validate_export_fences` in tasks and goals; the rule needs the page's module to choose); account endpoint count cannot see the truth because the understanding holds 4 consumer pairs; core-auth:55 needs the file from the previous sentence; goals:85 is kept because a same-file `__init__` calls into the class.
- Whole-sentence removal for verb, raise, exclusive and dangling-label claims, not the clause alone (the brief said "remove the clause"). The clauses are not separable in these cases; this is a deliberate deviation.
- `authorize_account_erasure checks the durable operation scope` is a false fire the brief's callee rule cannot separate (the callees name neither valid, check nor the nouns). Left as is.
- Configuration page: once its meta sentences go, `tidy_after_removal` drops the empty "## Build and Deployment" heading. That conflicts with the outline rule (keep every H2). Needs an owner decision.
- Replay is offline: the planner's file assignment is replaced by the component scope, and `realign_sources` does not log, so Sources realignment is unverified on this run.
- Test count: this final run collected and passed 893 tests; one earlier run in this session reported 881 and I could not attribute the difference from here.
- Not touched: all functional files (fn_*.py, reach.py, catches.py, graph.py, origins.py, guards.py, ui_errors.py, parsers.py), the six never-touch files, content.py/structure.py/prompts.py.
