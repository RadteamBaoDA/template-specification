# Fix wave C — defects found by the first real-model run (engine v2, slice of 64 files)

The run completed and its citations are sound (584 citations, every file exists, every line range valid). The defects below come from how a real model answers, which the fake model in the tests never did. A full trace of that run (every prompt and raw answer of Stage 1 after extraction, and of Stage 2) is in
`d:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/slice-design_real-trace.json` (`{"log": [{"step", "max_tokens", "prompt", "answer"}, …], "report": …}`), and the pages it produced are in `…/umwelt-os/slice-design_pages/`. Use the trace as the source of truth: for each item, find the step's records, reproduce the defect in a test with the real answer (copy only the part of the answer the test needs, shortened), then fix. Do not call a model.

Files you may edit, in `api/services/wiki/understanding/`: `extract.py`, `rollup.py`, `planner.py`, `brief_naming.py`, `writer.py`, `engine_v2.py`, `validate.py`, `llm.py`, `model.py` (schema tolerance only). In `api/services/wiki/tasks.py`: only the dispatch block at the top of `generate_repo_wiki` (item RR8). Tests in `tests/backend/understanding/` (new file `test_und_fixwave_c.py`). Do not edit `fn_*.py`, `engine_functional.py`, `evaluate.py`, `run.py`, `fake.py`, the fixture, the golden file, the frontend, or the owner files in `implementer-rules.md`. A functional-wiki run is using the `fn_*` modules at the same time.

The image runs Python 3.11: no nested quotes of the same kind inside an f-string, no backslash inside an f-string expression.

`EXTRACT_PROMPT_VERSION` must not change and the extraction prompt must stay byte-identical: about 60 extraction records of the slice are cached under that key and the next runs reuse them.

## General rule (decision of the algorithm author) — applies to every JSON step

A repair call is for an answer that cannot be used, not for an answer in a slightly different shape. So:
1. Every JSON prompt ends with a literal skeleton of the expected object: every field, the type of each, and the allowed values of each enum.
2. A field whose value the code already knows (a key, an id, a path it sent) is not required from the model: the code fills it.
3. Schemas accept the near shapes a model produces: a string where an object with one main text field is expected (`"export_page"` for `{"name": …, "role": …}`), a single item where a list is expected, an enum value outside the list (mapped: `required`, `critical`, `core`, `essential` to `high`; anything else to the middle value), a list longer than the limit (cut to the limit), a missing optional field.
4. After these, a repair call happens only when no object parses or a field with no default is missing.
Measure it: in the trace, `summarize.reduce`, `rollup.component`, `rollup.repo`, `plan.A` and `plan.B` each needed a repair call for every first answer. After your fix, each first answer of those steps in the trace must validate without repair (test this by feeding the raw first answers through the parse path).

## Items

- RR1 `summarize.reduce` (`extract.py`): `key_symbols` comes back as strings. General rule 1 and 3.
- RR2 `rollup.component` (`rollup.py`): the schema requires `key`, the prompt never asks for it. General rule 2. Also find from the trace why `rollup.repo`, `plan.A` (answer used `importance: "required"`) and `plan.B` failed validation, and apply the general rule.
- RR3 capability naming (`brief_naming.py`, `capability_items`): when the handler of an entry has no business label, the item is only the entry kind, so the model saw `[E1] ui_action … [E24] ui_action` and named the capability "User-driven interface action workflow". Each entry item must carry what the code knows: for a UI action its label (resolved text if there is one, else the label key as words), the handler name as words, and the screen; for an endpoint `METHOD path` and the handler name as words; for a job its schedule and handler; for a consumer its topic. Identical item lines are listed once.
- RR4 unknown resolution (`brief_naming.py`, step `brief.question`): excerpts are single lines (only the `def` line), so the model answers "not in the excerpts". An excerpt is the enclosing function's lines (from the function record) cut to 40 lines, within the existing token budget of the call.
- RR5 page assembly (`writer.py`, `engine_v2.py`, `validate.py`):
  - Section mode: the model often answers one section call with several sections (`## Purpose and Scope`, `## Responsibilities`, …), or with the page title as `# Title`, or with `#` instead of `##`. Pages then carry repeated headings (see `architecture.md`: "Purpose and Scope" four times, "# Architecture" in the middle; `overview.md`: every section twice). Rule: from a section answer keep only the requested section. Drop `#` lines equal to the page title. Treat a `#` heading that equals an outline title as `##`. If the answer has a heading equal (after the existing normalization) to the requested title, keep from that heading to the next heading of the same or higher level. If it has no heading, it is the body of the requested section. If it has headings and none equals the requested title, the answer is unusable (handled like an empty answer, RR7). The section prompt says: start with exactly the line `## <title>`, write only this section, no page title, no other section.
  - Page mode: drop a `#` line equal to the page title; when the page has no `##` heading but has `#` headings that equal outline titles, demote them to `##` before validation, so that no section is reported missing and written again.
  - After assembly a page must not contain two headings with the same normalized title: keep the first non-empty one. Add this as the last step before validation and as a test on the real answers.
- RR6 (`validate.py`): `PATH` rejects parentheses, so a citation of a Next.js route-group path such as `[apps/web/src/app/(workspace)/tasks/page.tsx:3-5]()` is not parsed as a citation. Accept parentheses inside the bracket-link form and inside `[Sources: …]()`; the bare `path:a-b` form stays as it is.
- RR7 empty answers (`writer.py`): one `write.section` call returned an empty string (`max_tokens` 2000), and the run report lists four `empty_output` issues. An empty or unusable section answer gets one retry with the output limit doubled (not above the role's limit in `Settings`); if it is still empty, the section is left out and listed in the page issues, as today. Read `AnthropicChatStreamer` in `api/chat/_stream.py` (read only) and say in your report whether thinking output is dropped there and whether it counts against `max_tokens`.
- RR8 (`api/services/wiki/tasks.py`, dispatch block only): an import error of the understanding package left a task in `pending` forever with no log line. Put the import inside a `try`; on any exception log it with the traceback and set the task to failed with the error text, the way the v1 path below does.

## Done when

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` passes (253 passed before this wave) and the regression command in `plan-head.md` passes (49).
- Report to `fix-wave-c-report.md` in this directory: per item, what changed (file, function), the test, and for the general rule a table "step, first answers in the trace, how many validate without repair before and after".
