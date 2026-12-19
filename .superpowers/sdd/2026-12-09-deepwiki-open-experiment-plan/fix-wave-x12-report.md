# Fix wave X12 report
Status: DONE_WITH_CONCERNS. Suite: 1299 passed (baseline 1290 + 9 new). Gates: content/structure/prompts diff empty; `no_html(_replacement` count 1.

## Changes (all marked `# X12-n`)
1. `fn_phrase.rule_missing` uses the rule's `condition_text` for the fact copy (as in `rule_operands`); `_not_found` recomputes parts from `cond` when the joined parts differ (new `_norm_ws`). Test `test_x12_1_*`.
2. `actors.neutral_actor` (new); `phrase_use_case` neutralises the model goal, generic-actor or placeholder `(title)/(state)` fallback uses the title form, `goal_refused` returned and written to the run report beside `goal_reasons` (`engine_functional.py`). Tests `test_x12_2_*` (3).
3. `textutil.ai_unsupported` (claim `AI`/`LLM` case-sensitive, phrases case-insensitive; evidence adds openai|anthropic|model_gateway|llm). Used in `brief_naming.verify_sentence` (new `_cap_evidence`: name, description, entry lines, ui.text), `fn_pages.llm_part` (records pool), and the use-case title check (title + slot values + excerpts). Tests `test_x12_4_*` (2).
4. `page_checks._map_sentences`: same-pronoun ("It"/"They"), no do-so/same/likewise/as-well, check keeps it (or drops it itself, logging its own entry) -> not chained. New `_SAME_AS_PREV`. Tests `test_x12_3_*` (3).

## Replay (real `validate._clean`, pre_check_pages)
OLD = `_SAME_AS_PREV` forced to always match (old behaviour), same tree.
- slice13: 98 -> 98, 0 diff.
- slice17: 81 -> 80 (the z4 final figure of 79 no longer reproduces on this tree; delta is -1 as expected). Changed: GONE dangling "It also returns `None` when the subject or the owner's identity is bound to a different issuer or subject." (true, now kept); "It also contains the provisioning helpers ..." stays removed (dangling -> file_attribution, same removal).
- slice18: 63 -> 63, 0 diff.

## Concerns
1. Existing tests conflicted with the new rule and were edited: `test_und_fixwave_y13.py::test_4_pronoun_after...` (second sentence now "does the same"), `test_und_fixwave_z4.py::test_3_continuation...` ("does so for"), `test_und_fixwave_x4.py::test_x4_5_*` (actor "User" is generic, now "Member").
2. Generic-actor fallback goal for chooses-mode now reads like "Create goal Goal." (title_fb form, pre-existing L3 wording).
3. Slice17 baseline is 81 not 79 on the current tree.
