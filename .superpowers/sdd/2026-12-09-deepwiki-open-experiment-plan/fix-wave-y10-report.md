# Fix wave Y10 report (developer wiki, engine v2, last developer wave)

Brief: `fix-wave-y10-brief.md`. Rules: `implementer-rules.md`. Audit: `deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice9.md`.
Code: `deepwiki-open/api/services/wiki/understanding/` (`page_checks.py`, `validate.py`).
Tests: `deepwiki-open/tests/backend/understanding/test_und_fixwave_y10.py` (new, 49 tests); one changed assertion in `test_und_fixwave_y8.py` (see "Changed assertions").
Replay: `scratchpad/y10/replay10.py` on slice9 `pre_check_pages` (Y9 harness pointed at `slice9-design_run_report.json`). Outputs: `scratchpad/y10/replay9_base.json`, `scratchpad/y10/replay10_after3.json`.

Status: DONE_WITH_CONCERNS (see "Concerns").

## Baseline (before any Y10 edit)

- Replay on slice9 `pre_check_pages` reproduces the generator facts: 40 removal units, meta 29, duplicate 4, identifier 3, citation 2, label 1, verb 1.
- Suite baseline: 978 passed (`scratchpad/y10/suite_base.txt`).

## Per-item table

| # | Item | Root cause | Status | Evidence |
|---|------|------------|--------|----------|
| 1 | Zero-caller path | `GoalConflict.__init__` calls `super().__init__`; the name resolves to `GoalService.__init__` in the same file, so `has_callers` saw a caller. `_callee_names` counted a function's own def-line name as a callee. | Done for the caller count and the "through/via/uses/handles" rule. Partial: decorated route handlers are exempt (Y10-1e), so the `change_password` sentence is kept (missed W). | Fixed in `has_callers` (same-bare-name callers skipped), new `_external_use` (non-test uses outside own methods and def line), `_callee_names` drops own def name, new `check_way_claims` / `_way_bad` / `_decorated`. Tests 1a x5, 1b x8, 1c x1, 1d (verb families) x2. Replay `way` = 2: `component--modules-goals` "Reads go through the `GoalService` facade" (W, correct); architecture "...through `list_deadlines_within`" (C, see Concerns). |
| 2 | Exclusivity on path-form and dotted names | Y9 exclusive check matched only the bare module name; a path (`core/auth`) or dotted (`core.auth`) anchor was not matched and no import was looked up. | Done. The contradicting file must be in the snapshot; otherwise the sentence is kept. | `_ACCESS_PATH`, `_DOTTED`, `_module_anchor`, `_module_bad` (via `import_pairs(snap)`). Tests 2 x5 (path, dotted, public-only import kept, unindexed importer kept, import from inside the module kept). Replay `exclusive` = 1: architecture "Session storage is private to `core/auth`, and other code reaches it only through the public interface." Contradicting in-snapshot importer: `modules/tasks/public.py:25` (`from core.auth.models import Owner`). Audit class W (`apps/worker/main.py:31` is outside the snapshot). |
| 3 | Endpoint count, drop only | No count rule for component pages. | Done. Drop only; a stated number at or above the count is kept. | `_CLIENT_CALL`, `_component_urls` (non-test files of the component scope), `check_endpoint_counts` (component pages only, one scope key). Tests 3 x6 (incl. key_flows "three endpoints" and core-auth "four tables" must-not-fire). Replay `count` = 1: account "This component calls four backend HTTP endpoints under `/api/v1`." Audit class W (the module calls ten). |
| 4 | "Not stored" claims | No check against model columns. | Done. | `_NOT_STORED`, `_CLAIM_VERB`, `_seg_match`, `_stored_bad`, `check_stored_claims`. Tests 4 x4 (column match removed; "computed on the fly" removed; field without a column kept; unknown model kept). Replay `stored` = 1: key_flows "Goal progress is computed from milestones, not stored as a manual value." Audit class W (`Goal` has `manual_progress` and `progress` fields). |
| 5 | Dangling openers | Y8/Y9 rule covered pronouns only. | Done. | `_OPENER` (Its, None, As an example, Also/also, Therefore/therefore, Thus, Hence, In addition, This means) used in `_map_sentences` (chain after a removed sentence), `strip_meta` chain, and the `drop_duplicate_sentences` chain (logged `dangling`). Tests 5 x5. Replay: `dangling` = 1 (architecture "Its goal feature module calls the goal REST endpoints..." after a dropped duplicate; V, its twin is kept). `As an example` after a removed meta sentence (key_flows) is logged as meta; audit class V (dangling, "As an example" has no frame). |
| 6a | Bare citation in a Sources line | Bare `[path:a-b]` was not linked. | Done. Rewrite, not a removal, so not in the removal log. | `strip_sources_prose` links bare cites (`out.append(... st)`). Tests 6a x2. Replay: architecture had 5 bare cites before, 0 after. |
| 6b | Two identical Sources lines in a row | Not merged. | Done. | `merge_sources` (fence-aware). Tests 6b x1. |
| 6c | Stacked Sources lines | Not merged. | Done. Unique cites kept in order. | `merge_sources`. Tests 6c x1, 6 "after prose" x1 (not merged). Replay: 32 `sources-merge` entries; every cite of every merged line is still in the final text, except on the orphan-removal path (Concerns 4). Logged as `sources-merge` (was `sources`). |
| 7 | Six surviving meta clauses | Patterns missing. | Done. Each added at clause level. | `_META_SENT` adds `records?`; `_META_SENT2` adds summaries lists, "summaries available", "file/excerpt/material/snippet does not", "material names/lists", "in these references". Tests 7 x2 (each survivor removed; true sentence with "file" as a noun kept). Replay meta 38 vs base 29 (+9: 6 clauses, "As an example" chain, 2 orphaned Sources lines). |
| 8 | Near-duplicates | Exact-repeat only. | Done for the 0.8 rule and the 5-word floor. Two survivors not caught (Concern 3). | `_NEAR_DUP_SPANS = 0.8`, `_same(k, toks, spans)`, `_near_drops`. `_EXACT_MIN_WORDS = 5`. Tests 8 x4. Replay: architecture pair J = 0.800 with the same code spans, later copy dropped (the Session-storage sentence, `duplicate`). "Mutating calls add CSRF headers." (5 words, exact) dropped, V. |

Overlap values seen (word-set Jaccard):
- architecture `:184` vs `:40`: 0.800, same code spans: fixed by 8.
- web goals `:27` vs `:64`: 0.467, not caught.
- web tasks `:60` vs `:23`: 0.727, different code spans: not caught.
- "Mutating calls add CSRF headers." (5 words): exact repeat, dropped.

## Replay results (slice9 `pre_check_pages`)

Removal entries: base 40 (meta 29, duplicate 4, identifier 3, citation 2, label 1, verb 1). After Y10 (`replay10_after3.json`): 91 (meta 38, sources-merge 32, duplicate 8, dangling 1, identifier 3, citation 2, label 1, verb 1, exclusive 1, way 2, count 1, stored 1).

Non-meta removals, audit class:

| Check | Count | Class | Note |
|-------|-------|-------|------|
| sources-merge | 32 | V | Merged duplicate Sources lines; citations preserved. |
| duplicate | 8 | 6 V, 2 W | V: architecture "web client modules...", "Mutating calls add CSRF headers.", "The React screens...", "The web frontend reaches the backend only over HTTP.", "Persistence is split by module.", tasks "`modules/tasks/public.py` is the facade..." (twin kept). W: architecture "Session storage is private to `core/auth`, so ..." (near-dup 0.8); account "The component calls four backend HTTP endpoints" (count W). |
| dangling | 1 | V | architecture "Its goal feature module..." after a dropped duplicate. |
| exclusive | 1 | W | Architecture ARCH_B, importer `modules/tasks/public.py:25`. |
| way | 2 | 1 W, 1 C | W: `GoalService` facade. C: architecture "...through `list_deadlines_within`" (Concern 1). |
| count | 1 | W | Account "four" (module calls ten). |
| stored | 1 | W | key_flows "not stored as a manual value". |
| identifier | 3 | baseline | Same three as baseline; not re-audited in this wave. |
| citation | 2 | baseline | `[Responsibilities:1-8]()`; same as baseline. |
| label | 1 | baseline | `table:http_endpoints`; same as baseline. |
| verb | 1 | baseline W | modules-tasks "contains the goal reconciliation logic" (the subject has no reconcile callee). Unchanged. |

Meta (38): 29 baseline, +9 new (see item 7). The new ones: "The material names no database or external service explicitly.", "The summary lists no separate key symbols for this file.", "The file does not show how the view model is created", "The summaries available for this component do not name any function symbols", "The context records no other dependencies...", "Goal state is read from the server and not cached as a separate client store in these references.", "As an example, owner login reads..." (dangling, V), and two orphaned Sources lines (Concern 4).

Verb-family fix (1d): the account "`readAccountDeletionStatus` checks `response.ok`..." C removal from the earlier run (after1) is gone: its body names `response.ok`. Verb count went from 2 to 1 (the remaining one is the baseline W).

Harness change: `replay10.py` now also accepts bare-cite labels (`BARE`) as allowed labels. This is harness-only; the engine is not affected. The baseline could not be re-run under the new harness because it needs the pre-Y10 engine, and reverting engine files is not allowed. The `citation` and `identifier` counts match baseline either way.

Last replay run: a bug in the harness (the first patch did not apply) was caught by comparing the output file name; the reported run is `replay10_after3.json` with all final rules.

## Changed assertions (named, with reason)

1. `tests/backend/understanding/test_und_fixwave_y8.py`: `test_2b_validates_object_without_valid_or_check_callee_is_removed` renamed to `test_2b_validates_object_in_a_function_with_no_callees_is_kept`; assertion changed from removal (`n == 1`, empty output) to kept (`out == md and n == 0`). Reason: item 1, the function's own def name was counted as a callee. `quiet()` has no callees, and the Y8 design keeps the claim.
2. `tests/backend/understanding/test_und_fixwave_y10.py` (written in this wave): `test_1b_uses_of_an_uncalled_handler_is_removed` (decorated `change_password`) replaced by `test_1b_uses_of_an_uncalled_plain_function_is_removed` (undecorated fixture, still removed) and `test_1b_uses_of_an_uncalled_decorated_handler_is_kept`. Reason: item 1, Y10-1e, decorated route handlers are reached by their framework.

No other existing assertion changed. v1 files: `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` is empty.

## Gates

- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`: 1050 passed, 0 failed (`scratchpad/y10/suite_after.txt`).
- Y8 + Y10 understanding files: 99 passed before the final CR fix; Y10 file re-run after it: 49 passed.
- v1 diff: empty.
- CRLF: `page_checks.py` 0, `validate.py` 0, `test_und_fixwave_y10.py` 0 (after stripping CR bytes; the file had 481).

## Concerns

1. C removal, not fixed. Architecture "Goal reads go through `getGoal` in the web proposal review and through `list_deadlines_within`..." is removed by the way rule. Its caller is `modules/automations/producers.py:323`, which is outside the 129-file snapshot (`included_dirs` tasks,goals,auth,account,en-us), so the rule sees zero callers. The rule only sees the snapshot. Fix options: pass repo-wide reference names into the check (an engine input change), or keep way claims whose name appears outside the snapshot. Not done. If the production run uses the full repo, this removal is a harness artifact (not verified).
2. Missed W. Decorated route handlers are exempt from all way forms (Y10-1e). The architecture or overview sentence "Account preferences and password changes use `change_password`." is kept. The audit classes it W (preferences use `PUT /api/v1/settings/preferences`). Tradeoff: removing the decorator exemption also removes a true Google route sentence (C). I chose no false removals.
3. Near-duplicate survivors. Goals `:27` vs `:64` (J 0.467) and tasks `:60` vs `:23` (J 0.727, different spans) are not caught by the rule as specified (0.8 with the same spans). Left as is.
4. Orphan Sources cascade. The new meta clauses in item 7 make a whole-line meta sentence, so the following Sources line is removed as orphaned (existing Y8 rule). Two lines go: goals `Sources: [apps/web/src/modules/goals/api.ts:13-79]()` and key_flows `Sources: [core/auth/routes.py:355-414](), [core/auth/dependencies.py:132]()`. Audit-class V under the orphan rule, but the citations are lost.
5. The exclusive rule is module-level. `from core.auth.models import Owner` in `modules/tasks/public.py:25` counts as contradicting "session storage", though only `AuthSession` is session storage. The outcome is W per the audit, but a symbol-level check would be stricter.
6. Test count. Baseline 978 was measured before the Y10 file grew; the current run is 1050. The difference (about 23 beyond the 49 Y10 tests) was not reconciled.
7. Working-tree note. The Y10 test file changed on disk during the session (tool notice); I re-read it, kept the current content, and stripped CR bytes to meet the 0-CR rule. Both changes are reflected above.
