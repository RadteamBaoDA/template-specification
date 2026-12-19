# Fix wave Y14 report

Status: DONE_WITH_CONCERNS. Tests: new file `tests/backend/understanding/test_und_fixwave_y14.py` 15 passed; full suite `tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas` 1195 passed (baseline 1180 + 15), 0 failed.

Gates: engine v1 diff (`content.py`, `structure.py`, `prompts.py`) is empty. The six user files (`api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`) were not touched. Changed files `api/services/wiki/understanding/page_checks.py` and the new test file have 0 CR bytes. No existing test assertion was changed. No git commit, stash, checkout, reset or restore. No `.env` read, no `docker compose config`, no live run, no subagents.

Files changed: `api/services/wiki/understanding/page_checks.py` (engine v2 helper). New: `tests/backend/understanding/test_und_fixwave_y14.py`. Nothing else.

Replay: harness `scratchpad/y14/replay14.py` (the Y13 harness pointed at `experiment-evidence/umwelt-os/slice13-design_run_report.json` `pre_check_pages`, whole_repo False, repo at `~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`). Outputs `scratchpad/y14/replay14_base.json` (before) and `replay14_final.json` (after); `scratchpad/y14/cmp14.py` diffs them. Baseline reproduces the live slice13 run (97 removal units).

## Per item

### 1. Guard claims on a `return None` exit (`page_checks.py`)
- New `_RETURNS_NONE`, `_ERROR_WORD`, `_none_able(sf, start)`, `_none_exit(u, snap, fid)`, `_guard_claim_bad(text, none_exit, silent)`. `check_guard_exits.fix` (bare branch) uses `_guard_claim_bad`.
- A "returns `None`" clause is not flagged when `_none_exit` holds and the clause has no error word. `_none_exit` = the function's signature is annotated `-> ... None` / `Optional` AND every guard exits with `return None` or a bare `return`.
- Tests: `test_1_return_none_exit_keeps_the_returns_none_claim` (must-not-fire, audit #82), `test_1_bare_return_still_removes_a_returns_none_claim` (must-fire), `test_1_return_none_exit_without_a_none_annotation_still_removes_the_claim` (must-fire, Y9-3 case), `test_1_returns_error_claim_on_a_return_none_exit_still_goes` (must-fire), `test_1_bare_return_in_a_function_annotated_none_able_keeps_the_returns_none_claim` (must-not-fire).
- Replay: key_flows #82 kept. Guard removals 3 -> 2 (the remaining two are the right account-page `plain return` removals).

### 2. Verb check: later ", and the ..." clause (`page_checks.py`)
- New `_OWN_CLAUSE = ,\s+(?:and|but)\s+(?:the|a|an|this|that|its|their|it|each|every)\b`. `_family_bad_one` cuts the verb tail at it (`_OWN_CLAUSE.split(tail, maxsplit=1)[0]`).
- Tests: `test_2_later_and_the_clause_is_not_judged_against_the_subject` (must-not-fire, audit #63), `test_2_verb_in_the_subjects_own_clause_is_still_judged` (must-fire).
- Replay: modules-tasks #63 kept (verb removals 1 -> 0).

### 3. Dangling chain after clause-level meta removals (`page_checks.py`)
- `_PRONOUN_LED` gains `Their` and `Those` (so a removed sentence takes a following "Their ..." / "Those ...").
- New `_REFERENT_LED = ^(?:Their|Those sections|This section)\b`. In `strip_meta`, a sentence that was only clause-cut (`y != x`) and now starts with a referent opener is removed too (logged as meta). The page-subject exemption (`_subject_led`, "This component ..." / "Its" on one-subject pages) is unchanged.
- Tests: `test_3_their_left_by_a_clause_level_meta_removal_goes` (overview :43), `test_3_this_section_left_by_a_clause_level_meta_removal_goes` (overview :74), `test_3_those_sections_after_a_removed_sentence_goes` (configuration :32), `test_3_page_subject_after_a_removed_sentence_is_kept` (exemption), `test_3_clause_kept_half_without_a_referent_opener_is_kept` (must-not-fire).
- Replay: overview "Their folders are not described here.", overview "This section does not link to them.", configuration "Those sections cannot be documented from this material." removed (all three audit sites; all right, V). No other dangling fire (dangling count stays 1, the right #31).

### 4. Sources lines never merge into a later paragraph (`page_checks.py`, `_realign_run`, `realign_sources`)
- `realign_sources` tracks whether the barrier before a run is a table (`after_table`). `_realign_run(run, u, after_table)`: a line that opens a run below a table, with no paragraph before it, stays in place (never moves down). Lines below a heading or a fence keep the Y8-7a behaviour.
- `_realign_run` ends with a fixpoint: a move is undone when the target paragraph keeps its own Sources line (`stay`), or when the target receives a second line (`count > 1`), because `merge_sources` would fold them. Cascades (each line moving on to a paragraph that gives its own line away, e.g. the Endpoints section of architecture) are kept, so the audit-correct Endpoints realignment is unchanged.
- `realign_sources` and `merge_sources` otherwise unchanged; Y12-3 (no move up) unchanged.
- Tests: `test_4_sources_line_under_a_table_stays_in_place_when_a_later_paragraph_names_its_function` (audit architecture #25 and key_flows #84 shape), `test_4_sources_line_under_a_table_with_no_paragraph_after_it_stays`, `test_4_paragraph_line_is_not_moved_into_a_later_paragraph_that_has_its_own_line` (modules-goals shape; old code merged).
- Replay: architecture #25 kept under its table; key_flows #84 kept under its table and not merged into the lock paragraph; modules-goals `schemas.py:48-58` stays under its own GoalCreate paragraph (no longer merged into the GoalUpdate line). Sources-merge removals 41 -> 36. Y8-7a and Y12 down-move assertions still pass.

### 4a / 4b of the brief
Not part of this wave (the brief's item 4 is the Sources merge above). No other edit.

## Replay summary (slice13, `replay14_base.json` -> `replay14_final.json`)

- Removal units: 97 before, 95 after.
- False removals before: 2 (#63 verb, #82 guard). After: 0 (both kept).
- Right removals lost: none. The audit's sources-merge sites #25, #84 and the modules-goals GoalCreate line are no longer merged.
- Removals only after (all reviewed):
  - configuration `Those sections cannot be documented from this material.`: right (audit :32, V dangling).
  - overview `Their folders are not described here.`: right (audit :43, V dangling).
  - overview `This section does not link to them.`: right (audit :74, V dangling).
  - overview Sources line `core/auth/routes.py:1-1277 ...` (orphan of the removed "Their folders" line): logged as meta, but its cites are adopted by the paragraph before it (`_adopt_cites`), none lost.
  - overview Sources line `modules/goals/public.py:1-1262` (orphan of the removed "This section does not link to them." tail, under `## Main Flows`): dropped, see concern 3.
  - modules-goals Sources lines `public.py:1089-1089` and `schemas.py:130-138`: merges inside a stack of Sources lines that all belong to the same paragraph (natural stacking, the same merge the base run did for other lines). Cite set on the page unchanged.
- Citation check per page (set of `[x]()` cites in the final pages, before vs after): only overview `modules/goals/public.py:1-1262` is missing; nothing gained.

## Concerns

1. **Item 1 conflicts with an existing assertion (decision needed).** The brief says "do not fire when the guard's exit really is `return None`". The existing Y9 test `test_und_fixwave_y9.py::test_3_return_none_skip_guard_returns_none_claim_is_removed` asserts that a `return None` guard on an unannotated `submit` still removes "returns `None` when ok is false". Both cannot hold literally. I kept the Y9 assertion (no existing assertion changed) and narrowed the exemption to functions whose signature is annotated to return None or Optional, which is what the audit's `get_active_account` (`core/auth/public.py`, `-> AccountRead | None`) has. If the owner wants the literal rule, the Y9 test must change, which is a BLOCKED-type decision for you.
2. **Item 4 "never move it down" vs the Y8-7a/Y12 down-move tests.** Those tests assert that a Sources line placed above its paragraph moves down into the paragraph that names its function, so a general "never move down" would change them. I implemented the brief's targets instead: (a) a line that opens below a table stays; (b) no move that would be folded into another line by `merge_sources` (target keeps its own line, or receives a second line). A paragraph-owned line may still move down into a paragraph with no line of its own (Y8-7a behaviour).
3. **Dropped whole-file cite on overview.** `modules/goals/public.py:1-1262` (Main Flows Sources line) is no longer on the page. It was orphaned by the removed tail and `_adopt_cites` drops cites under a heading (Y10b-2). The brief's "drop it" condition (its cites appear elsewhere) is not met; the Main Flows H3 subsections keep their own cites. The brief's other option (keep it in place) would need the heading rule of Y10b-2 changed. Owner to decide.
4. **`Their` and `Those` are added to the general pronoun chain** (`_PRONOUN_LED`), so they chain after any removal (verb, guard, trigger, label, duplicate), not only after meta. "This section" was already chained by "This".
5. **Live effect not replayable.** The replay reuses writer text; the lead-table rule and the merge revert only show their full effect on a live run where the model places lines differently.
