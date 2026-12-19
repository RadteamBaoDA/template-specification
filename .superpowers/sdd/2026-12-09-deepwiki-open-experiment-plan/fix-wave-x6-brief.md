# Fix wave X6 — functional wiki, from accuracy-audit-slice-round9.md

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round9.md (items N*, NL*, with page:line and source file:line). Previous wave: fix-wave-x5-report.md (this folder). Source repo (read-only): C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Files you may change: functional path only — fn_*, reach, catches, graph, origins, guards, ui_errors, parsers, textutil, lifecycle — plus tests/backend/understanding/test_und_fixwave_x6.py. Engine v2 files are being edited by wave Y9; do not touch them.

Every item needs two tests: one that reproduces the slice18 defect, and one that keeps the round-8/round-9 fix it must not undo.

## Items

1. Shown binding through props (NL1–NL4: 12 correct Shown cells lost). The 409 handlers are at task-detail.tsx:180, goal-form.tsx:116, proposal-review.tsx:117 and task-form.tsx:146. X5 item 1 dropped error panels that sit in a sibling or child component.
   - New rule: follow the mutation's error value (the `error` of the mutation or hook the trigger calls) through props and the variables it is assigned to, within the same file or one import hop. Text that reads that value is bound to this use case.
   - Text that does not read the value of this use case's mutation is never bound. This keeps the N11–N21 removal: no task-list text on UC-GOA-08.
2. Remapped statements keep the raise-site condition (NL5: 55P03 "lock busy"). When X5 item 4 builds the remapped statement (new status and message), the "when …" clause comes from the raise site on that path. Rows affected: change password E2, login E6, BR-GEN-42.
3. Item 34. When the use case's path catches and re-raises with a different status or message, remove the raw raise-site rule id from that use case's rule list. Login no longer links BR-GEN-42 with the 409 text. The catalogue keeps the rule.
4. Guard operand origin (3 W: UC-GOA-07 E9, UC-GOA-08 E9 and the catalogue rule; modules/tasks/public.py:553-554, 581).
   - Resolve each guard operand one hop and tag where its value comes from:
     - `payload`: a request body, query or path parameter;
     - `db`: the result of a read/query/load/get call, or a locked-row load;
     - `other`.
   - Pass the tag to the phrasing step. Reject a model-worded statement that says "supplied", "given", "provided", "in the request" or "with the request" about an operand not tagged `payload`. Fall back to the code-built statement.
   - For two `db` operands read at different points (an unlocked read, then a locked read), the code-built statement says "changed between the first read and the locked read".
5. Restated conditions (N34: "Invalid CSRF token … when the CSRF token is invalid"). Drop a "when" clause whose content words are a subset of the message's content words. Use the raise-site guard condition instead if one exists; otherwise omit the clause.
6. Losses not restored by X5:
   a. Field Limits "Task title at least 1 character". Find which X3/X4/X5 change dropped the min_length=1 row, and restore it.
   b. Break arms on mark task (only 1 is back, round 7 had more). Find the cause and restore them, or report why they cannot be restored.
   c. Empty Shown cells on create task. Fill them when item 1 binds text; otherwise render "—".
7. Template goals (NL6): no sound rule. Do not change the code for this; record the occurrences in the report only.

## Replay and gates
Replay the stub pipeline on the slice. For each item, report: defect gone (yes/no), earlier fix kept (yes/no).

Gates:
- the full suite (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`) is green;
- the v1 diff is empty;
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
