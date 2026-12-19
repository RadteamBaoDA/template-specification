# Fix wave P report

Status: DONE_WITH_CONCERNS.

Tests: understanding `407 passed` (392 + 15 new in `test_und_fixwave_p.py`); services/routers/schemas `79 passed`.
`git diff --stat HEAD -- content.py structure.py prompts.py`: empty. No CR bytes in new/edited files. No background processes.

## Items (real cause -> change)

### P1 no invented states
Cause: `fn_phrase._rule_slots` built the `states` slot with `_mentions(source, s)` over every state of every machine
(plus transition from/to). `_mentions` treats `_` as a separator, so `completed_at` matched `completed`, and `complete`
(AccountDeletionOperation phase) matched as an inflection stem. The slot was then printed into the model prompt
(`states=complete, completed, done`) and the model echoed it into the statement.
Change (`fn_phrase.py`): `_literal_state` (a state counts only as a quoted literal of the rule's own text);
`_rule_slots` uses it; the prompt body no longer carries `states` (or `source`); a model text with a `state(s):` list is
rejected (`_STATE_LIST`) and falls back to the message-only frame. Allowed states for `slot_check` are the same literals.
Offline check with a stub that echoes `states: complete, completed, done`: no statement contains it (BR-TAS-51 ->
`Rejected with "completed_at is only valid for a done task"`).

### P2 guard direction from the source
Cause: `Rule.negated` came from the extraction's `negated` attribute (model judgment) and `condition_text` was the
model's paraphrase. BR-GOA-19: condition `not set(...).issubset(...)` with negated=True -> prompt said "rejected when
FALSE: not ..." (inverted). BR-TAS-26: paraphrase "... returns no live task" was worded as "a live task is found".
Change: new `guards.py` (`guard_form`, `excerpt`): finds the `if`/`elif` header of the raise/throw/error return (Python
indentation; TS braces and one-line `if (c) return/throw`), joins multi-line conditions verbatim; `assert c` /
`require(c)` -> hold. `fn_rules._guard_rules` (new `Rule.form`: reject | hold | unknown): condition_text = source
condition, `negated = (form == "hold")`. `fn_phrase._phrase_batch`: direction text "the request is rejected WHEN the
following is TRUE/FALSE: <cond>" plus the guard's source lines +-5 in the rule tag (`_guard_lines`). `phrase_rules`:
`form == "unknown"` -> `_guard_neutral`, `Rejected with "<msg>" (condition: <recorded>)`, no model call, no "when"
(templates `guard_neutral`, `guard_rejected`, EN + VI).
Guards on the slice (169 facts / 152 rules): reject 159 facts / 146 rules; hold 0 / 0; unrecognised 10 facts / 6 rules
(error-mapping handlers `except X`, `exc is X`, framework validation errors: no `if` block).
Phrasing input (stub run, `p_acc.py`):
- BR-TAS-26: `condition=the request is rejected WHEN the following is TRUE: goal_id is None and not await
  session.scalar( select(Task.id).where( Task.id == task_id, Task.workspace_id == scope.workspace_id,
  Task.deleted_at.is_(None), ) )` + source lines 790-805.
- BR-GOA-19: `condition=the request is rejected WHEN the following is TRUE: not set(allow_deleted_ids).issubset(task_ids)`
  (before: negated=True, "FALSE") + source lines 939-949.
My guess confirmed (model direction was the cause), with one addition: the paraphrased condition text also had to be
replaced by the source text, otherwise the polarity word and the text disagree.

### P3 free-assignment sentence
Change (`fn_pages.lifecycle_page`, `_sends`; `branches.sent_values`): fixed sentence `The server accepts any of the
states above when the <field> is changed in: <titles>. A screen may offer fewer values.`; per use case
`<title> sends: done, todo. [task-list.tsx:349]()` when the call site (an edge into the use case's client handler,
from a function in the file whose stem equals the screen) has `field: 'a'` or `field: c ? 'a' : 'b'` within 10 lines and
inside its own parentheses, and all literals are states. Task page now: `Mark {title} {state} (Task list) sends: done,
todo.`; the task form (`{ ...payload }`) gets nothing.

### P4 internal checks
Cause confirmed: guard facts of helpers (`lock_owned_goal_links`, `reconcile_task_milestone`, `linked_task_completion`)
were listed under every use case that walks through them.
Change (`fn_usecases.py`): `_Ctx.fn_entries`, `_internal_check` (call depth from the provider handler >= 2, so handler 0
and public function 1 are the chain; function reached by >= 3 entries; message does not quote a snake_case request field),
`UseCase.internal_checks`, no exception item (so no test row, the matrix reads exceptions only); `fn_pages` prints one
bullet `Internal checks: <rule ids> <citations>` at the end of the exceptions. Rules stay in the catalogue and `uc.rules`.
Deviation from the brief's wording: depth alone also caught BR-TAS-24 ("goal_id must identify an active goal ...") and
BR-GEN-49 (entity_ids) at depth 2 with 3+ entries; the audit marks those as correct user-facing checks. Added the
"message quotes a request field" exemption to keep them. Internal on the slice: BR-TAS-29 (432), BR-TAS-50 (449),
BR-TAS-30 (497), BR-TAS-25 (529), BR-GEN-56 (916).

| use case | exceptions before -> after | test rows before -> after | internal checks |
|---|---|---|---|
| UC-TAS-02 Create task | 10 -> 5 | 11 -> 6 | BR-GEN-56, TAS-25, TAS-29, TAS-30, TAS-50 |
| UC-TAS-03 Delete task | 9 -> 4 | 10 -> 5 | same five |
| UC-TAS-04 Mark task state | 15 -> 11 | 16 -> 12 | same five |
| UC-TAS-05 Update task | 15 -> 11 | 16 -> 12 | same five |
(tasks capability test page 76 -> 63 table lines.) "Before" = wave O pages in the scratchpad `o_pages_after`.

### Small: States list citations
`fn_pages.lifecycle_page`: bullets carry no citations except the initial state's extra one; the shared enumeration
citations sit at the end of the last bullet (same line, so each list still carries evidence).

## Changed assertions
- `test_und_fixwave_n.py::test_n5_n6_lifecycle_page_parts`: old sentence "can be set to any of the states above in:" ->
  new fixed sentence (P3).
- `test_und_fixwave_m.py`: `test_m5_guard_statement_frame_is_code_and_polarity_is_in_the_prompt`,
  `test_m5_unreadable_condition_keeps_the_message_alone`, `test_m6_prompt_gets_the_use_cases_a_rule_applies_to`: assertions
  unchanged; they now take `tmp_path` and write the guard's source (new helper `_source`) because direction is read from
  files (fixture had no files; g2 became an `assert ok` guard at line 30 and g3 moved to line 33 so the blocks do not overlap).
- `test_und_engine_functional.py::body_lines`: consecutive `- ` items are one block, so a list carries its citation run on
  the last item (the "no sentence without evidence" check is kept per block).
No golden file changed.

## Not verified / limits
- Real-model wording is not exercised (stub only); BR-TAS-26 reads "could not be worded" offline until a real model words it.
- `hold` (assert/require) has no occurrence in the slice; covered by unit tests only.
- P4 is general, not tasks-only: it also moves e.g. auth "CSRF protection is not configured" and "CSRF token is invalid"
  (`routes.py:533`, helper `_lock_owner_session`) to Internal checks on UC-AUT-01 (5 rules). The CSRF-token one is
  user-visible; the brief's depth+entries rule cannot tell. Owner decision needed (could exempt authorization-class guards).
- Baseline pages (`o_pages_after`) were produced by the previous worker; a few unrelated lines differ from them (e.g. a
  transition step "changes from to datetime.now(UTC)" is now "The state of ... changes"), not caused by this wave as far as
  I traced; the package is untracked so no exact before-build was possible.
- `sent_values` handles one literal or one `c ? 'a' : 'b'`; nested ternaries/objects built elsewhere give nothing.
- Python 3.11 f-string rule respected by inspection only; no 3.11 interpreter here.
