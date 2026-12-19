# Task 11 report: stage-1 orchestrator, canned extraction, fixture fake LLM, golden test

Status: BLOCKED on one assertion (`test_stage1_top_thing_label`). Everything else in Task 11 passes.

## Files

Created (all under `deepwiki-open/`, LF, no BOM, 0 CR bytes checked):
- `api/services/wiki/understanding/understand.py`: `understand(root, run, *, filters=None, readme=True) -> (Understanding, Snapshot)`, order as in the brief. Stats: union of extraction, call and brief stats, plus `files, functions, facts, edges, entries`. The brief's own stats are merged with `setdefault`, so they do not overwrite the counts.
- `tests/fixtures/order_app.extraction.json`: copied verbatim from the brief (validated as JSON).
- `tests/backend/understanding/fixture_llm.py`: `FIXTURES`, `FIXTURE_ROOT`, `GOLDEN`, `CANNED`, `materialize`, `extract_responder`, `fixture_fake`, `fixture_understanding`, `q`. The responder parses `<file path=… lines=a-b>` from the prompt and reads the fixture file from disk, so line numbers come from the same `splitlines()` the reader uses.
- `tests/backend/understanding/test_und_understand.py`: the four tests from the brief, verbatim.

Edited (one module fix, see below):
- `api/services/wiki/understanding/brief_naming.py`, `raise_unknowns`, `ui_only_permission` branch.

Not touched: `fake.py` (no change needed), `tests/fixtures/order_app.golden.json`, anything under `tests/fixtures/order_app/`.

## Module fix (1)

`brief_naming.raise_unknowns` reported every UI permission as `ui_only_permission` unless its literal `(subject, object)` pair matched an API permission. After `bind_templates` the UI object is the action key (`OrderDetailComponent#approve`) and the API object is the method (`OrderController.approve`), so they never match, and the fixture got a spurious unknown.

FA §2 table row and FA-BRF-30 define the kind as: "an action is restricted by role in the UI but its endpoint has no `auth.permission`". The fix follows that definition: for a UI permission whose object names a `ui_action` entry, the permission is granted when an API permission with the same subject sits on a function in that entry's reach (matched by qualified name). If no action entry exists, the old pair check is kept. No existing test covered this branch; the brief-naming and brief suites still pass (29 passed).

Result: golden `brief_unknowns` now matches (`state_gap` on `Order.status:CANCELLED` only).

## Blocked assertion (golden vs FA-LBL-05)

- Test: `test_stage1_top_thing_label` (`tests/backend/understanding/test_und_understand.py`)
- Golden path: `top_thing_label.Order`
- Expected: `"Đơn hàng"` (the table comment of `orders`)
- Actual: `"Chi tiết đơn hàng"` (the Detail screen title)

Rule that produces the actual value: FA-LBL-03 (screen title propagates to the entity most used by the screen's entries, weight × 0.7) with FA-LBL-05 and PC-10 (`origin` = base weight of the label's source; title base weight 1.0, table comment 0.9). Labels on `data.entity:Order` after propagation:

```
thing 'Chi tiết đơn hàng' origin 1.0 score 0.7   (ui.text:detail-title)
thing 'Danh sách đơn hàng' origin 1.0 score 0.7   (ui.text:list-title)
thing 'Tạo đơn hàng'     origin 1.0 score 0.7   (ui.text:create-title)
thing 'order'           identifier
```

The table comment `"Đơn hàng"` (origin 0.9) is computed but cut by the top-3 rule (FA-LBL-05), since three origin-1.0 titles fill the slots. The first-by-origin tie is then broken by text: "Chi…" < "Danh…" < "Tạo…".

No spec rule prefers the table comment over a screen title (FA-PRF-06 in the FA spec is the code-leak check; PC-10 cites it for the top label, but the rule text does not support the golden value). The module follows its brief (Task 7 seeds and step 3, both documented), so I did not change `labels.py`, and I did not edit the golden.

The golden can be satisfied only if propagated labels keep a propagated origin (for example `origin = seed weight × 0.7` = 0.7 for the titles, so the 0.9 comment wins). That contradicts FA-LBL-05's "origin = base weight of the label's source". Decision needed from the planner: either (a) keep FA-LBL-05 and change the golden to `"Chi tiết đơn hàng"`, or (b) change the origin rule for propagated labels in FA-LBL-05 / PC-10 and then `labels.py` gets a one-line change and its test expectations are re-checked. Not done here.

## Test output

```
$ .venv/Scripts/python -m pytest tests/backend/understanding/test_und_understand.py -q -p no:cacheprovider
E       AssertionError: assert 'Chi tiết đơn h\xe0ng' == 'Đơn h\xe0ng'
1 failed, 3 passed, 1 warning
  passed: test_stage1_golden, test_stage1_without_readme, test_stage1_prompt_sizes
  failed: test_stage1_top_thing_label

$ .venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider
FAILED tests/backend/understanding/test_und_understand.py::test_stage1_top_thing_label
1 failed, 141 passed, 21 warnings

$ regression (test_wiki_task, test_wiki_tasks_api, test_wiki, test_wiki_content, test_wiki_structure)
49 passed, 2 warnings
```

The per-key comparison against the golden (run with a scratch script, not committed) shows all stage-1 keys equal except `top_thing_label`. `components`, `endpoints`, `links`, `entries`, `labels_in_top3`, `test_targets`, `actors`, `capabilities`, `entities`, `external_systems`, `brief_unknowns` and the drop counters match. Golden keys for later stages (`rules`, `use_cases`, `state_machines`, `permission_matrix`, `scenario_counts`, `boundaries`, `covered`, `functional_unknowns`, `frame`) are not stage-1 outputs and were not compared.

Stage-1 stats on the fixture: 18 extract calls, 0 chunked, 0 degraded, 50 facts kept, 0 dropped ungrounded, 0 dropped short quote, 23 functions, calls exact 13 / inferred 1 / unknown 9.

## Deviations

- `fixture_llm.py` computes `lines` from the file on disk for every extraction call (not from the prompt text), because the prompt carries only the numbered excerpt. Same `splitlines()` as the reader, so numbers agree.
- `understand.stats` also merges the brief's stats with `setdefault`, since the brief calls `setdefault` on its own counts. No key collides in value.
