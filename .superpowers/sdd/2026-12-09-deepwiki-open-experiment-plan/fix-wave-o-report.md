# Fix wave O report

Status: DONE_WITH_CONCERNS. All of O0-O6 implemented.

Tests: understanding 392 passed (381 + 11 new in test_und_fixwave_o.py); services/routers/schemas 79 passed.
git diff --stat on content.py/structure.py/prompts.py: empty. No CR bytes.

## Items (cause -> change)
- O0 ranges: extraction cut functions short. New `ranges.py` `repair_function_ranges` (py indent scan, ts brace/arrow scan, masks strings/comments/templates), called in `understand.py` before `assign_functions`; end only extended, calls added. 25 fns extended (17 py, 2 ts), 157 calls added; update_task 569-582 -> 569-665 (calls 2->20).
- O1 placement: disagreeing entry walks stopped the cascade. `fn_rules.rule_capabilities` now first-match with fall-through: walk caps, type caps, component owner (share 0.7), entity, else GEN. GEN rules 134 -> 88.
- O2: shared provider walk (UC-TAS-04/05 identical steps); `fn_phrase` plain-text check/calculate/transition templates + `code_like` reject (no raw code in steps); `fn_usecases` ITEM_ONLY_VERBS fix wrong trigger (UC-TAS-06 "fetch tasks").
- O3: `_actors` returns human actor for endpoints with UI link/consumes; `parsers._perm_name` getters no longer preconditions ("get auth redis" gone).
- O4: new `branches.py` `branch_when`; `UCException.when`, `Rule.when`, "(only when ...)" suffix; unconditional exceptions listed first; `sniff_writes` ORM attribute-set update effect (Task update, conditional Goal update).
- O5: `UseCase.pre_evidence`; `uc_body` cites guard declaration (create task: modules/tasks/routes.py:122).
- O6: `field_label` binds by own declaration/screen->class; siblings keyed by (owner, entity, target); inconsistency flag only when one owner's layers differ; `_value_key` number regex. Flags 11 -> 0; "Task title" not "Milestone title".

## Changed assertions
- test_und_fixwave_m.py test_m2_collection_bounds_count_items: "Goal milestones may contain at most 100 items".
- test_und_fn_rules.py test_ui_only_rule_and_gen_capability: single layer not an inconsistency.
No golden changed.

## Not done / limits
- UC-GOA-05 (action.refreshCurrentGoal): raw action key as screen, empty trigger (file has no ui.screen fact).
- Branch qualifiers: Python/indent only; early-`continue` guards get none; source re-read from u.root.
- TS mask has no regex-literal handling.
- Auth endpoints with no UI caller stay "External client".
