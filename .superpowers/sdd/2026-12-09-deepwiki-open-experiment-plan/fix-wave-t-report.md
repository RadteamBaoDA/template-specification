# Fix wave T report

Status: DONE_WITH_CONCERNS (T0, T1, T2.1-T2.7, T3 done; nothing tried with a real model).

Tests: `tests/backend/understanding` 476 passed (461 baseline + 15 new in `test_und_fixwave_t.py`);
`services routers schemas` 79 passed. `git diff --stat HEAD -- content.py structure.py prompts.py`: empty.
No CR / BS bytes in edited files (checked).

## Files
- NEW `fn_mock.py`: `build_mock` (model of one screen), `render_mock`/`render_html` (one line of HTML, inline styles, every
  text through `html.escape`), `mock_table` (Element | Type | Rule or condition | Use case). Screen facts are found by
  `attrs.screen` or by the file of the screen (`ui.screen` path, or the function named like the screen), since many fields
  have no `screen` attr (task-form.tsx).
- NEW `fn_diagrams.py`: `Chart` / `Seq` builders (generated ids, `clean()` labels, `fence()` refuses a block that
  `validate.mermaid_ok` refuses, empty gives ""), `use_case_flow`, `feature_map`, `screen_navigation`, `data_model`,
  `system_overview`.
- `fn_pages.py`: use case body (Summary table, flow diagram, exceptions table, rule ids line), feature page (feature map, use case
  table, screens: table, navigation diagram, mocks + element tables, ER diagram, rules count per class), overview (context map +
  4-column table), rules page (class summary table first). `_SKIP` of the leak check now skips a mock line.
- `parsers.py`: `sniff_controls` (T1 control sniffer); `understand.py`: one call line + stat `controls_sniffed`
  (needed to run the sniffer; file is in wave S's list, not wave R's).
- T0: `ui_errors.find_ui_text(..., status_ok)` and `fn_usecases._with_ui_texts` (counts guard exceptions per status).
- Tests: `test_und_fixwave_t.py` (15 tests: T0 status rule, mock controls/required/escape/none/determinism, control sniffer,
  flow diagram, label cleaning for all diagram kinds, feature map, ER, overview, navigation, page order, every Mermaid block of
  the fixture app passes `mermaid_ok`, leak check skips a mock).

## T0 result (slice, stub model)
Exceptions with a UI text: before 11, after 6.
Dropped (5): UC-TAS-03 BR-TAS-45 and BR-TAS-46, UC-TAS-05 BR-TAS-43, BR-TAS-44 and BR-TAS-46 (each use case has two or three
guards with 409). Kept (6): UC-ACC-01 BR-ACC-33 and BR-GEN-89, UC-AUT-10 BR-AUT-25 and BR-GEN-89, UC-GOA-02 BR-GOA-10, UC-TAS-01 BR-TAS-23.
**Side effect to know**: UC-TAS-05 BR-TAS-43/44 were the correct matches of wave S (stale revision on the update form,
`task.conflictDraftRetained`); with three 409 guards in that use case they lose their text too. The rule cannot tell a right
status match from a wrong one; the update form is no longer covered.
**Not as expected**: UC-GOA-02 BR-GOA-10 and UC-TAS-01 BR-TAS-23 still carry the conflict text. In both use cases that guard is
the only guard whose status the code can read as 409 (the other guards of UC-TAS-01 give no status: they have no
`HTTPException` in their lines), so the stated rule ("exactly one guard with that status") keeps them. Dropping them needs
another rule (e.g. also require a message/subject agreement); I did not invent one.

## T1 mock screens
Slice: 9 mocks on 7 feature pages (limit 4 per feature): goals page 4 (Task form, Task list, Goal detail, Goal list),
tasks page 2 (Task list, Proposal review), auth page 1 (Change password dialog), account pages 2.
Check against source `task-form.tsx`: fields title, description, goal id, entity ids, status (select), due date (date),
due instant (text) in source order; title shows `*` (required rule exists); the buttons are the labelled actions of the file
(Load current task, Keep my draft..., Cancel) plus the two command triggers as primary (update task / create task share this form,
the mock cannot tell which one the person sees). Goal form (`goal-form.tsx`) has no screen in `cap.screens` of the brief, so it
gets no mock (screens come from the brief); goals page shows Goal detail and Goal list instead.
Wrong or weak in the mock: (a) the Task list mock draws a checkbox AND a primary button both labelled "Mark {title} {state}"
(the `ui.field done` and the `ui.action toggleMutation` are one control in the source); (b) catalogue texts keep their
`{placeholders}`; (c) change-password fields show no `*` (no required rule found); (d) the "Use case" cell of fields is empty
when the use case lists no input of that name; (e) screens with fields never get the list placeholder (rule from the brief).
Sniffer: `controls_sniffed` is counted in stats; task-form `dueAt` stays text (source is `type="text"`), `dueDate` was already date.

## T2 diagrams (58 pages)
sequenceDiagram 29 (use case pages and inline use case sections), flowchart 8 (7 feature maps + 1 system overview),
erDiagram 5, navigation 0 (the slice has no navigation between two capability screens), state diagrams 3 (existing).
Deviations: (1) `erDiagram` relations `}o--||` are followed by a `%% {` comment line because `mermaid_ok` counts braces naively
and refuses any block with an unpaired `}`; valid Mermaid either way. (2) The feature map takes actors from the use cases because
`Capability.actors` is empty for every capability of the slice (same for the overview map); "Who Uses It" still lists only
`cap.actors` (wave J pins actor bullets without citation). (3) The overview external systems are connected only through
publish/notify steps whose topic matches an external system; the slice shows none. (4) A `break` per exception is limited
to 4 distinct (condition, text) pairs; the note counts the rest.

## T3 pages
Use case page: Summary table, flow diagram, Preconditions, Main Flow, exceptions table (`# | When | Result | Shown to the user | Rule`),
Postconditions, Business Rules (ids as links, one line, cited), Test Scenarios, Traceability. The "Screens" subsection of the use case
page was dropped (screen is in the trigger cell and in the diagram). Feature page order as in the brief. Non-standalone use cases keep
their inline `###` sections after the Use Cases table (the only place their flow lives) - the brief's "paragraphs go" was read as the
repeated sentences, not these flows. Evidence: every mock and diagram is followed by a citation line; the old per-line evidence
test skips the mock line itself (see changed assertions).

Counts (58 pages, offline stub, compared with the Q1 offline run of the same slice, `o_pages_q1after`):
total characters 246 575 -> 291 293 (+18%); characters without diagrams and mock HTML 245 964 -> 253 809; the HTML and
Mermaid add the rest. Words outside tables/code/diagrams: UC-TAS-02 550 -> 297, UC-TAS-05 745 -> 308, UC-TAS-03 534 -> 263;
feature pages 37-48 -> 36-51 (the stub model writes no "What It Is For" text; tables grew by the element tables); overview 10 -> 10.
So the text outside tables fell about 45% on use case pages, but total characters grew because mocks, element tables and diagrams are new.
Samples (`experiment-evidence/umwelt-os/wave-t-samples/`): `fn-feature--tasks.md`, `fn-feature--goals.md`, `fn-feature--auth.md`,
`fn-uc--UC-TAS-02-create-task.md`, `fn-uc--UC-TAS-05-update-task-form.md`, `fn-uc--UC-TAS-03-delete-task.md`, `fn-overview.md`
(raw `[path:a-b]()` citations, stub model, language en).

## Changed assertions (all pin text that T3 removes on purpose)
1. `test_und_fn_pages.py::test_m4_features_table_cells_match_header` and `test_und_engine_functional.py::test_m4_m18_pages_on_fixture`:
   overview rows are selected by `](fn-feature--` and must have 4 columns (were rows starting `| [` with 3): the overview table is
   `Capability | What it does | Use cases | Page`.
2. `test_und_fn_pages.py::test_i6_trigger_line_without_screen`: the Summary is a table, so the trigger is a table cell instead of
   the `- Trigger: ...` bullet; the "no ` on `" check is kept on that cell.
3. `test_und_engine_functional.py::body_lines`: lines that start with the mock `<div style="max-width:560px` are skipped (its evidence is
   the next line, a citation run); stricter coverage of mocks is in `test_und_fixwave_t.py`.

## Not verified / concerns
- No real model: mock and diagrams are code, but the page text next to them came from the stub.
- Mermaid is only checked by the package's light check (`mermaid_ok`), not by Mermaid 11 itself; participant aliases in sequence
  diagrams are unquoted (cleaned text), `erDiagram` uses `e1["Label"]` aliases (Mermaid >= 10.5).
- Leak check treats a mock line as code (`_SKIP`); labels in diagrams are not leak-checked (inside fences, as before).
- Raw HTML only renders if the front end does not sanitise `style` attributes; I did not run the front end.
- Entity and capability labels such as "Persistence model representing an actionable owner task." come from the brief and show up
  (cut at 40 characters) in diagrams.

## Needed from the other side
Nothing.
