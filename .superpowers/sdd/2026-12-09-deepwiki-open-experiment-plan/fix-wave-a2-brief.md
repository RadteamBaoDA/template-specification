# Fix wave A2 — leftovers of the re-review of wave A

Source: `rereview-a.md` in this directory, findings R1 to R6 (read each finding fully: file, line, evidence, smallest fix). Fix exactly these six, each with a test that fails before the fix and passes after it. Do not weaken existing assertions. Minor findings are not part of this wave.

Files you may edit: `extract.py`, `validate.py`, `brief_naming.py` in `api/services/wiki/understanding/`, and tests in `tests/backend/understanding/` (add to `test_und_fixwave_a.py`). Nothing else. `llm.py` is correct as it is (temperature is sent only when the provider config has one); leave it.

Decisions:
- R1: a non-parsing answer whose brackets or braces are unbalanced outside strings counts as cut off (so it is split or salvaged, never sent to the repair call). Keep the existing token test as well.
- R2: when any range of a file returned no result (transport error, invalid JSON after repair), the file record is `partial=True`; partial records are never cached (existing rule).
- R3: the repair call is inside the same `try` as the first call.
- R4: the task aborts when 20 extraction calls in a row have failed (counter reset by any success), in addition to the existing "first 5 all failed" rule. The error message says how many calls failed in a row.
- R5: for a page whose headings do not match by text, match by position for the first `min(number of H2 headings on the page, outline length)` sections; when the page has at least as many H2 headings as the outline, no section is reported missing.
- R6: a full component key is matched as a word only when it contains `/`; a single-segment key goes through the distinctive-segment rule (at least 5 letters, not in the generic list).

Done when: `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` passes (236 passed before this wave) and the regression command in `plan-head.md` passes (49). Report to `fix-wave-a2-report.md` in this directory: per finding, file and function changed and the covering test.
