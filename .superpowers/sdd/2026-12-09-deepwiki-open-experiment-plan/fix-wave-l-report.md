# Fix wave L report

Status: DONE_WITH_CONCERNS.

Tests: `tests/backend/understanding` 354 passed (341 + 13 new in `test_und_fixwave_l.py`); `tests/backend/services routers schemas` 79 passed (433 together). Golden: no difference. No docker, no real model; the extraction cache was copied to the scratchpad and the copy was read.

## Changes by item (api/services/wiki/understanding/)
- L1 `fn_usecases.py`: `_depths` (call depth from the entry handlers, a link edge costs 0), `_entity_and_side_effects` (first write in walk order at the smallest depth is the primary entity; other written entities -> `UseCase.side_effects`), `_walk_events`, `_cap_code(ctx, brief, entries, entity)`: capability of the first entry; a client-call entry takes the capability of the provider endpoint entry it links to; when that endpoint is no entry (the real case), the capability that mostly works on the entity (most entries whose own top entity it is, then fewest entities). Use-case ids are numbered after this. `fn_pages.py` `uc_body`: line `Side effects: <entity names>`. `fn_phrase.py` `phrase_use_case`: the goal fallback is the write step of the primary entity (when there is no result step).
- L2 `labels.py`: `screen_name(u, key)` = title label, else the route (`ui.route` component), else component words (`TaskForm` -> `Task form`); used by `fn_pages.screen_label` and `fn_phrase._screen_name`. A title `ui.text` whose key is also a `ui.message` key in the same file is no longer a screen title. Note: with the current code and cache the label of `TaskForm` was already `TaskForm`, not the message; the message label I found is on the function node (`ui.message` -> `labels[f.fn]`), and a `ui.text` title with a message key is the only path into `ui.screen:<key>`. I could not reproduce the old page text from the cache, so this path is closed by the guard, not confirmed as the original cause.
- L3 `fn_usecases.py`: `_call_trigger` returns 5 items (label, found, exact, has real text, handler words); `UseCase.trigger_mode` = chooses / submits / starts (new field, `trigger` dict unchanged because tests compare it whole). `fn_phrase.py`: templates `actor_submit`, `actor_start`, `trigger_*`, `no_screen` (en and vi), `trigger_text`, `trigger_label` (title instead of handler words in prompt, title fallback and `fn_matrix.py` scenarios). `fn_pages.py` Summary Trigger line uses `trigger_text` (unchanged `label on screen` for a `chooses` use case without screen, endpoints, jobs).
- L4 `fn_usecases.py`: request-type validation facts -> one `check` step with `slots.kind == "request"` per function position (adjacent ones merge); guard checks (`kind == "condition"`) never merge and at most `MAX_GUARD_STEPS = 3` stay, the nearest to the handler; the others remain exceptions and rules. `fn_phrase.py`: `validate_request` template "The system validates the request."; `check` template now "The system checks that the request does not break this rule: {rule}." (deviation: the brief's "checks that <condition>" cannot be worded without knowing the polarity of a failure message). `fn_rules.py` `validation_text`/`field_words`/`_bounds`: wording as in the brief, min and max merged, message wins, built in `_validation_rules` (so `Rule.statement` never is a key); `fn_phrase._fact_text` uses it for validation facts without message; `phrase_rules` (en) uses it too, with the UI field label when there is one; vi keeps the old templates. `fn_pages.py` rules page Traceability shows `target (constraint)` for validation facts instead of the raw key.
- L5 `fn_phrase.py`: calculation target list joined (`_as_items`, suffix-duplicates dropped), `calculate_long` ("The system recalculates <target>.") over `MAX_EXPRESSION = 120`; guard exception with empty message gets `UCException.error_type` and template `exc_rejected` ("... the request is rejected (value error)."); with neither message nor type the item is dropped (also an empty error-handler message), in `fn_usecases._build`.
- L6 `fn_rules.py` `rule_capabilities`: third criterion, capability with most entries whose reach touches the rule's file(s); tie or none -> `GEN`.

## Acceptance (real repository, slice tasks,goals,auth,account,en-us, stub model, cache copy)
| figure | before | after |
|---|---|---|
| `GEN` rules | 133 of 247 | 79 of 247 |
| use cases per capability | AUT 9, ACC 4, AUTH 3, OWN 3, GOA 6, TAS 4, OTH 2 | AUT 9, ACC 4, AUTH 3, OWN 3, GOA 5, TAS 5, OTH 2 |
| create-task use case | UC-GOA-02, goal Goal | UC-TAS-02, primary entity Task, `Side effects: Goal` |
| trigger / step 1 | `action handle submit on ...` | `User (not determined) submits Task form` / `User (not determined) submits Task form.` |
| screen label | TaskForm | Task form |
| main flow | 6 steps, one check step "checks that allows the action (16 items)" | 8 steps: 3 condition checks, 1 "validates the request.", create, recalculates goal progress, updates Goal |
| `TaskCreate.title` rule | `title max_length` / `title min_length` | `Title must be between 1 and 500 characters long` (both rules) |
| `TaskCreate.description` rule | `description max_length` | `Description must be at most 10000 characters long` |
| pages with `['`, `shows ""`, `.max_length`, `.min_length`, `action handle` | 2, 19, 3, 4, 1 | 0 of 61 pages |
| goal (template fallback) | The system updates Goal. | The system creates <Task entity business name>. |

## Changed assertions (existing tests)
- `test_und_fn_phrase.py::test_rule_statements`: `BR-ORD-02` statement is now `Customer name is required` (the fact's message, upper-cased, no full stop) instead of `Tên khách hàng is required.` (UI label template).
- `test_und_fn_usecases.py::test_check_steps_merge_over_12`: 14 guards now give 3 check steps and 14 exceptions/rules instead of one merged step with `count == 14`.
No golden difference.

## Concerns / not verified
- The entity business name in the stub brief is the table comment ("Persistence model representing an actionable owner task."), so the goal/title read badly offline; with the real model run the brief names may differ. Not part of L1-L6.
- Guards extracted from `except X` handlers (`exc is TaskMissing`) still count as condition checks (nearest to the handler) and read oddly; no filter added.
- A capability for a client call with no provider endpoint entry is chosen by entity ownership (my reading of "entities reached deeper do not move a use case"); the brief did not say what to do when the provider is no entry.
- The old screen-label problem could not be reproduced (see L2).
- Not run: real model, docker, full generation.
