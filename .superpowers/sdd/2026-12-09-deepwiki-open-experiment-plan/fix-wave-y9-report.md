# Fix wave Y9 report (developer wiki, engine v2)

Brief: `fix-wave-y9-brief.md`. Rules: `implementer-rules.md`. Y8 and Y8b reports read first. Audit: `deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice8.md`.
Code: `deepwiki-open/api/services/wiki/understanding/` (`page_checks.py`, `validate.py`, `context.py`).
Tests: `deepwiki-open/tests/backend/understanding/test_und_fixwave_y9.py` (new, 38 tests, written first and seen red), plus two Y8 test edits (listed below).
Replay: `scratchpad/y9/replay9.py` on slice8 `pre_check_pages`. The baseline run (before this wave) reproduces the slice8 run exactly: 43 removal units, same split per check.
Files: no functional file touched (fn_*, reach, catches, graph, origins, guards, ui_errors, parsers, textutil, lifecycle). content.py, structure.py, prompts.py untouched (v1 diff empty).
Not read: no `.env*` file. Note: one read-only `git stash list` was run once by mistake while probing; nothing was stashed, committed or checked out.

## Status

DONE_WITH_CONCERNS. Items 1, 2, 4, 6 and 8 done. Item 3 and item 5 are done as rules but do not catch the audit cases they were written for (the reasons are in the table). Item 7 done. Replay: 0 false removals (no audit C item removed); two false removals from Y8 restored.

Gate: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> **965 passed, 0 failed**, 106 warnings.
Expected from these edits alone: 929 baseline - 4 removed Y8 count tests + 38 new Y9 tests = 963. The 2-test difference is not attributable from here (other workers add tests to these directories, as in Y8b).
`git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` -> empty.
CRLF check: `page_checks.py`, `validate.py`, `context.py`, `test_und_fixwave_y8.py`, `test_und_fixwave_y9.py` all print 0 CR, no BOM.

## Per-item table

Replay fires are on slice8 `pre_check_pages` (15 pages). "C" = a true sentence the audit does not list as wrong; "W" = listed wrong; "V" = vague, dangling, meta or near-duplicate.

| Item | Root cause | Status | Evidence |
|---|---|---|---|
| 1 count rewrite | `page_checks.check_counts` rewrote or removed a number (and its noun phrase) by comparing with facts whose scope the sentence did not match. The Y8 rule created both W counts ("four tables" -> "six tables", "three endpoints" -> "29 endpoints"). | done | Rewrite path deleted (`check_counts`, `_COUNT_RE`, `_TOTAL_PREV`, `_num_*`); removed from `validate._clean`. Y8 count tests (4) and their helpers `_prov`/`_cons` removed. Replay: count fires 2 -> 0. Final text keeps "four tables" (core-auth:135 pre-check) and "three endpoints" (key_flows:49). |
| 2a raise claim: `except ... raise` and validators | `_raise_bad` required the named exception to be raised by name. `validate_entity_references_for_write` raises `ValueError` (not `LookupError`), so the claim was removed (C, removal #22). | done | Any raise statement counts (line start or after an `except X:` on the line; a docstring "raise" does not), in body or one call hop. Unknown body keeps the claim. Replay: raise fires 1 -> 0; sentence restored. Tests: `test_2_1`, `test_2_2`. |
| 2b validators raise by design | A pydantic validator raises by design, so a validator whose body has no raise statement (e.g. only `return value`) was not recognised as raising. | done | `decorators_of` + `_is_validator`: `@field_validator`, `@model_validator`, `@validator` count as raising (both "raises" and "does not raise" claims). Tests: `test_2_3_*` (validator without raise keeps "raises ValueError"; "does not raise" with raise in body removed). |
| 2c trigger removed a raise sentence (#23) | `check_triggers` fired on the bare word "always" ("stored deadlines always identify ..."), and the handler has an `if` (its raise). | done | `_EVERY_REQUEST` now matches "on each request" / "on every request" only. Replay: trigger fires 1 -> 0; sentence restored. Tests `test_2_4_*`. |
| 3 guard exit wording | Guard exits are in the `rule.guard` facts only. The claim check did not exist. Also the "fails" alternative matched "fails closed" (a deny on a `return None` skip, which the audit lists correct, key_flows get_active_account): that was a C removal during development. | partial | `check_guard_exits` (`_guard_kind` from guard facts via `_guard_exit`, now in `page_checks`): bare-return guard removes a clause with "returns an error / returns None / fails with an error"; raise guard rewrites "returns an error" to "raises `X`" (logged as a rewrite). "fails" tightened to "fails with" / "fails (with an) error". Tests `test_3_*` (7, including the fails-closed must-not-fire). Replay: guard fires 0. **The three audit cases are not caught**: core-auth:235 `_google_link_branch` and web tasks:91 `handleSubmit` have no `rule.guard` fact (the guard facts come from frozen `guards.py`; the TS guard is not a fact at all); tasks:180 is a raise claim the item does not cover. |
| 4 test-only on registered handlers | `_test_only` excluded the owner's own file from the value references (`p != fn.path`). The registration `add("goals.get", ..., _get, ...)` sits in `modules/goals/tools.py`, the same file as `_get`, so it was never counted. Decorator registrations were not counted either. | done (root cause found, unit-level) | `context._test_only`: owner-file references count; `_registered_by_decorator` (any decorator other than staticmethod/classmethod/property/setter/getter/pytest/mock/patch). Tests `test_4_dict_value_*`, `test_4_decorator_*`, `test_4_getattr_*`, `test_4_function_called_only_from_tests_stays_test_only`. Probe on the real understanding: `modules/goals/tools.py::_get` `_test_only` = False (was True). Replay cannot show it: the pre-check text is frozen and the hint is writer input. |
| 5 caller attribution | No rule for "X is used by Y", "X is the facade for Y", "Y calls/uses X" with an attribution check. | partial | `check_caller_claims` / `_caller_pair` / `_attributed`: both names known functions; claim stays only when Y's file imports X's file, Y's body names X, or a function Y calls names X. Tests `test_5_*` (5). Replay: 0 fires. **overview:81, overview:101 and key_flows:87 are not caught**: their objects are prose ("the routes", "Goal create and update", "This guard protects Google account linking"), and the brief says never fire when Y is not a known code span. |
| 6 exclusivity phrasings | "private to <module>" and "only through/via" were not patterns; a module (directory) could not be an anchor. | done | `_EXCL` adds "private to", "only through", "only via" (the Y8 "only" already matched the latter two). `_anchor` accepts a file or a module directory (`core/auth`). Same write/read-fact check. Tests `test_6_*` (4). architecture:152 has no read/write claim, so it is kept (contradicting facts are outside the indexed snapshot). Replay: 0 fires. |
| 7a pronoun / ordinal follow-up after a removed unit | `_PRONOUN_LED` needed a verb after It/This/These/They/That. | done | `_PRONOUN_LED`: It/This/These/They/That/Such (any continuation), "The first/second/third/latter/former", "Both", "Each of these", when the previous sentence was removed. Tests `test_7_*`. Replay: meta +5 (see below). |
| 7b list intro left with no items | Not handled. | done | `_drop_orphan_intros` (in `tidy_after_removal`, uses `before`): an intro ending with ":" that had items in the page as it entered the cleanup, and has none now, goes. Tests `test_7_list_intro_*`. Replay: 0 fires on slice8 (no such intro in the pre-check text). |
| 8 near-duplicate sentences | Only exact repeats (after normalising) were dropped. | done | `_near_drops`: word-set Jaccard >= 0.9 on sentences of 8 words or more, earlier kept sentence wins, a Purpose copy gives way to a body copy (same victim rule as exact). Tests `test_8_*`. Replay: duplicate fires 5 -> 7 (see below). |

## Replay (slice8 `pre_check_pages`, 15 pages)

Removal units through `validate._clean`: **43 (baseline) -> 46**.

| Check | Baseline | Y9 | Change and verdict |
|---|---|---|---|
| sources | 4 | 4 | none |
| meta | 27 | 32 | +5 (below). All V. |
| duplicate | 5 | 7 | +2 (below). V (near-duplicate). |
| count | 2 | 0 | rewrites gone (item 1). Both were W-creating. |
| identifier | 2 | 2 | none |
| label | 1 | 1 | none |
| raise | 1 | 0 | C restored (item 2a) |
| trigger | 1 | 0 | C restored (item 2c) |
| guard | 0 | 0 | item 3 |
| caller | 0 | 0 | item 5 |
| exclusive | 0 | 0 | item 6 |
| tidy (list intro) | 0 | 0 | item 7b |

New removals, with audit class:

| Page | Removed text | Class | In audit list? |
|---|---|---|---|
| overview | "It also does not describe the `apps/web` component ..., so this page does not list a web stack." (the earlier clause was already meta) | V | yes (overview:127, dangling and meta) |
| overview | "Sources: [modules/goals/routes.py:1-185]()" after that paragraph | V (cite of a removed paragraph) | no (the audit lists the cut tail; this cite is on a removed paragraph) |
| architecture | "The backend has two feature modules, `goals` and `tasks`." (Purpose copy of a later near-identical sentence) | V (near-duplicate, same fact kept at line 17) | no |
| component--modules-tasks | "The module's facade is `modules/tasks/public.py`." (Purpose copy; same words as line 40) | V (near-duplicate) | no |
| component--apps-web-modules-tasks | "It types each task with the `Task` interface ..." (antecedent sentence was meta) | V (dangling) | yes (web tasks:77) |
| configuration | "It also covers build and deployment and the environments ..." | V (dangling, meta) | yes (configuration:28) |
| configuration | "The first is `public_origin` ..." and "The second is `secure_cookies` ..." (facts are true; ordinals dangling) | V (dangling). Content is correct; removal follows the brief's rule. | yes (configuration:79) |

C removals in the Y9 replay: **0**. Y8 C removals restored: 2 (raise, trigger), plus 2 W-creating count rewrites no longer made.

Audit W items after this wave (slice8 page:line), from the replay final text and the rules:
- Fixed by a rule: configuration:79 and :28 (V), web tasks:77 (V), overview:127 (V).
- Count W items no longer created: core-auth:135 "six tables", key_flows:49 "29 endpoints".
- Not caught: core-auth:235, web tasks:91 (no guard fact); tasks:180 (raise claim); overview:81, overview:101, key_flows:87 (object not a code span); architecture:152 (no rule when counter-facts are outside the snapshot); goals:126 and key_flows:69 (writer hint now correct; pre-check text frozen, so the replay cannot show it).

## Tests changed or removed (named, as the brief requires)

1. Removed `tests/backend/understanding/test_und_fixwave_y8.py`: `test_4_provider_counts_are_recomputed`, `test_4_matching_counts_are_kept`, `test_4_component_consumer_count_is_recomputed_from_its_files`, `test_4_unclear_scope_removes_the_number_keeps_the_noun`, and helpers `_prov`, `_cons`. Reason: item 1 (counts are never rewritten or removed by code).
2. Changed `test_und_fixwave_y8.py::test_1a_raise_only_in_except_clause_is_removed` -> renamed `test_1a_raise_in_except_clause_is_kept`, assertion flipped (`out == md and n == 0`). Reason: item 2a (a raise inside an except clause counts as raising, per the brief).
No other existing assertion was changed.

## Concerns (for the owner)

1. Item 3 does not catch the audit's guard cases (no guard fact for `_google_link_branch` or the TS `handleSubmit`; `guards.py` is frozen). Decision needed: a guard fact for TS handlers, or accept the miss.
2. Item 3 deviates from the brief wording: "fails" is claimed only as "fails with" / "fails (with an) error". Reason: "fails closed" (get_active_account, key_flows) was a C removal in the replay.
3. Item 2 loosened the raise check: any raise counts, so a claim that names an exception the body never raises (while raising another one) is no longer caught. Brief-specified; the W for tasks:162 was already out of reach.
4. Item 2c dropped the bare word "always" from the trigger words. A genuine "always reads X when Y" trigger is now kept (safe direction).
5. Item 4 also treats any non-accessor decorator (e.g. `@lru_cache`) as a registration, so such functions are no longer labelled "used only by tests". Safe direction; affects the writer hint only.
6. Item 5 is narrow by design: only function-to-function claims with a relation word. Overview and key_flows W cases are prose objects.
7. Item 7a: the pronoun/ordinal rule keys on "the previous sentence was removed", a proxy for "its antecedent was in the removed unit". A kept sentence can be lost if it starts with "It"/"The first" after an unrelated removal. The replay shows only the audit's V cases.
8. Item 8: "The module's facade is `modules/tasks/public.py`" has the same word set as the sentence at line 40 (different order), so the Purpose copy goes; the fact stays at line 40.
9. Not done, by design: the "AI-proposed" wording and the "progress is derived" / "do not change stored state" over-general negatives (brief: out of scope).
