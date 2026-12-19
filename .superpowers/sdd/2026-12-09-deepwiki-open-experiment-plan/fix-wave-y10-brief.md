# Fix wave Y10 — developer wiki, last developer wave (from accuracy-audit-developer-slice9.md)

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice9.md. It gives page:line and source file:line for every case. Replay on slice9-design_run_report.json `pre_check_pages`. Source repo (read-only): C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Files you may change: engine v2 only (engine_v2, writer, page_checks, validate, brief, context, model, llm), plus tests in tests/backend/understanding/test_und_fixwave_y10.py. Functional files are frozen.

Every rule gets two tests: a firing case taken from the audit, and a must-not-fire case for a true sentence of the same shape. Target: 0 false removals in the replay.

## Items

1. Zero-caller path, root cause first. `GoalService` and `change_password` are still named as the path. Y8 item 6b missed `GoalService` because a call in the same file (`__init__`, or its own definition line) counted as a caller, and `_callee_names` counts a function's own def-line name as a callee.
   - Fix the caller count so that these do not count as call sites: the symbol's own definition, its own methods, and its own def line.
   - Then remove a sentence that names X as the way something is done ("through/via X", "X handles", "is done by X") when X has no call site outside its own definition.
2. Exclusivity on path-form names. Run the Y8/Y9 exclusive check on module names written as paths (`core/auth`, `modules/tasks`) and as dotted modules. An import of that module from outside it within the indexed files is a contradiction; for example `apps/worker/main.py:31`, if it is indexed. If the contradicting file is not indexed, keep the sentence.
3. Endpoint count, drop only (never rewrite). The rule fires only on a component page whose scope is that component's own files, and only for the noun "endpoints" or "API calls".
   - Count the distinct client request URLs in those files (`apiRequest(`, `fetch(`, and the client helper the facts already record).
   - Remove the sentence only when the stated number is less than the count. A number at or above the count may be a superset written by the model, so keep it.
   - Must-not-fire cases: key_flows "three endpoints" (not a component page) and core-auth "four tables" (not endpoints).
4. "Not stored" claims. A sentence that says a field or value is "not stored" / "derived, not stored" / "computed on the fly" is removed when the model (ORM class or migration) has a column with that name or its snake_case form. Case: `manual_progress` for goal progress.
5. Dangling openers. Extend the Y8/Y9 dangling rule. After a removal, the next sentence is also removed when it starts with one of: Its, None, As an example, Also, also, Therefore, therefore, Thus, Hence, In addition, This means. The pronoun rule stays as it is.
6. Sources-line hygiene:
   a. A Sources line that ends with a bare citation without a link is rendered with its link, the same way the others are.
   b. Two identical Sources lines in a row become one.
   c. A Sources line directly after another Sources line (stacked after a bullet list) is merged into one, with unique citations kept in order.
7. Meta lines. Add the six surviving meta lines the audit lists as patterns, at clause level.
8. Near-duplicates. The audit lists 4 survivors. Check whether they fall just below Jaccard 0.9. If they share ≥ 0.8 overlap AND the same set of code spans, drop the later one. Report the overlap values you saw.

Out of scope (no sound rule): wrong conditions in prose, lookup keys and triggers, step order in prose, wrong details inside a correct cite, and "AI-proposed" wording.

## Replay and gates
Replay on slice9 `pre_check_pages`. Report per item: how many times it fired, and the audit class (W/C/V) of every non-meta removal. Any C removal → tighten the rule.

Gates:
- the full suite (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`) is green;
- the v1 diff is empty.
