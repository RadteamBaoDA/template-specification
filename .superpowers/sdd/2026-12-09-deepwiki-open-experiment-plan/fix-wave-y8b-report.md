# Fix wave Y8b report (developer wiki, engine v2)

Brief: `fix-wave-y8b-brief.md`. Follows `fix-wave-y8-report.md`.
Code: `deepwiki-open/api/services/wiki/understanding/page_checks.py`, `validate.py`.
Tests: `deepwiki-open/tests/backend/understanding/test_und_fixwave_y8.py` (appended, 7 new tests, all written first and seen failing).
Not touched: functional files (fn_*, reach, catches, graph, origins, guards, ui_errors, parsers), content.py, structure.py, prompts.py.

## Status

DONE_WITH_CONCERNS. Gate green; v1 diff empty; CRLF check 0 on all edited files.
One Y8 verb fire that was correct is no longer fired (key_flows:202). Details under Concerns.

Gate: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> **920 passed, 0 failed**, 106 warnings.
The count is above the 893 baseline because the other workers added tests. In the first run of this wave, 2 X5 tests (`test_x5_2a_*`) failed; they pass when run alone and in the final run (the X5 worker was editing at the time).
`git diff --stat HEAD -- content.py structure.py prompts.py` -> empty.

## Item 1: verb-family call rule (Y8 item 2b)

Rule now (`_family_bad`, `_object_head`): for the verb clause (reconcil* or a leading validates/checks), the stems are the verb stem (`reconcil`; `valid`, `check`) plus the object's head noun (last content word before a stop word or punctuation, stemmed). The sentence fires only when no callee of X (one hop) contains a stem AND X's body text contains no stem.

- Must-not-fire test: `test_2b_y8b_checks_scope_inline_without_callee_is_kept` (the authorize_account_erasure shape: `checks the durable operation scope`, body has `scope`, no callee matches).
- Test: `test_2b_y8b_reconciles_with_object_token_in_body_is_kept` (body has `linked`, the stem of `links`).
- Source check, C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS, `modules/tasks/public.py` `create_task_in_uow`: the body has no `reconcil` and no `link` token (0 matches). The tasks:43 case still fires.

## Item 2: H2 emptied by removals

- An H2 with content in the page as it entered `validate._clean` keeps its heading and gets the line `Not covered by the indexed sources.` under it when removals empty it (`_fill_outline`, `OUTLINE_EMPTY`).
- An H2 empty before the cleanup is still dropped, as Y2 requires (`_drop_empty_h2`, test `test_tidy_heading_without_content_goes_but_h1_and_parents_stay`, unchanged).
- H3 and below behave as before.
- `tidy_after_removal(md, log, before=None)`: new optional `before`. `validate._clean` passes the text as it entered (`entered`). Without this, an H2 emptied by an earlier check (strip_meta) looked empty at tidy time and was dropped; a test covers this (`test_2_y8b_h2_emptied_by_an_earlier_check_keeps_heading_when_before_is_given`).
- Tests: `test_2_y8b_h2_emptied_by_removal_keeps_heading_with_fixed_line`, `test_2_y8b_empty_h3_is_still_dropped`, `test_2_y8b_h2_emptied_by_an_earlier_check_keeps_heading_when_before_is_given`.

## Replay (slice7 `pre_check_pages`, 15 pages)

Harness `scratchpad/y8/replay2.py`, output `scratchpad/y8/replay2_y8b.json`; before = `replay2_after.json` (Y8).

Removal units through `_clean`: **34 -> 31**.

| Check | Y8 | Y8b | Change |
|---|---|---|---|
| meta | 23 | 23 | none |
| count | 2 | 2 | none |
| exclusive | 2 | 2 | none |
| verb | 3 | 1 | -2 (see below) |
| trigger | 1 | 1 | none |
| label | 1 | 1 | none |
| identifier | 1 | 1 | none |
| tidy | 1 | 0 | -1 (configuration H2 kept with the fixed line) |

Non-meta fires after Y8b, with audit class:

| Check | Page | Text | Class |
|---|---|---|---|
| count | architecture | three route modules -> four | W |
| count | component--core-auth | four tables -> six tables | unverified (no audit entry) |
| exclusive | component--core-auth | core/auth/public.py only place reads/writes sign-in sessions (x2) | W, W |
| identifier | component--modules-tasks | contract.http.provides | W |
| verb | component--modules-tasks | create_task_in_uow ... reconciles goal links (tasks:40 family) | W |
| trigger | key_flows | On each request, auth_session reads ... (key_flows:103) | W |
| label | architecture | table:http_endpoints (sentence) | W |

Verb changes:
- `authorize_account_erasure checks the durable operation scope` (Y8 false fire, C): no longer removed. Fixed.
- `create_task_in_uow ... validate entity and goal references and reconcile the linked goals` (key_flows:202, W): **no longer removed**. Regression, see Concerns.

Configuration page: `## Build and Deployment` is kept with `Not covered by the indexed sources.` under it (the replay's final text shows it).

## Concerns

1. **key_flows:202 regression (W fire lost).** The sentence is "... reconcile the linked goals", so its object head noun is `goals`, not `links`. The body of `create_task_in_uow` contains `goal` (the docstring "Goal acceptance", `goal_id`), so the body condition keeps the claim. The brief's rule as written cannot separate this from the tasks:43 case without a special case, which I did not add. The tasks:43 fire (`reconciles goal links`) is kept. Owner decision: accept the loss, or match only the object phrase's head word against the callees and the body's identifiers, not its prose.
2. Callee and body checks now use the object's head noun only. Y8 used the first two nouns for the callee check. This is stricter in the "keep" direction for some sentences. The brief asked for the head noun.
3. The fixed line is not logged as a removed unit (it is an insertion, not a removal), so it does not count in `removed_units`.
4. Pre-existing, not changed: `_callee_names` takes every `name(` in the body, including the function's own `def` line. A function whose name holds a verb stem therefore counts itself as a callee (e.g. `reconcile_links` with a reconcil claim). The brief's rule does not cover this; I left it.
5. The Y2 default (no `before`) treats the input to `tidy_after_removal` as the page state. Only `validate._clean` passes the real pre-cleanup text, so direct callers should pass `before` if they want the Y8b behaviour.
