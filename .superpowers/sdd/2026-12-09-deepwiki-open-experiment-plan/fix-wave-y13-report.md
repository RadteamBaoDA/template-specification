# Fix wave Y13 report

Status: DONE_WITH_CONCERNS. Tests: new file 24 passed; full suite 1162 passed (baseline 1138 + 24), 0 failed.
Gates: engine v1 diff (`content.py`, `structure.py`, `prompts.py`) is empty; the six user files were not touched; changed files have 0 CR bytes.
Files changed: `page_checks.py`, `planner.py` (engine v2), new `tests/backend/understanding/test_und_fixwave_y13.py`. No existing assertion changed.

Replay: harness `scratchpad/y13/replay13.py` (the Y12 harness on `slice12-design_run_report.json` `pre_check_pages`, whole_repo False). "Before" = the 83 `removed_units` of the live slice12 run; "after" = replay with the new code. The replay has no repair pass, so repair-written text (configuration, key_flows Sources) is not comparable and shows as noise.

## Per item

1. Containment is not dependency. `page_checks.py:_contains` + `check_diagrams`: an edge whose left label is a path prefix of the right label is kept. Tests `test_1_*` (3): audit #6-#8 edge kept; two unrelated components still removed; helper cases. Replay: #6, #7, #8 kept.
2. Trigger precision. `check_triggers` skips a sentence with its own condition (`_OWN_CONDITION`: only when/if/after/once, if, unless), with "on each request" after a purpose lead (`_PURPOSE_BEFORE`: so that, in order to, to + verb, which limits...), or whose named function is a per-request dependency (`_per_request_dependency`: file `dependencies.py`/`deps.py`, or a `Depends(name` in the snapshot). Tests `test_2_*` (5) incl. the unchanged must-fire. Replay: #23, #24 kept.
3. Verb precision. `_family_bad` split into `_is_subject`, `_family_bad_one`, `_inline_check`.
   a. The subject span must be the grammatical subject: no comma, colon, verb or listing preposition (of/with/through/...) before it. Replay: #29 kept.
   b. For the validate/check family, an inline comparison or negation (`>= <= != ! not x`) followed within 3 lines by return/throw/raise/disabled counts as a check. Only when the sentence names no other code span as the object: the existing Y10 test `test_1d_validates_with_an_object_the_body_never_names_is_removed` (body has `not resp.ok` + return, sentence names `tokens`) must still remove, and I did not change it. Replay: #41 kept.
   c. Compound subject "`X` and `Y`": each name judged, sentence goes when the claim is false for one that the snapshot defines. Tests `test_3a_*` (2), `test_3b_*` (2), `test_3c_*` (2). Audit site H (key_flows `create_task_in_uow` and the update path) has only one code span, so it is not caught; out of scope.
4. Dangling chain. `_map_sentences` and `drop_duplicate_sentences` now chain with `_chain_led` (pronouns plus openers; the `ONE_SUBJECT`/"This component" exemption stays) instead of the openers-only `_opener_led`, so guard, verb, trigger, label and duplicate removals all take the following "It ..." sentence. `strip_meta`: after a clause-level meta removal (sentence kept but shortened) a following strict opener (`None`, `Its`, `Also`, ...) goes. Not done for `_map_sentences` partial rewrites, because guard rewrites ("returns an error" -> "raises X") also change the sentence without removing meaning. Tests `test_4_*` (5). Replay new dangling fires: core-auth "It also requires ..." (audit :170), modules-tasks "It first calls `_admit` ..." (audit :116), account "This is an early exit, not an error: no error is raised or shown ... simply skipped." (the audit's still-wrong item D, now removed as a tail of removed #35: right, W). The audit's "this facade" (modules-tasks :23) is not a sentence-start pronoun and is not covered.
5. Section-anchor cites. `strip_internal_labels` (`_anchor_cites`, `_PATH_CITE`): a `[X]()` in a Sources line whose text is not a file path is dropped; a Sources line left empty goes. A section left without a cite is a `cite` problem in `_scan`, so the repair pass runs and `no_citation_section` is raised if it stays. Tests `test_5_*` (3). Replay: architecture gets one new "label" removal entry (the three anchor lines).
6. Titles. `planner.py`: `post` remembers the frame's real-directory title per component slot (`dirs`); a model title that contains the component id gets it replaced by the real directory (`_real_dir`, only when the directory is not already in the title). Template/fallback title for a component is the directory, not the slug key (`_template_title`, `fallback`). Slug, key and id unchanged; index link labels read the title. Tests `test_6_*` (2). Replay cannot show it (titles come from the plan, not the pre-check text).

## Replay result

- False removals before: 7 (#6-#8, #23, #24, #29, #41). After: 0 of the 7; all seven are kept.
- Removal entries: 83 live (81 distinct) before, 75 distinct / 80 entries after in replay.
- Lost right removals: none. Right removals that differ are repair-written text only (configuration, overview section intro meta), which the replay does not reproduce.
- New fires (all right): 3 dangling above, 1 label (anchor cites), 1 sources-merge entry (the Sources line of the removed core-auth paragraph). No new false removal.

## Concerns

1. Item 6 and the repair-pass effect of item 5 need a live run to show.
2. Item 3b exempts only when the sentence names no other code-span object (to keep the Y10 test); a comparison guard behind a code-span object still removes.
3. Item 4 covers sentence-start pronouns/openers only; mid-sentence "this facade" tails and clause-tail leftovers on a later line (web goals `:55`, web tasks `:53`, configuration `:19`, `:25`) remain.
4. Item 2: "to + verb" before "on each request" is broad; it can keep a rare true every-request claim phrased as a purpose.
