# Fix wave X7 — functional wiki, last functional wave (from accuracy-audit-slice-round10.md)

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round10.md (NL7–NL9, N41). Round 10 found 0 W. This wave restores the completeness lost to X6 and must not add any W. Previous wave: fix-wave-x6-report.md. Source repo (read-only): C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Files you may change: the functional path only (fn_*, reach, catches, graph, origins, guards, ui_errors, parsers, textutil, lifecycle) and tests/backend/understanding/test_und_fixwave_x7.py. Do not touch engine v2: wave Y10 is editing it now.

Each item gets a test that reproduces the loss, and a test that keeps the X6 fix it narrows.

## Items

1. NL7, X6 item 3 over-reach (13 BR-list entries dropped).
   - Drop the raw rule id from a use case's rule list only when both hold:
     - (a) every row of that rule on this use case is remapped;
     - (b) the rule states a raised message that differs from the remapped message.
   - Domain exceptions with no message (`TaskMissing`, `GoalMissing`, code-only `TaskConflict`) keep their rule id.
   - Also: a row's Rule cell and the use case's BR list must agree. If the id is dropped from the list, drop it from the row's Rule cell as well (login E6 still links BR-GEN-42).
2. NL8, multi-rule row with no condition (UC-GOA-08 E3, E5, E7 read "If the condition is not met…").
   - When a row merges two or more rules and the model clause is not kept, build the condition by joining the rules' own "when" clauses with "or".
   - If a rule has no "when" clause, use its code-built guard statement.
   - Never emit "If the condition is not met".
3. NL9, bare-local code span (7 statements such as `goal is None` and "row is None, meaning…").
   - When a guard tests `x is None` / `not x`, and `x` was assigned on the same path from a read/get/load/query call, word it as "the <entity> is not found". Take the entity from the call's model or table, or from the callee name.
   - If the assignment cannot be found, keep the code span.
   - Also: do not put bare operand names into the phrasing prompt as standalone hints. The X6 item 4 tags stay, but they are attached to the operand's worded form, not to its raw name.
4. N41, Delete goal span cut. Do not cut an Enabled/Disabled expression span at four operands. Show it whole when it is ≤ 160 chars; otherwise cut it at an operand boundary and end it with "…".

Out of scope (no sound rule): NL6 template goals, NL10 model rewordings.

## Replay and gates
Replay the stub pipeline. Report per item: loss restored (yes/no), X6 fix kept (yes/no).

Gates:
- full suite (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`) green;
- v1 diff empty;
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
