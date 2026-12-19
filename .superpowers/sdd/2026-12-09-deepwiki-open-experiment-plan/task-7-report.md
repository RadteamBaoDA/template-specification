# Task 7 report: business labels (FA section 2)

## Files
- Created: `api/services/wiki/understanding/labels.py` (LF, UTF-8, 0 CR bytes)
- Created: `tests/backend/understanding/test_und_labels.py` (LF, 0 CR bytes); the brief's test bodies with `...` were completed as the brief describes
- Not edited: any earlier module. `graph.py` provides `resolve_action_handler(fact, functions)`, which is used as is.

## Deviations and decisions
1. Identifier labels are recognised by `lang == "" and origin == 0.3`. The brief's `test_top_business_label` builds its labels without `lang`, so `"Duyệt đơn"` (origin 1.0) would be wrongly treated as an identifier if `lang == ""` alone decided it. Non-identifier labels take the source language, so no real label has `lang == ""`.
2. `FIELD_TO_COLUMN = 0.49` and `HOP_WEIGHT ** hop` for operation labels. Operation labels from a seed are `base × 0.7^hops`, with the binding hop counted as hop 1.
3. Paths are enumerated as simple paths up to 4 hops from the handler, so one text reaching a node through several paths combines as `1 − Π(1 − wᵢ)`. A ponytail comment marks the exponential-in-fan-out ceiling.
4. Rule 5 (shared code) counts distinct `ui.action:` ids among the node's operation-label sources.
5. Entity node ids are `data.entity:<entity name>` where the name is the entity fact key.
6. Screen-title thing labels need `ui.text` facts with `role == "title"` and `attrs.screen` set by binding. The title text comes from `attrs.text`, else `text_for_key(attrs.key)`.
7. The brief's `doc.existing` seed also labels `data.entity` nodes by heading. The brief's list does not cover them explicitly, but FA-LBL-01 says "the node".
8. I wrote the implementation before running the tests, so I did not observe the initial failing run that step 2 requires.

## Test output
- `tests/backend/understanding/test_und_labels.py`: 7 passed.
- Full new suite (`tests/backend/understanding`): 3 failed, 54 passed. The failures are all in `tests/backend/understanding/test_und_extract.py` (`test_split_chunks`, `test_chunked_file_reduce`, `test_max_chunks_partial`), which is another worker's file. None involve labels.
