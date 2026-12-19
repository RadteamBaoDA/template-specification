# Fix wave B — functional wiki and evaluation runner

Source of findings: `final-review-b.md` in this directory (read it fully first: each finding has file, line, evidence and a smallest fix). This brief says which findings to fix and gives the decisions the review left open. Where this brief and the review differ, this brief wins.

Files you may edit: `fn_rules.py`, `fn_usecases.py`, `fn_matrix.py`, `fn_phrase.py`, `fn_pages.py`, `engine_functional.py`, `evaluate.py` and their tests `tests/backend/understanding/test_und_fn_*.py`, `test_und_engine_functional.py`, `test_und_evaluate.py`. Do not edit any other module of the package (`extract.py`, `llm.py`, `fake.py`, `brief*.py`, `validate.py`, `context.py`, `engine_v2.py`, `run.py`, …), the frontend, the fixture files, or the owner files named in `implementer-rules.md`. Another worker is editing the other modules at the same time; if a test needs a fake model with new behaviour, build it inside your test file.

The golden file `tests/fixtures/order_app.golden.json` is the expected result for the fixture and stays as it is. If one of your fixes changes a golden value, stop on that item and report it with the old and new value; do not edit the golden.

Every fix gets a test that fails before the fix and passes after it. Do not weaken existing assertions.

Why this matters: right after this wave the code runs for the first time against a real model on a repository of about 1,500 source files (Python back end, React front end, no Java). The review items are the ones that would make the pages of that run wrong or unreadable.

## 1. Critical C-1 (`fn_pages.py`, `fix_leaks`)

Fix as the review says: sections whose items are built by code or locked (Main Flow, Alternative and Exception Flows, Postconditions, Preconditions, Business Rules, all tables) never go to the repair call; their leaked tokens are replaced directly. A free-text section's repair answer is accepted only when its citations equal the original's in order and its count of list items is equal; otherwise replace the tokens directly.

## 2. Important findings

Fix I-2, I-3, I-4, I-5, I-7, I-8, I-9, I-10, I-12, I-13, I-14, I-15 as the review describes. Decisions for the rest:

- I-1 (slot check): states and roles are matched case-insensitively, on word boundaries, with `_`, `-` and space treated as the same separator (`IN_PROGRESS` matches "in progress"). Names shorter than 3 letters are not matched. Roles are the Brief actor names plus `auth.role` keys and permission subjects. A sentence that names a state or role that is not in its own step's slots is replaced by the template, as today. This raises the number of template sentences when a state name is also an ordinary word ("new", "open"); that is accepted, because a template sentence is always correct.
- I-6 (endpoint, job and consumer use cases): trigger comes from the entry fact (`METHOD path`, the schedule expression, the topic or queue name); new template `actor_endpoint` in both languages ("{actor} calls {label}." / "{actor} gọi {label}."), and for jobs and consumers a sentence without an actor ("The system runs {label} on schedule." / "The system receives a message on {label}."), Vietnamese forms in the same style as the existing templates. Inputs are the targets of validation facts located in the handler function, plus those in the handler's request type when the facts identify that type; when neither exists the use case has no inputs and no `validate_input` step.
- I-11 (FA-PRF-05.4): in `llm_part`, a sentence is dropped when it names a known role, state, `BR-…` id or `UC-…` id that is not in the records given to that call. Use the same matcher as I-1. Count it in `removed`.

## 3. Minor findings that are part of this wave

- M-1: transition rule statements use a template ("{entity} can change from {from} to {to}.", with "any state" when `from` is empty; Vietnamese form too), with the entity's business name when the Brief has one; boundary scenario titles use the field's label; the rule fallback "Condition: `…`" moves to the Traceability column and the statement cell says that the condition could not be worded (short fixed sentence in both languages).
- M-2: `render_citations` keeps the line range: the link text is `path:a-b` and the URL carries the line anchor, using the anchor helper in `api/services/wiki/content.py` (read it; do not edit it). The functional pages must give the same citation form as the developer wiki pages, because the run's citations are checked by a script against the repository.
- M-4: Features table rows have as many cells as the header.
- M-6: `STATUS_RE` matches whole name parts only (`status`, `state`, `stage`, `phase`, `lifecycle` as a word in a snake_case or camelCase name); `useState`, `statement`, `estate`, `status_code`, `statusCode`, `http_status` do not count.
- M-12: state names in Mermaid are quoted or escaped so that spaces and punctuation do not break the diagram.
- M-18: `cell` (and any other place that puts repository text into Markdown) escapes `<`, `>` and `|`, and replaces line breaks with a space.

Other Minor findings are not part of this wave.

## Order

C-1, then I-1 to I-12 (pages), then M-6, M-1, M-2, M-4, M-12, M-18, then I-13 to I-15 (runner). If you run out of room, stop at an item boundary and say which items are left.

## Done when

- The full new suite and the regression command in `plan-head.md` pass. The other worker's modules may be mid-edit: if failures are only in their tests (`test_und_extract`, `test_und_llm`, `test_und_rollup`, `test_und_brief_naming`, `test_und_planner`, `test_und_engine_v2`, `test_und_context`, `test_und_validate`, `test_und_frame`, `test_und_understand`, `test_und_writer`), say so and report your own modules' results.
- Report to `fix-wave-b-report.md` in this directory: for each item, what changed (file, function) and the test that covers it; anything not done and why.
