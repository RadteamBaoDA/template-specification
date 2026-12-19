# Fix wave Z4

Status: DONE_WITH_CONCERNS

Suite: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` = 1290 passed (1261 + 29 new in `tests/backend/understanding/test_und_fixwave_z4.py`). No existing assertion changed.

Gates: engine v1 diff empty; `no_html(_replacement` count 1; CR 0 in page_checks.py, validate.py and the test file; protected files untouched; no git writes, subagents, docker, e2e; no `.env`.

Files: `api/services/wiki/understanding/page_checks.py`, `validate.py` (wiring + `collapse_blank_runs`), new test file.

## Items
1. `_caller_pair`: first code span names a function defined more than once -> None (keep).
2. `check_identifiers`: new `_EXPRESSION` (`\w(`, `...`, `…`) skips the span. A bare space was already no name (`_token`). Not "contains `(`": the Y12-4b regex-in-prose test needs `/(Z\|..` still removed.
3. `check_file_attribution` (new, wired after export claims): "<file>/It/For x, it (also) defines|contains|declares|provides ..." removes the sentence when a listed name (cut at ", which/that/where/when/set by...") is defined in another file and not in this one (`_definers`: functions + def/class). Unknown names and other verbs: kept. The first draft fired false on slice13 core-auth `public.py contains authenticated_session_ref, which returns ... set by require_account`; the relative-clause cut fixed it.
4. Return None: the audit's mechanism was not the Y14 exemption. The `:208` sentence names no function, so no check judged it (and `_none_able` reads only 8 signature lines; the 9-line `_google_link_branch` signature is not even exempt). New `none_claim` in `check_guard_exits`: a no-subject sentence in a paragraph naming a guarded function, with a "returns None" clause, is removed when that function calls a helper that has a `raise` and whose leading verb word shares a stem with the clause (`_lock_owner` / "cannot be locked"; own-name words excluded). `_none_exit`/Y14 untouched. A first version matched any shared noun (`normalize_account_email` vs "accounts") and falsely removed slice13 key_flows `get_active_account`; verb-only matching fixed it.
5. `_PRONOUN_LED` += Within/Of/Among those/these. `_chain_led(text, gone)`: "this <noun>" whose noun is in the removed sentence (not component/module/page/section...). Wired in all four chain sites (`_dangling_after`, `_map_sentences`, `strip_meta`, `drop_duplicate_sentences`). Also `_remove_units` now merges two removals separated only by spaces (it left a leading space on the kept sentence).
6. `collapse_blank_runs` (3+ blank -> 1, not in fences), last step of `_clean_page`.
7. The label is model-written from the writer's `—` name cell (`writer.py:243`); no source string exists. Fixed in `strip_internal_labels` (`_dash_cells`): a cell that is only "Not named in source" becomes `—`.

## Replay (real `validate._clean`, `pre_check_pages`, whole_repo False; harness scratchpad/z4)
- slice17: 75 -> 79 entries. #17, #53, #54 no longer removed (kept). W sites now removed: core-auth `:69` all 4 sentences (2 by file_attribution, 2 by dangling chain), core-auth `:208` sentence (guard). Dangling referents now removed: overview `:30` "Within those...", web goals `:31` "this client". Web goals "Not named in source" -> `—` (2 cells). Architecture blank run collapsed.
- slice17 new removals not right: 1. `It also returns None when the subject or the owner's identity is bound to a different issuer or subject.` (true) is dragged by the existing dangling chain after the right `:208` removal. Collateral, a coverage loss; not cured because it needs clause-level rewriting.
- slice13: 98 -> 98 entries, 0 new fires (right 0, false 0); only blank-run collapses (overview 4 lines, architecture 2). The two false fires seen during development (public.py `which ... set by require_account`; key_flows `get_active_account`) were fixed and are must-not-fire tests.

## Concerns
1. The one chained true sentence above (new false by strict count: 1 on slice17).
2. Item 4 is a heuristic (verb stem vs clause, helper has `raise`, even if caught); unit tests cover core-auth, #82-shape and own-name cases.
3. Item 5 "this <noun>" can chain-remove a true sentence when the noun is shared with a removed one; slice17/13 replays show 1 fire (right).
4. No live run.
