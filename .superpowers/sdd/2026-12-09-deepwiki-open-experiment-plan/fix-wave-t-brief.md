# Wave T — mock screens on feature pages; diagrams instead of text

Read `fix-wave-q-common.md` (same folder) first; its rules apply; you are the only worker on the functional
files now. Your files: `fn_pages.py`, new modules `fn_mock.py` (mock screens) and `fn_diagrams.py` (diagrams),
`parsers.py` (control sniffer only), `fn_usecases.py` only if a field the pages need is missing from the model.
Not yours: `validate.py`, `writer.py`, `generated.py`, `context.py`, `engine_v2.py`, `extract.py`, `run.py`.
Tests: `tests/backend/understanding/test_und_fixwave_t.py`. Report: `fix-wave-t-report.md` (same folder).
Read `fix-wave-s-report.md`, `fix-wave-q1-report.md` first (the page code you build on).

Owner's request: add mock screens to the feature pages, and replace text by diagrams where a diagram says the
same thing; the pages have too much text. Everything in this wave is built by code from the model: no new model
call, no model-written diagram. Repository text placed in HTML or Mermaid is escaped (HTML: `html.escape`;
Mermaid: the existing `_mm`-style cleaning — no quotes, colons, brackets, line breaks; at most 40 characters per
label, cut with `…`).

The front end renders Markdown with raw HTML allowed (rehype-raw) and Mermaid 11 in ```mermaid fences.

## T1 — mock screen (new `fn_mock.py`)

`render_mock(screen, u, language) -> str | None`: a low-fidelity wireframe of one screen as an HTML fragment
(one `<div>` tree with inline `style` attributes only — no `<style>`, no `<script>`, no classes, no images, no
event attributes), built from the screen's facts in source line order:

- frame: bordered box, max-width 560px, system font, neutral greys that read on light and dark backgrounds
  (use `border:1px solid #8884; background:#8881; color:inherit`); a title bar with the screen label
  (FA-LBL-07 order: title text, route, component name) and, right-aligned and small, the route when known;
- texts with role title/heading/hint/label that belong to the screen (not messages): headings as bold lines,
  hints as small muted lines (at most 6);
- fields (`ui.field`): one row each — label (catalogue text through `text_for_key`, else the field's words),
  a `*` when a required validation exists for its bound input, and a disabled control drawn by its `control`:
  text -> `<input disabled>`, textarea -> `<textarea disabled rows=2>`, select/dropdown ->
  `<select disabled><option>…</option></select>`, checkbox/switch -> `<input type=checkbox disabled>`,
  date/datetime -> `<input disabled placeholder="yyyy-mm-dd">`, number -> `<input disabled placeholder="0">`,
  unknown -> text input. Under a field, in small muted text, its first two rule statements when the rules are
  worded and short (<= 90 characters), e.g. "between 1 and 500 characters";
- actions (`ui.action` with a label): a button row at the bottom, disabled `<button>` each, primary look for the
  action that is the trigger of a command use case (submit), at most 6, the rest as "+N more";
  under a button whose action has a `ui.enable_condition`, nothing in the mock (the condition goes to the table
  below);
- when the screen is a list (no fields, has actions and a read use case): a 3-row placeholder table with column
  headers from its `ui.text` of role column/header when present, else two grey bars per row;
- messages are not drawn.

Return `None` when the screen has neither a field nor a labelled action nor a heading (nothing to draw).
Below the mock, by code: a compact table `Element | Type | Rule or condition | Use case` listing fields
(rule ids), actions (use case id with link, enable condition as code), so the mock stays clean. Evidence: one
citation run under the mock (the screen's file) — the mock itself carries no links.

Control sniffer (`parsers.py`, plain code, only fills a missing/"text" control): for a `ui.field` named `n` in a
TSX/JSX/HTML/Vue file, look at the element that carries `name="n"` / `id="n"` / `{...register('n')}` /
`value={n}` within the field's lines ±3: `<textarea` -> textarea, `<select`/`<Select` -> select,
`type="checkbox"`/`<Checkbox`/`<Switch` -> checkbox, `type="date"`/`"datetime-local"`/`<DatePicker` -> date,
`type="number"` -> number, `type="password"` -> password (drawn as `<input disabled placeholder="••••••">`).

Feature page: new section `## Screens` shows, per screen of the capability (at most 4 mocks per feature, screens
with the most fields+actions first; the others stay in the existing table): `### <screen label>`, the mock, the
element table. When the wiki has a separate page per screen in a later product this moves there; here it lives
on the feature page.

Unit tests: a screen with 3 fields (one required, one textarea) and 2 actions renders the expected controls,
escapes `<script>` in a label, contains no `<script`/`on*=` attribute/`javascript:`; a screen with nothing
returns None; determinism.

## T2 — diagrams (new `fn_diagrams.py`), all Mermaid, all by code

1. **Use case flow** (use case page and use case sections): `sequenceDiagram` from the steps, replacing nothing
   in the model but shown right after the Summary, before Main Flow:
   participants in this order when used: the actor, the screen ("UI: <screen label>"), "System", one participant
   per written/read entity store grouped as "Data: <entity label>" (at most 3; the rest merged as "Data"),
   external systems of notify/call steps. Messages: trigger (actor ->> UI), request (UI ->> System, label =
   title), `validate_input`/`check` as a self-message on System ("validates the request", "checks <subject>",
   at most 3), read/write as System ->> Data ("reads"/"creates"/"updates"/"deletes"), conditional writes inside
   `opt may update <entity>`, transition as a note over Data ("status: a -> b" or "status set from request"),
   result as System -->> UI and UI -->> actor with the success message when there is one. Exceptions: one `alt`
   … `else` is too heavy — instead a single `break` block per exception for at most 4 exceptions
   ("break <short condition>" with System -->> UI: "<message or status>"), and a final note "N more exceptions:
   see table" when there are more. Labels cleaned and cut. A use case with fewer than 2 steps gets no diagram.
2. **Exceptions as a table** (less text): the Alternative and Exception Flows section becomes a table
   `# | When | Result | Shown to the user | Rule` (one row per exception; "When" = the worded clause, "Result" =
   message verbatim or status/code, "Shown to the user" = UI text when known, else empty); the per-exception
   paragraphs are removed. Branch-qualified exceptions carry "(only when …)" in the When cell.
3. **Feature map** (feature page, at the top after "What It Is For"): `flowchart LR` — actors (rounded) ->
   use cases (boxes, label = title, click-less) -> entities (cylinders `[(…)]`), edges actor->use case and use
   case->entity labelled C/R/U/D from its effects (writes solid, reads dotted `-.->`). At most 12 use cases
   (command use cases first, then queries merged as one node "View / search …" per screen); more -> a note line.
   With this map, the "Who Uses It" bullet list shrinks to one line per actor without repeating use cases, and
   the Use Cases table keeps only `Id | Use case | Trigger | Page`.
4. **Screen navigation** (feature page, under Screens, only when the capability has >= 2 screens with
   `ui.navigation` facts between them or to/from others): `flowchart LR` of screens with navigation edges
   labelled by the action text when known.
5. **Data model** (feature page section "Data", replacing the prose list): `erDiagram` of the capability's
   entities with up to 8 attributes each (name + type, status field marked) and relations from entity facts
   (foreign keys / references found in fields: `<x>_id` naming an entity -> relation "}o--||"); no relation
   known -> entities only. Skip when the capability has no entity.
6. **System overview** (fn-overview): `flowchart TB` context map — actors on top, capabilities in a subgraph
   "System" (label = capability name), external systems below; edges actor -> capability (from capability
   actors), capability -> external system (from contracts in its reach). At most 25 capabilities. The long
   per-capability paragraphs on that page shrink to a table `Capability | What it does (first sentence) | Use
   cases | Page`.
7. **Rules page**: unchanged tables, but the page opens with a `pie`-free summary table only (no diagram).
   Test Scenarios: unchanged.

Every diagram goes through one function that guarantees valid Mermaid: ids are generated (`a1`, `u3`, `e2`),
labels are quoted and cleaned, an empty diagram is not emitted. A diagram is preceded by no heading of its own
unless stated above, and followed by one evidence line (citation run, limit 2) where the surrounding section had
citations before.

Unit tests per diagram: expected participants/nodes/edges for a small model; labels with quotes, colons,
brackets and newlines are cleaned; determinism; empty inputs give no diagram. Add one test that feeds every
generated Mermaid block of the fixture app's functional pages through the package's existing Mermaid light check
(`validate.py` has one — import it, do not edit it).

## T3 — less text (fn_pages.py)

- Use case page order: Summary (table: Id, Goal, Actor, Trigger, Confidence) · Flow diagram · Preconditions (list)
  · Main Flow (numbered, as today) · Alternative and Exception Flows (table, T2.2) · Postconditions (list) ·
  Business Rules (ids with links, one line) · Test Scenarios (link) · Traceability.
- Feature page order: What It Is For (one paragraph) · Feature map · Who Uses It (short) · Use Cases (table) ·
  Screens (mocks, element tables, navigation diagram) · Data (ER diagram) · Rules (link + count per class) ·
  Open Questions · Traceability.
- No sentence that only repeats a table or a diagram next to it (the per-use-case paragraphs on the feature page
  go; goal sentences stay in the Use Cases table as a column only when short: <= 100 characters).
- The existing validation of functional pages (every body block has evidence; code leak check; citation limits)
  must still pass: diagrams, mocks and tables count as code-built blocks — see how `lifecycle_page` diagrams and
  tables are exempted or cited today and do the same; if the page validator in `engine_functional.py` counts
  blocks, treat an HTML mock block and a mermaid block as one block each that needs the evidence line after it.

## Acceptance (offline, stub model, slice `tasks,goals,auth,account,en-us`)

Write the rendered Markdown of these pages into the report folder as files
(`wave-t-samples/<page-key>.md` next to the report): the tasks feature page, the goals feature page, the auth
feature page, Create task, Update task (form), Delete task, the overview. In the report: per page the number of
words before/after (text outside tables, code and diagrams), the number of diagrams and mocks, and which screens
got a mock with their fields/actions; any screen where the mock is wrong against the source file (check
`apps/web/src/modules/tasks/task-form.tsx` and the goals form by hand) and why.

Order if you run short: T1, T2.1, T2.2, T2.3, T3, T2.5, T2.6, T2.4.
