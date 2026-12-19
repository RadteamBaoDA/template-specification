# Fix wave Y10b — two follow-ups to Y10

Context: fix-wave-y10-report.md (same folder). You may change the same files as Y10: engine v2 only. Functional files are frozen. Append tests to tests/backend/understanding/test_und_fixwave_y10.py.

1. Zero-caller and other "no reference" rules on a partial run (concern 1). Y10 item 1 removed a true sentence ("Goal reads go through getGoal ... list_deadlines_within"): the caller is at modules/automations/producers.py:323, which is outside the indexed directories.
   Decision D-41: when the source that could contradict the sentence cannot be read, keep the sentence.
   Rule: the zero-caller path rule (Y10 item 1) and the test-only hint (Y8 6c / Y9 item 4) apply only when the run indexed the whole repository. That means no directory filter, or a filter that covers every source directory. On a partial run they do not fire, and the writer hint "no callers found" / "used only by tests" is not given.
   Find where the run knows its directory filter (the request has `dirs` or an equivalent), and pass a flag `whole_repo: bool` to the checks.
   Tests:
   - a partial-run fixture keeps the getGoal sentence and gives no hint;
   - a whole-run fixture with no caller still removes the sentence.
2. Citations lost with meta clauses (concern 4: goals api.ts:13-79; key_flows routes.py:355-414). When a removal empties a paragraph and leaves its Sources line orphaned:
   - if the paragraph before it has a Sources line, merge the orphan's citations into it (unique, in order);
   - otherwise attach them as the Sources line of that previous paragraph;
   - drop them only when there is no previous paragraph in the same section.
   Test both cases.

Replay on slice9 `pre_check_pages` again. Report: the removal count, the getGoal sentence kept (yes/no), and the citations kept for the two cases.
Gates: the full suite is green (baseline 1050) and the v1 diff is empty.
