# Fix wave B2 report

Status: DONE_WITH_CONCERNS (R-1 is fixed only for the citation half; see R-1 below).

Test results (run from the clone root):
- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` → `253 passed, 48 warnings` (243 before; 10 new in `test_und_fixwave_b2.py`).
- Regression `tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py` → `49 passed, 2 warnings`.

Files changed (all under `api/services/wiki/understanding/` unless stated): `fn_pages.py`, `fn_phrase.py`, `fn_usecases.py`; tests `tests/backend/understanding/test_und_fixwave_b2.py` (new), `test_und_fn_pages.py` (`test_render_citations`, the R-5 assertion), `test_und_engine_functional.py` (the R-5 end-to-end check). No CRLF in any touched file.

## Per finding

### R-6 fixed: citation with brackets and parentheses is not a leak
- `fn_pages.py`: new `_CITE_PATH` (path segments may hold `(`, `)` and `[...]`), used by `_CITE`; `_SKIP` now starts with `_CITE.pattern`.
- Covering test: `test_r6_bracket_and_paren_citation_is_not_a_leak` (path `apps/web/src/app/(workspace)/tasks/[id]/page.tsx:3-5`): `find_leaks` is empty, the line is unchanged, stats `{fixed 0, replaced 0}`.
- Why `_CITE` changed too: `validate.PATH` excludes parentheses, so with only `_SKIP` changed the parenthesised path was still a leak. See concern 2.

### R-5 fixed: functional citations use the developer wiki's helper
- `fn_pages.py`: `render_citations` = `_CITE.sub(lambda m: _citation_link(path, a, b, ctx) or m.group(0), md)`; imports `_citation_link` from `content.py` (the now-unused `_escape_label`, `_line_anchor`, `generate_file_url` imports removed).
- Covering tests: `test_r5_render_citations_equals_developer_helper` (new) and `test_render_citations` (changed assertion: equality with `_citation_link`, local keeps `[src/a.py:1-2]()`); `test_und_engine_functional.py`: the check `"](<" in line` is now `CITED.search(line)` (a web link or `[path:a-b]()`).

### R-3 fixed: inflection and common words
- `fn_phrase.py` `_mentions`: optional `(?:es|s|ed|d|ing)` before the closing word boundary; new `COMMON` set; a name whose lower-case form is in `COMMON` is matched case-sensitively.
- Covering tests: `test_r3_inflected_forms_are_mentions`, `test_r3_common_words_match_only_in_stored_case`, `test_r3_llm_part_keeps_paraphrases_of_records` (the three paraphrases from the probe are kept, `removed == 0`).
- Applies to the slot check and to `_foreign` (shared matcher).

### R-2 fixed: state vocabulary from status fields and transitions
- `fn_phrase.py` `_vocab`: states = `build_state_machines(u, [])` states (status-named fields, enum values) plus the `from`/`to` values of `rule.state_transition` facts. `brief.entities[].states` is no longer read. The signature is unchanged, so both call sites (`fn_pages.PageBuilder`, `phrase_use_case`, `phrase_rules`) are unchanged.
- Covering test: `test_r2_vocab_states_are_status_values_and_transitions` (`todo, in_progress, done, blocked` in; `high, low, medium, user, admin` out; the slot check rejects "in progress" as a state the item does not own).

### R-1 partly fixed (STOP on the `_foreign` half, see concern 1)
- `fn_pages.py`: `_sentences` and `_all_cited` (new). A repaired free-text section is accepted only if, in addition to the existing checks, every sentence carries a citation (a citation written after the full stop belongs to the sentence before it, the PC-30 form).
- Covering tests: `test_r1_repair_with_uncited_sentences_is_rejected` (the probe's uncited "Sales clerks ..." and "Administrators ..." sentences are rejected, `stats {fixed 0, replaced 1}`), and `test_r1_cited_repair_is_accepted` (positive control).
- Not done: the rule "no sentence is `_foreign` against the original section". It conflicts with `test_c1_free_text_repair_needs_same_citations_and_items` (in `test_und_fn_pages.py`, which must not change): its accepted repair "Orders get approved [a/x.py:1-2]()." names the state `APPROVED` (in the fixture vocabulary) that the original section does not contain, so the sentence is `_foreign` and the test's expected acceptance fails. I stopped there, as the brief requires. The `_foreign` check was written, applied and then removed; no code remains for it.

### R-4 fixed: FastAPI request models linked through the handler source
- `fn_usecases.py` `_api_inputs`: the owner (`TaskCreate` in `TaskCreate.title`) of every validation target is a request type when its last segment appears as a word in the handler function's own source lines (new `_handler_source`). Their validations become the endpoint inputs, `validate_input` step and validation exceptions (existing flow in `_build`). The attrs-based branch is unchanged.
- Covering tests: `test_r4_fastapi_body_model_gives_inputs_and_validation` (writes a real `tasks.py` into `tmp_path`; inputs `["title"]`, a `validate_input` step, a validation exception on `title`), `test_r4_body_model_not_in_handler_source_is_not_an_input` (a `dict` body gives no inputs; it passes before the fix too, as a guard against over-linking).
- The extraction prompt (`extract.py`) is unchanged, as decided.

### R-1 / R-2 / R-3 / R-4 / R-5 / R-6 probes
- `p1_c1.py` (R-1): the uncited sentences are no longer in the accepted repair.
- `p2_match.py` (R-3): the three paraphrases the review named are kept (`removed 2 of 7`: "Completed tasks are archived" names the state COMPLETED absent from the records, and "Reports show running and failed jobs" names RUNNING, which is correct under FA-PRF-05.4).
- `p5_vocab.py` (R-2): the machine states are `done, in_progress, todo` and `_vocab` yields the same set.
- `p7_brackets.py` (R-6): no leak, citation kept.
- `p4_fastapi.py` (R-4): still `inputs []`, because that probe's root has no `tasks.py` on disk; with the file present the test above gives the inputs.

## Concerns
1. R-1 `_foreign` half not applied: it contradicts `test_c1` (the assertion must not change). Owner decision needed: either accept sentences that name states absent from the section (and keep `test_c1`), or change the test expectation and apply the full rule. The uncited-sentence case (the one shown in the review) is fixed.
2. `validate.PATH` (not in my file list) excludes `(` and `)`, so `check_citations` / `parse_citations` do not see parenthesised paths and leave them unvalidated. Rendering and the leak check now handle them. A small `validate.py` change would close the gap; it was out of scope.
3. R-4 reads the handler's lines from `Understanding.root` on disk, not from the snapshot as the brief says: `_Ctx` has no snapshot. Same approach as `fn_phrase._excerpts`. The file is read once per endpoint entry (cheap, not cached).
4. `_mentions` now treats `COMMON` names case-sensitively, so a role written "User" (capital) in a sentence is not a mention of the role `user`; this is the intended reading of "exact stored case" but it is a visible change for capitalised sentence starts.
5. Python 3.11: the new code has no nested quotes in f-strings and no backslash in f-string expressions.
