# Task 19 report: business rules merge and entity lifecycles

Status: DONE_WITH_CONCERNS (concerns only outside this task's files)

## Files
- Created: `api/services/wiki/understanding/fn_rules.py`
- Created: `tests/backend/understanding/test_und_fn_rules.py`
- Not edited: `model.py` (no records added there; `Rule` and `StateMachine` live in `fn_rules.py`), fixtures, golden, other modules.

## Test results
- `tests/backend/understanding/test_und_fn_rules.py`: 6 passed (golden rules AC-76, golden state machine AC-77, UI-only inconsistency and GEN capability, transition without from, deterministic ids under shuffle, label_transitions fills use cases).
- Full suite `tests/backend/understanding -q`: 150 passed, 1 failed, 1 collection error, both outside this task:
  - `test_und_run.py`: collection error (`run.py`, Task 18/24 worker file).
  - `test_und_engine_v2.py::test_v2_on_fixture_concise_and_comprehensive`: `assert 7 == 8` (engine_v2, Task 18 worker file). Nothing in the repo imports `fn_rules` except its own test.
- Line endings: 0 CR bytes in both new files.

## Deviations and decisions
1. `Rule.cls` is declared as `Field("", alias="class")`. The golden compares `model_dump(by_alias=True)` keys, which are `class`. The attribute name `cls` from the brief is kept.
2. `Rule.cap` has default `""` (set after construction), so the record can be built before the capability code is known.
3. `Rule.entity` is also set for validations and calculations (from `entity_of_target` on the raw target). `rule_capabilities` reads `rule.entity` first and falls back to reach through the guard's function, which gives the same result as the brief's rule.
4. Unknown ids continue the Brief numbering by counting `brief.unknowns` of the same kind. `merge_rules` does not append to `brief`; the caller does.
5. `label_transitions(machines, use_cases)` accepts any iterable of objects with `.id` and `.rules`, since the Task 20 use-case model does not exist yet. Re-check the signature when Task 20 lands.
6. `Rule.statement` was not specified in the brief; it is filled with a short deterministic sentence (message, condition, transition text, or expression).
7. Transition `final` is computed as "no transition with `from == state`"; transitions with no `from` (drawn as `ANY`) do not count as leaving any state.
8. One extra test (`test_label_transitions_fills_use_cases`) was added beyond the brief's list; its assertion was corrected to the renderer's title-based label, which is the intended behaviour.
9. Process note: I wrote the module before the test file. I then moved the module aside, confirmed the new tests fail at collection (ImportError), and restored it before the passing run.

## Final pytest tail (task file)
```
tests/backend/understanding/test_und_fn_rules.py ......  6 passed, 3 warnings
```
