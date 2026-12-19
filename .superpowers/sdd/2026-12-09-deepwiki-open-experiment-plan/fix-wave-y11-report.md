# Fix wave Y11 report (developer wiki, engine v2, precision of the older checks; last developer wave)

Brief: `fix-wave-y11-brief.md`. Rules: `implementer-rules.md`. Prior waves: `fix-wave-y10-report.md`, `fix-wave-y10b-report.md`.
Audit: `deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice10.md` (false removals #4, #5, #6, #17, #38, #60, #81).
Status: DONE_WITH_CONCERNS (item 4e not reproduced, item 4c glue not verifiable without a live LLM run; see Concerns).

## Files touched (engine v2 only, plus the new test file)

- `deepwiki-open/api/services/wiki/understanding/page_checks.py`: identifier rules (`_known`, new `_unresolved_specs`, `_outside_module`, `check_identifiers(..., whole_repo=)`), call pairs (`check_call_pairs`, `_CLAIM_BREAK`, `_ROUTE_GAP`), dangling chain (new `_dangling_after`, used in `_remove_units`), raw labels (new `strip_raw_labels`), Sources label (`strip_sources_prose`), meta patterns (`_META_SENT`, `_META_SENT2`, new `_SECTION_OPENER`, `_is_meta`), stored claims (`_NOT_STORED`), guard silent claims (`_SILENT_CLAIM`, `_BLOCK_CALL`, `_guard_block_calls`, `_para_guards`, `check_guard_exits`).
- `deepwiki-open/api/services/wiki/understanding/validate.py`: `_clean` calls `strip_raw_labels` first and passes `whole_repo` to `check_identifiers`.
- `deepwiki-open/tests/backend/understanding/test_und_fixwave_y11.py`: new, 35 tests.

Not touched: `engine_v2.py`, `writer.py`, `brief.py`, `context.py`, `model.py`, `llm.py`, every functional file, `content.py`, `structure.py`, `prompts.py`.
Note: `api/services/wiki/understanding/` is untracked in git, so `git diff` cannot show these edits; the list above is the change record.

## Root causes and per-item table

| Item | Root cause (found before the edit) | Status | Evidence |
|---|---|---|---|
| 1a `Component.prop` names (#4, #5) | `_known` checks a 2-segment name against class, interface and type members (`_DECL`). `TaskDeleteError` and `DeleteTaskDialog` are function components with inline prop types, so no member is found and the span reads as invented. | Done | `_known`: `Component.prop` (upper first segment, lower member) is known. Tests `test_1a_component_prop_names_are_kept_as_written`. Replay: overview identifier x2 gone, both sentences kept. |
| 1a glob names (#81) | `_LOGIN_*`: `*` is not an identifier character, so `occurs` fails. | Done | `_known`: a span with `*` is known. Test `test_1a_glob_name_is_kept_as_written`. Replay: configuration identifier gone. |
| 1b D-41 (#38) | The identifier check only knows the indexed snapshot. The delegation names `modules.knowledge.entities.public.get_entity_refs`; the snapshot imports it as `from modules.knowledge.entities import public as entities` (inside a function), and `modules/knowledge` is not indexed. The name is read as invented. | Done (partial run only) | `_unresolved_specs(snap)` (import specs that resolve to no indexed file); `_outside_module` (module path starts with such a spec); `check_identifiers(..., whole_repo=)`; whole-run behaviour unchanged. Tests `test_1b_*` (4). Replay: modules-tasks identifier gone. |
| 2 call_pair (#6) | Pair `accept_account_deletion` -> `account_deletion_status` with gap ` (POST \`/api/v1/auth/account/deletion\`), and follows progress through `. The "through" claim was taken as a function-to-function call, but an HTTP route sits between the two handlers and the subject of "follows progress through" is not the span before the gap. Both functions are in the snapshot, so the brief's "defined in snapshot" rule alone does not stop it. | Done (see Deviation D-2) | `_ROUTE_GAP` (HTTP route in the gap skips the pair). Test `test_2_route_between_two_handlers_is_kept`. |
| 2 call_pair (#17) | Pair `create_owner` -> `login` across ", password login through `login`". The subject of "through login" is "password login" in a list; `create_owner` is not the subject. Crossing a comma is what made it fire. | Done (see D-2) | `_CLAIM_BREAK` (clause, list or bracket between the span and "through" skips the via form). Test `test_2_module_subject_with_a_list_of_handlers_is_kept`. |
| 2 call_pair (#60) | Pair `deleteTask` -> `fetchTasksByIds` across the closing `)` of a wrapped-function list and "resolves up to 100 IDs ... through". Same root cause as #17: the subject of the claim is the bullet's verb, not `deleteTask`. | Done (see D-2) | `_CLAIM_BREAK`. Test `test_2_list_of_wrapped_functions_with_a_through_claim_is_kept`. `fetchTasksByIds` is back on the page. |
| 2 "defined in snapshot" | `check_call_pairs` resolved names from all of `u.functions`. | Done (explicit; no change on current data) | A function whose file is not in the snapshot is not a claim end. Test `test_2_pair_with_a_function_outside_the_snapshot_is_kept`. |
| 3 dangling chain | The pronoun and opener rule (`_PRONOUN_LED`, `_OPENER`) ran only in `strip_meta` and the duplicate path, not in `_remove_units`, which identifier and call_pair use. | Done | `_dangling_after`, applied in `_remove_units`, logged as `dangling`. Tests `test_3_*` (2). Replay: `dangling` 0 (the "It locks" case no longer occurs because #38 is kept). |
| 4a whole-file cite line without label | `strip_sources_prose` only handled lines that already start with "Sources:". A cite-only line of whole-file citations got no label. In the replay the lost cites were raw labels (`Sources: [C1][C2]`), not whole-file cites. | Done (rule); replay fires 0 | `strip_sources_prose` adds `Sources: ` to a cite-only line that has a whole-file cite. Tests `test_4a_*` (2). The eight generator-run whole-file losses are not in the replay pre-check text (see Concerns). |
| 4b empty "Sources:" label | Nothing removed a bare `Sources:` line. | Done | `strip_raw_labels` drops a line that is exactly `Sources:`. Test `test_4b_*`. Replay: the list-item case on configuration is not covered (Concerns). |
| 4c raw labels in prose and the glued names | Root cause: a raw `[C1]()` cite is not a valid citation, so `_scan` finds the section with no valid citation and `_repair_round` sends it to the LLM. The repair answer is where the capability names were written (the glued names appear only in that path). No code in engine v2 maps a label to a name (checked: writer, validate, page_checks, context, engine_v2; the label-to-name code is in the functional `fn_*` engine, not on this path). | Done for the trigger (raw labels deleted before any check); names not verifiable | `strip_raw_labels` runs first in `_clean`. Tests `test_4c_*` (3). Replay: raw labels in final text 0 (base 28). Glued names: not reproducible, the replay has no LLM. |
| 4d raw label in a merged Sources line | `[C3]()` and `[E5]()` are cites to `_CITE_ONE`, so `strip_sources_prose` kept them. | Done | `strip_raw_labels`. Test `test_4d_*`. Replay: 0 raw labels in final. |
| 4e merged Sources line placement | Not reproduced. In the replay, each merged line sits directly after the paragraph that owns it (checked on architecture and modules-tasks). The audit's four cases come from the generator run. The owner is chosen by `realign_sources` (Y8-7a), which can move a line to a later paragraph by design. | Not done | No change. A fix needs a decision on realign ownership (see Concerns). |
| 5 meta patterns | "supplied context", "described in the component text", "not described further here" were not in the lists; "This section <verb>" as an opener was not matched. Clause-level removal already exists in `_clean_sentence`. | Done | `_META_SENT` ("supplied context"), `_META_SENT2` (two phrases), `_SECTION_OPENER`, `_is_meta`. Tests `test_5_*` (5, including the must-not-fire "This section of the login flow checks"). |
| 6a silent guard claim | `check_guard_exits` removed only "returns an error / None / fails with". No rule for "silent / without an error / nothing is surfaced". The account sentence names no function ("This guard ..."), so the subject lookup failed too. | Done | `_SILENT_CLAIM` removed only when the guard block has a call before its return (`_guard_block_calls`). Paragraph fallback `_para_guards` for a sentence with no function. Tests `test_6a_*` (5). Replay: account guard fires (correct per audit). |
| 6b derived / not entered by hand | `_NOT_STORED` had no "derived / computed ... not entered / set" form. | Done | `_NOT_STORED` alternative `(derived|computed|calculated) ... not (entered|set|typed|keyed)`. Tests `test_6b_*` (4). Replay: key_flows "Goal progress is derived, not entered by hand." removed (correct per audit). |

## Deviations and decisions

- D-1 (test assertions): no existing assertion changed. The full suite passed after the first engine edit without touching older tests.
- D-2 (item 2 rule): the brief expects "both X and Y are functions defined in the indexed snapshot" to stop #6, #17 and #60. It does not: all their functions are in the snapshot. I kept the snapshot rule as the brief states, and added two shape rules for the claim subject (a clause, list or bracket between the span and "through"; an HTTP route in the gap). Each false removal has a must-not-fire test.
- D-3 (item 1b scope): a partial run keeps any dotted name whose module path starts with an import package the snapshot does not index. This also keeps names under external packages imported by the snapshot (for example a name under a library the snapshot imports). That is a wider keep than D-41 needs; it is only on partial runs.
- D-4 (item 5 opener): "This section <verb>" is matched without a backtick test; the verb list is what limits it.

## Replay results (slice10 `pre_check_pages`, harness `scratchpad/y11/replay11.py`, whole_repo False)

Outputs: `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/y11/replay11_base.json` (before) and `replay11_after3.json` (after).

Removal entries: before 75 (identifier 5, call_pair 3, meta 25, sources 4, label 2, sources-merge 33, count 1, duplicate 2). After 84 (identifier 1, call_pair 0, meta 30, sources 2, label 16, sources-merge 30, guard 1, stored 1, count 1, duplicate 2, dangling 0).

Removal count reconciliation: the generator run had 81 units (its own check version); the replay runs the current engine on the same pre-check text, so its counts differ.

### The seven audit false removals

| # | Sentence | Kept in final |
|---|---|---|
| 4 | overview: `TaskDeleteError.onRefresh` and `onUseRevision` | yes |
| 5 | overview: `DeleteTaskDialog.onConfirm` confirms deletion | yes |
| 6 | overview: "The client calls `preview_account_deletion` (GET ...), then ..." | yes |
| 17 | architecture: "The auth routes ... handle owner bootstrap through `setup_status` and `create_owner`, password login through `login`" | yes |
| 38 | modules-tasks: "Before a write, `validate_entity_references_for_write` delegates to `modules.knowledge.entities.public.get_entity_refs` ..." (the `get_entity_refs(for_write=True)` delegation) | yes |
| 60 | web tasks: the wrapped-calls bullet naming `fetchTasksByIds` | yes |
| 81 | configuration: "The three `_LOGIN_*` values belong to the login failure handling." | yes |

All seven are kept, so the two true facts (`fetchTasksByIds`, the `get_entity_refs(for_write=True)` delegation) are back.

### Every new fire, with its audit class

| Check | New fires | Audit class and note |
|---|---|---|
| meta (7 new, 2 clauses replaced by a whole sentence) | architecture "The layering is described in the component text, not in build files."; architecture "This section groups the same endpoints by resource."; core-auth "The layering ..."; modules-tasks "The context lists no symbols for it, so its role as a package entry point is not described further here."; configuration "The layering ... so this page cannot document build or deployment behavior."; overview "The supplied context does not include build or run commands"; overview "The supplied context does not name any database or other external service." | V (meta, the audit's leftover list). The overview database sentence is also false (audit says so); removing it is correct. |
| guard (1) | account: "This guard returns without an error, so the reload simply stops and nothing is surfaced to the user." | W, correct (audit account :119). |
| stored (1) | key_flows: "Goal progress is derived, not entered by hand." | W, correct (audit key_flows :130). |
| label (14 new) | raw `[C1]`, `[E1]`, `[C1]()` and similar in prose and Sources lines on overview, architecture, core-auth, account, key_flows | V / broken text (audit Task 4, "context labels"). |

Other movements: identifier 5 to 1 (the remaining one is architecture "The full HTTP surface is listed in the generated ...", baseline, audit #16 right); call_pair 3 to 0; sources 4 to 2 (the two raw-label cases moved to `label`; the remaining two are baseline); sources-merge 33 to 30 (merged lines that held only raw labels are gone; their real cites stay in the final, checked per page).

Cite check: every non-label citation in the base final is still in the after final on every page. The only citations no longer present are raw labels (`[C1]`, `[E5]`, `[E7]`).

Remaining W (out of scope, recorded): handler "delegate to services" (core-auth, present in final); raise-count "raises in three / four cases" (core-auth, present); prose module name "private to the auth module" (architecture, present); "runs" verb with `validate_export_fences` (present on overview, architecture, modules-goals); `_google_link_branch` returning `None` when the lock fails (core-auth, present).

## Gates

- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`: 1114 passed, 0 failed (baseline 1079 + 35 new). Output: `scratchpad/y11/suite_2.txt`.
- New file alone: `tests/backend/understanding/test_und_fixwave_y11.py`, 35 passed.
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py`: empty.
- CRLF check (`page_checks.py`, `validate.py`, `test_und_fixwave_y11.py`): 0 CR bytes each.
- `.env` files not opened; no commit, stash, checkout or reset.

## Concerns

1. Item 4e is not done. The replay does not show a merged line landing after a later paragraph. The audit cases come from the generator run, which I could not reproduce. The likely mechanism is `realign_sources` (Y8-7a) choosing a later owner paragraph, which is by design. Fixing it means changing realign ownership, which is a decision for the owner. Needs a live run on the generator's per-step data.
2. Item 4c: the trigger is removed (raw labels go before the cite check), but overview, core-auth, account, key_flows and configuration still have a section with no valid citation after cleaning (`_scan` flags them). A live run would still send those sections to the repair LLM. The glued names come from that LLM output, which I could not reproduce without a model. Verify on the next live slice.
3. Item 4a: the rule is in and tested. The eight generator-run whole-file losses are not in this replay's pre-check text, so the replay fires 0 here.
4. Item 4b: a `Sources:` label followed by an unlinked list item (configuration audit :58) is not covered. The list-item bare cite is a separate case (Y10 covers bare `path:a-b` inside prose lines only).
5. Item 3: the chain is in place and tested; the replay has no fire.
6. Item 2 (D-2): the brief's rule alone is not enough; the shape rules are an addition, documented above.
7. The Purpose sections of overview and web account lost their raw-label Sources lines in the replay, so they now have no Sources line (`no_citation_section`). This is the honest result of deleting unresolvable labels. A live run's repair pass should add a real citation.
