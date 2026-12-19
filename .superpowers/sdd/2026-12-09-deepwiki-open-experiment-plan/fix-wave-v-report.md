# Fix wave V report

Status: DONE. Tests: understanding 484 passed (481 + 3 new); services/routers/schemas 79 passed; `git diff --stat HEAD` on content.py/structure.py/prompts.py empty; no CR bytes. Offline stub model only.

## V1 - plain-element controls (fn_mock.py:111-155)
`_control_html` / `_field_html` / `_actions_html` rewritten: text/number/date/password = bordered `div` (placeholder `yyyy-mm-dd`, `0`, dots), textarea 56px, select with `▾` (flex), checkbox/radio = 14x14 box (radio `border-radius:50%`) on one line with the label, buttons = `span` (primary `border:2px solid currentColor;font-weight:700`). No `<input|select|textarea|button>` left (checked on the slice pages: none).
Changed assertions (pinned old elements): `test_und_fixwave_t.py::test_t1_mock_controls_required_and_buttons` (the `<textarea disabled`, `<select disabled`, `<input disabled`, `<button disabled` lines now check the new boxes and absence of form tags; `Save</button>` -> `Save</span>`), `test_u4_...` (`<button disabled` count -> `display:inline-block;border:1px solid #8888` count). New: `test_v1_checkbox_radio_date_are_plain_elements`.

## V2 - rules belong to the screen (fn_mock.py:162-196)
Real cause (reproduced offline, `scratchpad/v_repro.py`): not matching by field name across use cases as such. Rules carry `entity=None` almost everywhere, so `rules_for_inputs` (entity filter) lets every rule of the same target through, whatever its use case: Task form `title` got 10 rules (GEN, GOA, TAS, milestone). The filter `r.entity in (None, entity)` is no filter for entity-less rules. Fix: candidates are limited to `uc.rules` of the use cases with `uc.screen == key` (`screen_rules`), then `_one_per_kind` (kinds length/required/format/unique/other; exact field-name match on `r.field`/`r.subjects` wins, else first in rule id order; statements that are one token or `is_code` dropped). Applies to mock lines and to the element table (both use `fd.rules`/`fd.statements`). `required` flag still read from all in-scope rules. `rules_for_inputs` itself unchanged (other callers).
Test: `test_v2_only_rules_of_the_screens_use_cases_one_per_kind_no_bare_codes` (fixture `_screen_world` now gives the use case `rules=[BR-1,BR-2]`, needed because rules outside uc.rules are now ignored).
Task form, rule lines under each field (stub run of slice tasks,goals,auth,account,en-us):
- Title: before "Title must be between 1 and 500 characters long" + "Goal title must be between 1 and 500 characters long"; after "Task title must be between 1 and 500 characters long" (table: BR-TAS-18 instead of 10 ids)
- Entity reference IDs: before two near-duplicates (BR-TAS-06, BR-GEN-135); after "Entity_ids must contain at most 100 unique IDs" only
- Due instant: before also raw "DueInstantOffsetRequired" (BR-GEN-09); after only "Due_at must include a timezone offset"
- Description unchanged; Status's "must pass its custom check" (BR-GEN-138, not a rule of the screen's use cases) gone.

## V3 - cut "What It Is For" (fn_pages.py:272-283, 486, 599)
`cut_sentences(text, n)`: split only at stop + white space (never inside `[path:1-2]()` or `1.5`); citations written after a stop, even glued to the next sentence, stay with the previous one. Feature page n=2, overview "Purpose and Scope" n=3 (applied always; it is a no-op when shorter). Prompt untouched. Test: `test_v3_cut_sentences_keeps_citations_and_numbers`. In the stub run the model writes no text, so the cut shows no effect on the sample pages.

## Offline run
`t_pages.py v off`; pages in scratchpad `t_pages_v/`; samples refreshed in `experiment-evidence/umwelt-os/wave-t-samples/` (fn-feature--tasks/goals/auth, fn-uc--UC-TAS-02/03/05, fn-overview). Note the stub run's page titles come from the stub brief, not real names.

## Concerns
- Use-case match is `uc.screen == key` only; use cases that reach a screen through `entries` without `screen` set contribute no rules (none seen in the slice).
- Kind map is small (max/min/range counted as length); unknown constraints are kind "other", so only one "other" rule shows per field.
- Not run against a real model; browser/dark-theme check not done.
