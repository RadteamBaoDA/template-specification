# Fix wave A2 report (findings R1 to R6 of rereview-a.md)

Status: DONE. Suite `tests/backend/understanding`: 243 passed (236 before, +7 new tests in `test_und_fixwave_a2.py`).
Regression command (plan-head.md): 49 passed.
Line endings: LF in all edited and new files (CR count 0).

## Per finding

- **R1** (cut-off answer ending in `}`): `api/services/wiki/understanding/extract.py`, new `_unbalanced()`, `_is_cut_off()`.
  Non-parsing answers whose braces/brackets outside strings do not balance (or that end inside a string) count as cut off.
  The token test and the existing "does not end in `}`" test are kept. Tests: `test_r1_cut_after_item_brace_is_split_not_repaired`, `test_r1_unbalanced_brackets_are_cut_off`.
- **R2** (missing chunks not marking the file partial): `extract.py`, `_extract_range()` and `extract_file()`, plus new stat key `extract_empty` in `STAT_KEYS`.
  A range with no result (transport error, invalid JSON after repair, salvage found nothing) increments `extract_empty` or `extract_failed`.
  `extract_file` sets `partial=True` when any of `extract_truncated`, `extract_failed`, `extract_empty` is above 0. `_cache_write` already skips partial files. Test: `test_r2_missing_chunks_make_file_partial_and_uncached`.
- **R3** (repair transport error fails the task): `extract.py`, `_extract_range()`. The first call, the cut-off check and the `parse_json` repair call are now in one `try`; an exception returns `[]` and counts as `extract_failed`. Test: `test_r3_repair_transport_error_does_not_fail_the_task`.
- **R4** (outage after successes not stopped): `extract.py`, `extract_all()`, new constant `ABORT_AFTER_CONSECUTIVE_FAILURES = 20`.
  Keeps the existing "first 5 all failed" rule. Adds a streak counter, raised as `extraction aborted: N model calls in a row failed`. Test: `test_r4_outage_after_successes_aborts_the_task`.
- **R5** (translated headings): `validate.py`, `missing_sections()`.
  If the page has at least as many H2 headings as the outline, nothing is missing. Otherwise an outline title with no text match is matched by position: unmatched headings pair with unmatched outline titles in order. Only the leftover titles are reported. Test: `test_r5_extra_or_missing_translated_heading_is_not_a_full_miss`.
- **R6** (single-segment component keys): `brief_naming.py`, `verify_sentence()` scope check.
  The full key is matched as a word only when it contains `/`. Single-segment keys go through the distinctive-segment rule. Test: `test_r6_single_segment_component_keys_do_not_reject_plain_words`.

## Deviations and interpretation

- R4: the streak is counted per file, not per call (files run concurrently, so call order is not known). A file with any successful call resets the streak; a file whose calls all failed adds its failed calls. Invalid JSON answers do not count as failures here, matching the existing `extract_failed` definition.
- R5: the first version (position match for the first `min(H2, outline)` sections) broke the existing assertion in `test_und_fixwave_a.py::test_i5_section_matching` (a page missing "Build, Run and Configuration" in English). The final version pairs only unmatched headings with unmatched titles, which keeps that assertion true and still meets the brief's rule for pages with enough H2s.
- R3: the brief says "same try"; implemented as one `try` around call, cut-off check and repair. The split recursion stays outside the `try`, as before.
- Existing assertions were not changed.

## Concerns

- R1: the `not endswith("}")` rule is kept, so any non-parsing answer that does not end in `}` is still treated as cut off (existing behaviour).
