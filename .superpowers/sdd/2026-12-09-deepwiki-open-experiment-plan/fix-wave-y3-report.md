# Fix wave Y3 report

Status: DONE_WITH_CONCERNS (item 3: no code change; see below)

Tests:
- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> 671 passed (before the wave, the understanding folder alone: 568 passed). Transient failures in `test_und_fixwave_x2.py` appeared twice while the other worker was editing `fn_usecases.py`/`fn_phrase.py`; the same file passed on re-runs (14 passed). Those modules do not use the functions changed here.
- `tests/backend/understanding/test_und_fixwave_y3.py` -> 17 passed.
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` -> empty.
- CR check (`count(b'\r')`) = 0 for `test_und_fixwave_y3.py`, `page_checks.py`, `validate.py`, `engine_v2.py`.

Files changed (mine): `api/services/wiki/understanding/page_checks.py`, `validate.py`, `engine_v2.py`; new `tests/backend/understanding/test_und_fixwave_y3.py`; one assertion input changed in `tests/backend/understanding/test_und_fixwave_y2.py` (see "Changed assertions").

## Per item

### 1. Path-like code spans — FIXED
- Real cause: `_known` (the `/` branch) accepted a path only when it was a prefix or suffix of a snapshot path. `src/modules/` is in the middle of `apps/web/src/modules/...`, so the bullet was removed. `apps/web/` was accepted (prefix).
- Change: `page_checks.py` `_known`, `/` branch: `any(f"/{p}/".find(f"/{t}/") >= 0 for p in paths) or t in text` (whole segments, anywhere in the path).
- Check: `fetchTasks` is in `apps/web/src/modules/tasks/api.ts`, `getGoal` in `apps/web/src/modules/goals/api.ts`; `apps/web/src/modules/` exists. `apps/web/modules/tasks` (removed sentence, no such directory) is still removed.
- Tests: `test_path_span_that_is_a_middle_subpath_is_kept` (FAILED before, passes now), `test_path_span_that_is_not_a_subpath_is_removed`, `test_path_span_matches_whole_segments_only`.

### 2. Clause-level meta removal — FIXED
- Real cause of the wholesale removal of the two sentences: `strip_meta` removed any sentence where `_is_meta` matched (no clause split).
- "Key settings" sentence (log entry 14): it is NOT a meta match. `_is_meta` on the full logged text is False (no meta phrase in it). The logged text is the whole last line of the Architecture section, cut off at "maximum back" (writer truncation). It was removed by the section-end cut (`_cut_line`, returns None because `**Configuration.**` has no sentence end, so the whole line goes). So the removal is the unfinished-tail rule, not a meta pattern. The brief's hypothesis (code-span guard did not hold) does not apply: `_META_SENT` has no code-span guard by design, but it did not match here. The log labels cut-off lines as `meta` (check name unchanged).
- Change: `page_checks.py` `_CLAUSE_SEP`, `_LABEL` (l.~45), `_clause_pieces`, `_clean_sentence` (before `strip_meta`), and `strip_meta` now calls `_clean_sentence` per sentence. Splits only at `;`, `, but `, `, so `, ` but ` outside code spans and parentheses. Kept clauses: first capitalised, adjacent kept clauses keep their separator, a gap becomes a full stop; the bold label stays with the kept text. Logged: each removed clause (its end mark goes with the last clause); a sentence with no kept clause is logged whole, as before.
- Extra, not in brief (needed by the replay, see table): (a) an elliptical clause starting `not|no|nor|none|any|neither` after a meta clause joined by `but` is meta too ("The provided context shows the calls but not any local store or cache." would otherwise keep the fragment "Not any local store or cache."); (b) `_META_SENT2` gained `(listed|shown|given|described) in the outline` (the Build and deployment sentence would keep "are listed in the outline.").
- Tests: `test_meta_clause_is_removed_and_the_other_clause_is_kept`, `..._after_a_comma_but_...`, `test_kept_clause_after_removed_meta_clause_is_capitalised`, `test_bold_label_stays_with_the_kept_text`, `test_clause_split_never_happens_inside_a_code_span_or_parentheses`, `test_sentence_whose_clauses_are_all_meta_is_removed_whole` (passes before and after: pins existing behaviour), `test_elliptical_but_not_...`, `test_listing_in_the_outline_...` (the last two were written after the code change, from the replay output shown in the table, not first seen failing).

### 3. Fragments in the log — NO CODE CHANGE (concern)
- Reproduced both cases offline (`strip_meta`): `"## Flows\n\nFirst kept sentence. Before reconciliation, the goals are locked by reading them with \`session.scal"` -> log text is exactly the removed tail; `"**UI actions.** The account delet"` -> same. Both are the unfinished last line of an H2 section.
- Real cause: not the splitter (a sentence split needs `. ` or `? ` followed by a space, so it can never end mid-word; code spans are masked), not a slice by offsets, not log truncation. The writer returned a section cut at its output limit: `writer._guarded` retries once when `is_unfinished` is true, then keeps the retry output even if it is still unfinished. `_cut_line` then removes the unfinished tail, which is its designed job. The logged text is exact (b holds).
- Brief rule (a) cannot hold for a truncated tail: the removed unit necessarily ends at the truncation point (inside a word or code span). Changing the boundary would keep or remove more text than was cut. The real fix is upstream (writer.py `_guarded`: do not accept an unfinished section, or re-request it), which is a generation change, not a checks change. Not done.
- Page text left behind for these two cases: no damage found. Both were the last line of their section (Entry Points and State Changes), with no Sources line after them.
- Tests: `test_cut_off_tail_with_code_span_is_removed_and_logged_exactly`, `test_cut_off_bold_label_line_is_removed_and_logged_exactly`. They pass on the current code (pinning the correct behaviour); there was no failing state to observe.

### 4. Text before the removing checks — FIXED
- Change: `validate.py` `Validation.pre_check_md` (set to the md entering `_clean`); `engine_v2.py` `_Out.pre`, `pre_check_report(results)` (page key -> text; falls back to the page content when no check ran), report key `pre_check_pages`. Only engine v2.
- Test: `test_validation_keeps_the_text_before_the_removing_checks` (FAILED before: no attribute), `test_pre_check_report_keeps_the_text_before_removal_per_page`.
- Not verified on a real run: the slice5 run report does not contain the pre-check text.

### 5. Dotted config keys in table rows — FIXED (rule as the brief says)
Decided by the code in `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS`:
- `goals.enabled`: `modules/goals/descriptor.py:16` `enabled: bool = True` (package `goals`) -> real, kept now.
- `goals.erasure_order`: `modules/goals/descriptor.py:39` `erasure_order: int = 60` -> real, kept now.
- `tasks.version`: `modules/tasks/descriptor.py:14` `version: str = "1.0.0"` -> real, kept now.
- `goals.accepted_proposals`: not a field of any descriptor; only a DB column in `infrastructure/postgres/migrations/versions/0001_init.py:1719`; its row cites no file. Removal RIGHT, still removed.
- Change: `page_checks.py` `_declares` (new), `_known` 2-segment branch (`cited` argument: a package-name match plus a declaration in the file cited on the same line), `_cited` (new, collects the snapshot files named by code spans on the same line), `check_identifiers` passes `cited` for dotted two-segment names only.
- Tests: `test_config_key_declared_in_the_file_cited_in_its_row_is_kept` (FAILED before), `test_config_key_without_a_cited_file_or_missing_field_is_removed`.

## Changed assertions / golden differences
- `test_und_fixwave_y2.py::test_meta_escaped_phrasings_are_removed`: input sentence "The context reports 317 more generated rows, so the list is not exhaustive." shortened to "The context reports 317 more generated rows." Reason: Y3-2 keeps the clause "so the list is not exhaustive" (no meta pattern); the expected output and the meta removal of the first clause are unchanged. No expected value changed.
- No other existing assertion changed.

## Table: the 42 logged removals of slice5 (`slice5-design_run_report.json` `removed_units`)
Classification = whether the removal was right, and whether the current code still removes it. Replay: the logged text put back into a page, with the real repo snapshot (`C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS`, no Understanding names) and the new `strip_meta` / `check_identifiers`. Script: `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/y3/classify.py`.

| # | page | check | class | evidence |
|---|---|---|---|---|
| 0 | overview | meta | WRONG-now-fixed | ", so" clause "That part only lists the runtime configuration constants defined in code" is kept now |
| 1 | overview | meta | RIGHT | pure "The context does not include build or run commands." |
| 2 | overview | meta | WRONG-now-fixed | brief item 2 example; now keeps "The `multi_workspace_enabled` flag is referenced in `modules/goals/tools.py`." |
| 3 | overview | meta | RIGHT | "The provided context does not name a database..." and "this page does not list any" (META_SENT2) |
| 4 | overview | identifier | WRONG-now-fixed | item 1; `apps/web/`, `src/modules/` real; `fetchTasks` in `apps/web/src/modules/tasks/api.ts`, `getGoal` in `goals/api.ts` |
| 5 | overview | identifier | WRONG-now-fixed | item 5; `goals/descriptor.py:16` `enabled: bool = True` |
| 6 | overview | identifier | WRONG-now-fixed | item 5; `goals/descriptor.py:39` `erasure_order: int = 60` |
| 7 | overview | identifier | WRONG-now-fixed | item 5; `tasks/descriptor.py:14` `version: str = "1.0.0"` |
| 8 | overview | identifier | WRONG-not-fixed | span `ui.action:onConfirm` is a label prefix, not a repo name; the fact (goal deletion in `goal-detail.tsx`, `deleteGoal` there) is real; the prefix rule is not in the brief |
| 9 | overview | identifier | WRONG-not-fixed | `ui.action:AcceptPlanButton.onClick`: `AcceptPlanButton` in `proposal-review.tsx`, `confirmAcceptance` there; same prefix issue |
| 10 | overview | identifier | WRONG-not-fixed | `ui.action:DeleteTaskDialog.confirm`, `TaskActions.delete`: both exist in `task-detail.tsx`; same prefix issue |
| 11 | overview | identifier | WRONG-not-fixed | `ui.action:action:submit` in `change-password-dialog.tsx` (file exists); same prefix issue |
| 12 | overview | identifier | WRONG-not-fixed | `ui.action:submit` in `account-deletion.tsx` (file exists); same prefix issue |
| 13 | architecture | meta | RIGHT | "This page describes how the system is divided..." (META_SENT2) |
| 14 | architecture | meta (cut) | RIGHT | section-end unfinished line, cut at "maximum back"; no meta phrase in it (see item 2) |
| 15 | architecture | identifier | RIGHT | `table:http_endpoints` is a pointer to a page table, not a repo name; sentence is page meta |
| 16 | component--core-auth | duplicate | RIGHT | the same sentence stays once in `component--core-auth.md` line 92 ("Most route...") |
| 17 | component--core-auth | identifier | RIGHT | `authorize_owner_write` is not a repo name; the repo has `_authorize_owner_write` (`core/auth/dependencies.py:199`): wrong name in the page |
| 18 | component--core-auth | identifier | RIGHT | `auth.session_current_check`: no match in repo |
| 19 | component--core-auth | identifier | RIGHT | `auth.actor_account_missing`: no match |
| 20 | component--core-auth | identifier | RIGHT | `auth.actor_in_lock_set`: no match |
| 21 | component--modules-goals | meta | RIGHT | "The provided material does not list any events..." (META_SENT2) |
| 22 | component--modules-goals | identifier | RIGHT | `goals.accepted_proposals`: no descriptor field (item 5) |
| 23 | component--modules-goals | identifier | RIGHT | `goal_update_revision_mismatch`, `delete_goal_revision_mismatch`: no match |
| 24 | component--modules-goals | identifier | RIGHT | `reconcile_goal_count_guard`: no match |
| 25 | component--apps-web-modules-account | meta | RIGHT | "The file defines no key symbols." (META_SENT2) |
| 26 | component--apps-web-modules-account | meta | RIGHT | same sentence, second copy |
| 27 | component--apps-web-modules-account | meta | RIGHT | "...in the provided context." (META_SENT2) |
| 28 | component--apps-web-modules-account | meta | RIGHT | "The context does not name any events..." |
| 29 | component--apps-web-modules-goals | meta | WRONG-now-fixed | clause "This component does not expose any endpoints, events, or calls of its own." is kept now (a claim about the component) |
| 30 | component--apps-web-modules-goals | meta | RIGHT | "The provided context shows the calls but not any local store or cache." now removed whole (elliptical rule) |
| 31 | component--apps-web-modules-tasks | meta | WRONG-now-fixed | item 2 example; now keeps "The title is required at the UI layer only." |
| 32 | key_flows | meta | RIGHT | "This page describes the main user and system flows..." |
| 33 | key_flows | meta | WRONG-not-fixed (judgement) | kept clause "The transitions above are described by the guards and checks that control them." is a page-structure claim, not a code fact; no pattern for it |
| 34 | key_flows | meta (cut) | RIGHT | section-end unfinished tail (item 3) |
| 35 | key_flows | meta (cut) | RIGHT | section-end unfinished tail (item 3) |
| 36 | key_flows | duplicate | RIGHT | the copy in Entry Points (`key_flows.md:36`) stays |
| 37 | key_flows | identifier | RIGHT | `read_deletion_operation_by_receipt`: no match (the page itself says `receipt_operation`) |
| 38 | configuration | meta | RIGHT | "...listed in the outline but the provided context does not describe them." now removed whole (outline pattern added) |
| 39 | configuration | meta | RIGHT | "...shown in the context." (META_SENT2) |
| 40 | configuration | meta | RIGHT | "The provided context does not describe how the repository is built..." |
| 41 | configuration | meta | RIGHT | "The provided context does not name the environments..." |

Totals: RIGHT 28, WRONG-now-fixed 8 (0, 2, 4, 5, 6, 7, 29, 31), WRONG-not-fixed 6 (8-12, 33).

## Not verified / not done
- Item 3 code fix (see above). Writer-side truncation is the cause.
- Truncated prose followed by its Sources line is not cut: `_cut_ends` looks only at the last non-blank line of a section. Example in the same run: `key_flows.md` line 133 "...If the revision has reached its maximum, it" followed by a Sources line. Not in the four items; not changed.
- `ui.action:` label prefix (table rows 8-12): not in the brief; left.
- Slice5 pre-check text cannot be checked (not in the run report; raw writer output not cached).
- The Key-settings cause (item 2) is from the log text and the code path; I could not see the pre-removal page.
- Tests for items 1, 2 (first five), 4, 5 were seen failing before the code change (8 failures). Item 2's last two tests and the pre-check report test were added after the code.

## Needed from the other side
- Writer (`writer.py` `_guarded`): an unfinished section is accepted after the retry. Decision needed on whether to drop or re-request it (affects items 3 and the cut rule).

## Concerns
- Adding `(listed|shown|given|described) in the outline` to `_META_SENT2` and the elliptical "but not" rule go beyond the brief's list; both are needed to keep replay entries 30 and 38 removed. Owner can overrule.
- A kept clause is judged only by the patterns; entries 29 and 33 keep page-claim clauses. Decision for the owner.
