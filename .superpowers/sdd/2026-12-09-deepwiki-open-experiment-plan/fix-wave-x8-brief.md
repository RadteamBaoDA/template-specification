# Fix wave X8 — functional wiki, small closing wave (from accuracy-audit-slice-round11.md)

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round11.md (NW1, NL11, NL13, the 8 one-rule rows, the lead-in echo). Previous wave: fix-wave-x7-report.md. Source repo (read-only): C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Files you may change: the functional path only (fn_*, reach, catches, graph, origins, guards, ui_errors, parsers, textutil, lifecycle), plus tests/backend/understanding/test_und_fixwave_x8.py. Engine v2 is frozen.

Each item gets a test that reproduces the defect and a test that keeps the earlier fix.

## Items

1. NW1, the only W left. `state_dependent_rules` (fn_rules.py:676-694) matches a quoted state name in the model-written statement. Match state names only against code text: the rule's guard condition, its raise-site condition, or the fields it reads. Never match against the model's statement. Case: BR-GOA-101 (goal progress reads the milestone `completed` flag, modules/goals/public.py:296-302) must not be listed under the Goal lifecycle's "Rules That Depend on the State".
2. One-rule rows on the old template (8 rows: fn-feature--cap-3f0d8680.md:120, 126, 127, 181, 182, 245-247). Run the X7 joined-condition builder for rows with one rule as well. Order of sources:
   - (a) the rule's own "when" clause, if it is worded;
   - (b) the raise-site condition, as a code span; prefer it over (a) when the rule's clause leaves out a check the raise site has (case BR-GOA-64, the duplicate check);
   - (c) for `x is None` after a read, the X7 "the <entity> is not found" wording.
   "If the condition is not met" is emitted only when (a) to (c) all give nothing.
3. NL11 and the rest of NL9: rules with no user message (`TaskMissing`, `GoalMissing`, code-only `TaskConflict`) whose model sentence and repair were both refused. Before "The condition of this rule could not be worded in business terms." (fn_phrase.py:1287-1290), try in order:
   - the X7 not-found wording;
   - the raise-site condition as a code span.
   Cases: BR-GOA-80, BR-GOA-85, UC-GOA-05 E3, and the three "row is None" rules.
4. NL13, compound conditions. Apply the X7 bare-local refusal and the not-found wording to each "or"/"and" part of a compound condition (BR-AUT-25 "the row is None, or …").
5. Lead-in echo (21 hits). Strip a leading "The request is rejected when" / "the request is rejected when" from a repaired clause before it is put after "when". The resulting text must not read "when The request is rejected when".

Out of scope:
- 55P03 on rules that are not remapped. Fixing it would reverse X4 M5; the owner decides.
- Model qualifier drops.
- Template goals.
- The `disabled` prop shown in mocks.

## Replay and gates
Replay the stub pipeline. For each item, report the count before and after, and whether the earlier fix was kept.

Gates:
- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` passes, from a baseline of 1060;
- the v1 diff is empty;
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
