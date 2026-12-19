# Fix wave B report

Results: new suite `235 passed`, regression `49 passed`. All brief items done. Golden file untouched.

| Item | Change (file, function) | Test |
|---|---|---|
| C-1 | fn_pages `fix_leaks`: only "Purpose and Scope", "What It Is For", "States" go to repair, accepted only if citations, list-item count and headings equal; all other sections get direct token replacement | test_und_fn_pages `test_c1_*` |
| I-1 | fn_phrase `_mentions` (case-insensitive, word boundary, `_ - space` equal, <3 letters skipped), `_vocab(brief, u)` adds auth.role keys and permission subjects, `slot_check` compares normalized | test_und_fn_phrase `test_i1_*` |
| I-2 | fn_usecases `_visit(allowed)`, `_build` passes union of entry reach | test_und_fn_usecases `test_i2_*` |
| I-3 | fn_rules `_validation_rules` groups by (entity, field, constraint), unresolved joins the only matching entity group; fn_usecases `rules_for_inputs` used by use cases and fn_matrix boundaries | `test_i3_*` (rules + usecases) |
| I-4 | fn_matrix `_states` skips empty precondition values | test_und_fn_matrix `test_i4_*` |
| I-5 | fn_usecases result step falls back to `ok.attrs["text"]` | `test_i5_*` |
| I-6 | fn_usecases `_trigger_text`, `_api_inputs`; templates `actor_endpoint/actor_job/actor_consumer` en+vi; template_sentence picks by `trigger_kind`; page Trigger line drops "on —" | `test_i6_*` (usecases, phrase, pages) |
| I-7 | fn_phrase `_txt` joins list slots, op verbs joined with "/" | `test_i7_*` |
| I-8 | fn_phrase `phrase_use_case`/`_phrase_batch` catch exceptions; `phrase_rules` returns failed batch count; engine report `phrase_errors` | test_und_engine_functional `test_i8_*` |
| I-9 | fn_pages `uc_body`: `> Note:` lines and "Open Questions" section from `uc.notes` | `test_i9_*` |
| I-10 | fn_pages `llm_part` moves refs written after the period | `test_i10_*` |
| I-11 | fn_pages `_foreign` + `llm_part(vocab)`; PageBuilder passes vocab via `_part` | `test_i11_*` |
| I-12 | fn_rules `build_state_machines`: machine only if status-named field or has transitions | `test_i12_*` |
| M-6 | fn_rules `STATUS_RE` object with whole-name-part logic | `test_m6_*` |
| M-1 | transition statement template `rule_transition` (+`any_state`), boundary titles use `_target_label`, unworded rules: fixed sentence `rule_unworded`, `Rule.unworded`, condition shown in Traceability column of the rules page | `test_m1_*` |
| M-2 | fn_pages `render_citations` -> `[path:a-b](<url#anchor>)` via content.py `_line_anchor`, `_escape_label` | `test_render_citations` |
| M-4 | Features table has 3 cells per row | `test_m4_*` |
| M-12 | fn_rules `render_state_diagram`: non-identifier states declared with `state "..." as sN` | `test_m12_*` |
| M-18 | fn_pages `cell` escapes `< > |`, `codespan` for code spans; more places use them | `test_m18_*` |
| I-13 | evaluate `measure_v2`: coverage only through non-placeholder pages (slot scope, page filePaths, diagram) | test_und_evaluate `test_i13_*` |
| I-14 | evaluate H1 `removed_sentences` = brief.stats counter; page counter renamed `page_sentences_removed` | `test_i14_*` |
| I-15 | evaluate `_h2`: use cases matched by handler/screen, rule ids canonicalised to rule keys, exception `rule` ignored when outcome present | `test_i15_*` |

## Deviations / notes
- Existing assertions changed because the item changes the behaviour they pinned: `test_rule_statement_guard_fallback` (statement is now the fixed sentence, condition in `condition_text`), `test_render_citations` (new link form), e2e evidence check `"[evidence]("` -> `"](<"`.
- Job template wording is "The system runs the scheduled job ({label})." (brief text "runs {label} on schedule" reads badly with a cron expression); author's call.
- `brief.py` has its own `STATUS_RE` (not my file); the Brief still treats `statement`-like fields as status, M-6 only fixes fn_rules.
- Endpoint inputs: validation facts with `fn` == handler, or whose target owner equals the entry fact's `request_type`/`request`/`body`/`dto` attr.
- Other worker's edits caused transient collection errors during the run; final full run was clean.
