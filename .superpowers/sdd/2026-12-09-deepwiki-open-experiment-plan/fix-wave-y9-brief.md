# Fix wave Y9 — developer wiki, from accuracy-audit-developer-slice8.md

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice8.md. Each item below has a page:line and a source file:line there. Replay on slice8-design_run_report.json `pre_check_pages`. Source repo (read-only): C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Files you may change: engine v2 only (engine_v2, writer, page_checks, validate, brief, context, model, llm) plus tests in tests/backend/understanding/test_und_fixwave_y9.py. Functional files are frozen for this wave.

## Items (priority order: harm first)

1. Count rewrite: remove it (Y8 item 4). Both rewrites in slice8 were wrong ("four tables" became "six", the truth is 4; "three endpoints" became "29"), and there is no sound rule for the scope. Ruling: counts are never rewritten or removed by code. Delete the rewrite path and its tests. Keep the counts in the writer facts only if they already exist there.
2. Raise and trigger checks removed true sentences (removals #22 and #23).
   - Before removing a raise or does-not-raise claim, read the cited function's body. Count as raising: `raise` anywhere in it, including `except … raise`, and pydantic/field validators (`@field_validator`, `@validator`, `@model_validator`), which raise `ValueError` by design.
   - If the function body cannot be found or read, keep the sentence.
   - Cases: `validate_entity_references_for_write` (tasks/public.py:340-365) raises; `TaskCreate.due_at_must_be_aware` (modules/tasks/schemas.py:26-32) raises `ValueError`.
   - Both get must-not-fire tests.
3. Guard exit wording (core-auth:235, tasks:180, web tasks:91). A claim "X returns an error" / "returns None" / "fails" about a guard whose exit is a bare `return` (or `return None` used as "skip") is removed at clause level. A claim "returns an error" when the exit is `raise X` is rewritten to "raises X". Read the exit statement from the guard fact (Y8 item 1c `exit`).
4. Test-only on registered handlers (`_get`, goals:126, key_flows:69). Y8 item 6c did not take effect. Find out why: the registration form in the source is likely a tool table or dict value. Make sure the caller count includes:
   - dict/list literal values;
   - decorator registrations;
   - names passed as arguments;
   - `getattr` tables, if trivially visible.
   Add the real source shape as a test.
5. Caller attribution (overview:81, :101; key_flows:87). The claims "X is used by Y", "Y calls/uses X", and "X is the facade for Y" stay only if Y's file imports X or Y's body names X (one hop). Otherwise remove the clause. Never fire when Y is not a known code span.
6. Exclusivity phrasings (architecture:152). Add "private to <module>", "only through <X>", and "only via <X>" to the Y8 item 3 patterns, with the same write/read-fact check. If the contradicting code is outside the indexed files, keep the claim (no rule).
7. Dangling text after removal (about 10 places, listed in the audit). Extend Y8 item 6d:
   - the next sentence starts with It/This/These/They/That/Such, or with an ordinal follow-up ("The first", "The second", "The latter", "The former", "Both", "Each of these"), and its antecedent was in the removed unit → remove it too;
   - a list intro left with no items ("The steps are:" followed by nothing) → remove it.
8. Near-duplicates the audit lists: drop a sentence when it shares ≥ 0.9 normalised token overlap (Jaccard) with an earlier sentence on the same page. The tidy pass already drops exact duplicates; extend it.

Out of scope: over-general negatives ("progress is derived, not stored"), and "AI-proposed" wording (no sound rule; note the counts in the report).

## Replay and gates
Replay page_checks on slice8 `pre_check_pages`.
- Per item: fires n.
- For every non-meta removal or rewrite: its audit class (W/C/V), and whether it was in the audit's lists.
- 0 false removals is the target. If any C is removed, tighten the rule.

Gates:
- the full suite (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`) is green;
- the v1 diff (content.py/structure.py/prompts.py) is empty.
