# Fix wave Y6 report

Status: DONE_WITH_CONCERNS

Tests (from `deepwiki-open/`):
- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> 746 passed, 0 failed.
- `test_und_fixwave_y6.py` 17 passed; `test_und_fixwave_y5.py` 11 passed (one assertion changed, see below).
- The 3 failures at start: `test_last_segment_in_the_cited_line_wins_over_the_owning_function` (y6), `test_key_in_parentheses_alone_is_dropped` (y5, now a deliberate change), `test_key_that_is_a_table_cell_gets_the_config_field_name` (y5).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` -> empty.
- CR check (`count(b'\r')`) = 0 for `page_checks.py`, both test files.
- No commit, stash, checkout or reset. `.env` not read. No subagents.

## Files changed
- `api/services/wiki/understanding/page_checks.py` only. Y6 changes:
  1. Rule 1 "every segment in the cited file" exception: `_all_segments_in_file` now ignores string literals (`_code_text`, cached). Cause of the `goals.enabled` failure: the fixture's error message `'... distinct goals'` contains the word `goals`, so the key looked real and was never rewritten, and then the identifier check removed the sentence. Literal-only matching is what the test requires.
  2. Table cell: `_rewrite_span` recognises a whole cell in any column (`| x | `span` | y |`), not only the first column.
  3. Identifier check: a fact key whose every segment occurs in its cited file is known (not removed), as the brief says ("treated as real"). Without this, `AcceptPlanButton.onClick` and `TaskActions.delete` were rewritten to nothing and removed.
  4. Spans written by a rewrite (`made`) are known to the identifier check, so a rewritten span is never removed afterwards.
  5. `real`-style check is lazy per token (`facts.get(tok)`), not per fact on every call (speed).
- `tests/backend/understanding/test_und_fixwave_y5.py`: ONE assertion changed, `test_key_in_parentheses_alone_is_dropped`. Old expectation `Requests are capped per user.` now `Requests are capped (a check in `lock_owned_goal_links`) per user.` Why: the y6 brief orders the rules as rule 3 (rule fact with a known function -> "a check in") before rule 6 (parenthesis dropped only when nothing else applies). `goal_ids_limit_guard` is a rule fact with a known function, so rule 3 wins. The y6 test `test_span_alone_in_parentheses_is_dropped_with_the_parentheses` keeps the parenthesis drop for a key with no function.
- `writer.py`, `engine_v2.py`, `validate.py`: unchanged in this wave.

## Rule check against the brief (`_rewrite_span`, first match wins)
1. Last segment in cited lines -> the segment: implemented. Key with every segment in the cited file -> kept: implemented (string-literal aware).
2. UI action with a label -> `the "<label>" action in <comp>`: implemented, but it does not fire on the slice6 data (see concern 2).
3. Rule fact with a known function -> `a check in <fn>`: implemented.
4. Other fact with a known function -> `<fn>` or `the handler in <fn>` after a call verb directly before the span: implemented.
5. Table cell only the span -> rules 1-2 else `—`; cell with other text -> rules 1-4: implemented (any column).
6. Parenthesis holding only the span dropped; subject at sentence start not dropped; else the unit is removed as before: implemented. The "object right after a verb" test is not implemented (concern 4).
- Sentence start capitalised: implemented. Rewrites logged as `{from, to}` for the report (`rewritten_units`).

## Replay: slice6 `pre_check_pages`
Understanding: the same cached Understanding as the y5 replay (`scratchpad/y5/u.json`). Repo `~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`. Scripts: `scratchpad/y6/rewrites.py`, `scratchpad/y5/replay.py`.

Totals: 34 rewrites, 0 identifier removals left on any page (y5: 31 removals, of which the replay now resolves 30 by rewrite and 6 by the real-name rule; see classification).

Rewrites (from -> to :: sentence as it reads after the rewrite):
- overview: `goals.enabled` -> `enabled` :: table row `| `enabled` | True | Goal module enabled flag |`
- overview: `goals.erasure_order` -> `erasure_order` :: table row `| `erasure_order` | 60 | Goal erasure ordering |`
- overview: `tasks.version` -> `version` :: table row `| `version` | 1.0.0 | Task module version |`
- overview: `account.change.password` -> `password` :: "Changing a password runs `submit` in the change-password dialog, reached from `password`."
- overview: `shell.sign.out` -> `out` :: "Signing out runs `out`." (WRONG wording, see concern 1)
- architecture: `goals.enabled` -> `enabled` :: "Feature availability is set through `enabled`, and multi-workspace behavior is controlled by `multi_workspace_enabled`."
- core-auth: `auth.account_lifecycle_lock` -> `lock_account_lifecycle` :: "... and `lock_account_lifecycle` reads the owner row to serialize lifecycle changes."
- core-auth: `account_session.token_missing` -> a check in `_account_session` :: "- the session token is missing (a check in `_account_session`);"
- core-auth: `account_session.row_missing_or_expired` -> a check in `_account_session` :: "- the session row is missing or expired (a check in `_account_session`);"
- core-auth: `account_session.idle_timeout` -> a check in `_account_session` :: "- the session has been idle longer than the configured idle timeout (a check in `_account_session`);"
- core-auth: `account_session.account_inactive` -> a check in `_account_session` :: "- the account no longer exists or is inactive (a check in `_account_session`);"
- core-auth: `_current_session:not-bootstrap` -> a check in `_current_session` :: "- the row does not belong to an instance operator (a check in `_current_session`)."
- core-auth: `_allow_attempt:throttle` -> — :: table row `| — | Per-address or global attempt limits are exceeded | Throw |`
- core-auth: `_valid_csrf:missing-input` -> — :: table row, first cell
- core-auth: `_valid_csrf:expiry-window` -> — :: table row, first cell
- core-auth: `_csrf_signature:secret-missing` -> — :: table row, first cell
- modules-goals: `create_goal_insert` -> `create_goal` :: "`create_goal` adds a new `Goal` row with `session.add` (`create_goal`)."
- modules-goals: `reconcile_goal_update` -> `reconcile_task_milestone` :: "Within the update path, `reconcile_task_milestone` assigns `goal.milestones` and `goal.progress`, ..."
- modules-goals: `lock_goals_read` -> `lock_owned_goal_links` :: "`get_goal` uses `session.scalar`, while `list_goals` and `lock_owned_goal_links` use `session.scalars`."
- modules-goals: `goal_update_revision_mismatch` -> A check in `update_goal` :: "A check in `update_goal` and a check in `delete_goal` throw when the caller's `expected_revision` differs from `goal.revision`."
- modules-goals: `delete_goal_revision_mismatch` -> a check in `delete_goal` :: same sentence
- modules-goals: `goal_update_revision_exhausted` -> A check in `update_goal` :: "A check in `update_goal`, a check in `delete_goal`, and `revision_exhausted` throw once `goal.revision` reaches `MAX_REVISION`."
- modules-goals: `delete_goal_revision_exhausted` -> a check in `delete_goal` :: same sentence
- modules-goals: `goal_ids_limit_guard` -> A check in `lock_owned_goal_links` :: "A check in `lock_owned_goal_links` allows at most two unique goal IDs."
- modules-goals: `goal_link_missing_guard` -> A check in `lock_owned_goal_links` :: "A check in `lock_owned_goal_links` throws when any requested goal ID is not found."
- modules-goals: `reconcile_goal_count_guard` -> A check in `reconcile_task_milestone` :: "A check in `reconcile_task_milestone` throws when more than two locked goals are involved."
- modules-goals: `get_goal_missing` -> A check in `get_goal` :: "A check in `get_goal` throws when a goal lookup returns nothing."
- apps-web-modules-goals: `title-required` -> — :: table row `| — | `title` | required, UI layer | `goal-form.tsx` |`
- apps-web-modules-goals: `title-max-length` -> — :: table row, first cell
- apps-web-modules-goals: `progress-range` -> — :: table row, first cell
- configuration: `goals.enabled` -> `enabled` :: table row `| `enabled` | True | modules/goals/descriptor.py:16-16 |`
- configuration: `goals.erasure_order` -> `erasure_order` :: table row
- configuration: `tasks.id` -> `id` :: table row `| `id` | "tasks" | modules/tasks/descriptor.py:12-12 |`
- configuration: `tasks.version` -> `version` :: table row `| `version` | "1.0.0" | modules/tasks/descriptor.py:14-14 |`

The sentence column is the rewritten line as it reads; for a few rows with several rewrites in one line, the first rewritten line is shown.

## Classification of the 31 identifier removals of the Y5 run
- KEPT-REWRITTEN: 25. Overview 0-2, 5-6; architecture 7; core-auth 8-22 (incl. 13 table row, now `—`); configuration 27-30.
- KEPT-AS-REAL (brief rule 1 exception, not rewritten, not removed): 6. Overview 3 and 4 (`AcceptPlanButton.onClick`, `TaskActions.delete`, `DeleteTaskDialog.confirm`: every segment is a word in the cited file); apps-web-goals 23-26 (`validation.title.required`, `validation.milestones.max`, `proposal.tasks.due`, `item.due_at.timezone`: rule facts whose segments are ordinary words in the cited file). The last four are invented keys, see concern 3.
- STILL-REMOVED-RIGHT: 0. STILL-REMOVED-WRONG: 0.
- Y5 replay had 2 STILL-REMOVED-WRONG (overview 3 and 4) and the architecture one (7) is now fixed by the `enabled` rewrite.

## Concerns
1. Rule 1 gives poor spans for generic last segments: `shell.sign.out` -> "Signing out runs `out`." (`out` is a word in the cited lines). `account.change.password` -> `password`. The brief's literal rule 1 produces these; a stop-word or identifier-shape test on the last segment would fix it. Owner decision.
2. Rule 2 (UI action with a label) does not fire on the slice6 facts: `ui.action` facts carry `label_key` (`shell.sign.out`, `delete.task`), not `label`. Rule 4 is used instead. Add a `label_key` lookup in the text side if the controller wants label phrases.
3. Four invented keys are kept as real: the brief's "every segment occurs in the cited file" test is satisfied by ordinary words (`validation`, `title`, `required`, `milestones`, `proposal`, `tasks`, `timezone`). Literal occurrence in the file is a weak signal for dotted keys. Tighten (e.g. adjacent-pair or identifier-only match) if the owner wants these rewritten.
4. Parenthesis drop (rule 6) has no verb test: "the span is not the object right after a verb" is not checked. Verb detection is not available without POS; the current rule only excludes a span at sentence start.
5. The replay uses the cached Understanding from Y5 (not the live run); figures are approximate as in Y5.
6. The y5 test change above is the only change to an earlier test.
