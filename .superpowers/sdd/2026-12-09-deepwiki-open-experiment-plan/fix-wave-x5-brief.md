# Fix wave X5 — functional wiki regressions from X3/X4 (audit round 8)

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round8.md. Each W and each loss there has a page:line and a source file:line. Source repo (read-only): C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS. Previous waves: fix-wave-x3-report.md and fix-wave-x4-report.md in this folder. Read both first. Items 1-3 below are regressions those waves introduced.

Files you may change: the functional path, api/services/wiki/understanding/{fn_*,reach,catches,graph,origins,guards,ui_errors,parsers}.py, plus new tests in tests/backend/understanding/test_und_fixwave_x5.py. Do NOT change engine v2 files (engine_v2, writer, page_checks, validate, brief, context, model, llm): wave Y8 is editing them now.

Each item needs a test that reproduces the slice17 defect (a fixture built from the cited source shapes) and a test that keeps the round-7 fix it must not undo.

## Items

1. Shown binding (cause 1, 23 W; UC-GOA-08 update task: 11 Shown cells, 1 break arm, 11 test rows).
   - Shown text and a test row's "expected" text bind to the UI component that the use case's own trigger reaches. That component is the screen or form whose control starts the use case.
   - Two use cases can call the same client function (`updateTask`). A message from a handler on another screen (the task list's single onError text) never applies to the task-form use case. The same holds the other way round.
   - Find which change in X3 item 2 or X4 item 1b/1c binds by client function, and make it bind by trigger component. Keep the X4 1c fix: the update-goal 409 Shown text, where the status test resolves to a call of this use case AND sits in a component that this use case's trigger reaches. If the trigger component cannot be found, give no Shown text. Never borrow it.
2. Rule merge (cause 2, 6 W, and the losses).
   a. Two raise sites merge into one rule or row only when the message, the status and the normalised condition are all equal. Otherwise they stay as separate rows.
   b. Each exception row takes its condition from the raise site on its own path. Drop an `only when <param>` qualifier whose parameter is not on that path. Cases: the CSRF `body.purpose` clause on login, and the throttle read as "remaining attempts".
   c. A response-model validator is never the twin of a request guard. Restore Edit goal E12 and Accept E14 (goals/public.py:683-691, 907-920) and TS-UC-GOA-01-15.
   d. Restore these losses, each with a test:
      - login per-address throttle row (core/auth/routes.py:168-173);
      - login 401 "no active account" case;
      - change password 401 conditions (missing, foreign or expired session);
      - the rule "Session not found when zero sessions are revoked".
3. Enabled/Disabled polarity (cause 3, 5 W: Load current task, Delete goal, Edit goal, Refresh current goal, Change password). Store which prop the expression came from (`disabled` or `enabled`). `disabled={e}` renders "Disabled when <e humanised>". Write "Enabled when" only after negating, and only when the negation humanises cleanly. Otherwise use the Disabled form.
4. Remap per use case (item 34). On a path with catch-and-reraise, the use case lists the remapped statement and status. Login gets 503, not the BR-GEN-35 409 text (core/auth/routes.py:376-385). The catalogue keeps the raised text.
5. Dedupe statement (item 50, BR-GOA-57; BR-GOA-46 has the same flaw). After the model writes a rule statement: when the dedupe proof holds (the only caller dedupes, e.g. `dict.fromkeys`, modules/goals/public.py:611-613), drop the "repeat / duplicate / unique / more than once" clause. If no clause is left, fall back to the code-built statement.
6. Dead guards. If an earlier exit on the same path already handles the same condition, the later raise cannot fire; drop that exception row. Same-name truthiness only: the earlier test is on the same variable or attribute, with the same or the negated truthiness. Case: UC-ACC-02 E2 (deletion_routes.py:144-147 returns 404 first). Do not try to prove other invariants (UC-AUT-01 E4 and UC-OWN-01 E7 stay; no sound rule).
7. Placeholders.
   - A route path keeps its `{param}` form inside a code span: "DELETE /api/v1/auth/sessions/{session_id}". Do not humanise it.
   - A mock label with a count placeholder becomes "Proposed milestones (n)", not "((count))". Fix the doubled parentheses wherever the humaniser wraps a value that already has parentheses.
8. Lifecycle chain (L2, deletion phase). The edges that represent the shared → verify → complete chain are drawn when the code sets them in order on the same path, using the same order-edge rule X3 added.

## Replay and gates
Replay the stub pipeline on the slice. In the report, give per item: the defect is gone (yes/no) and the round-7 fix is kept (yes/no).

Gates:
- the full suite (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`) is green;
- the v1 diff (content.py/structure.py/prompts.py) is empty;
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
