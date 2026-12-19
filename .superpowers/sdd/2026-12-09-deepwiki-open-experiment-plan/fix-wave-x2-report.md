# Fix wave X2 report

Status: DONE_WITH_CONCERNS. Command `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> 729 passed (baseline 640). `git diff --stat HEAD` on content.py / structure.py / prompts.py is empty; `grep -c "no_html(_replacement" fn_pages.py` = 1; no CR or control characters in the sources and tests I touched. New tests: `tests/backend/understanding/test_und_fixwave_x2.py` (40 tests).

## Files
New: `origins.py` (dominance from-state), `test_und_fixwave_x2.py`.
Changed: `reach.py`, `catches.py`, `fn_usecases.py`, `fn_phrase.py`, `fn_pages.py`, `fn_rules.py`, `fn_mock.py`, `ui_errors.py`, `parsers.py`, `understand.py`, `engine_functional.py`, `test_und_fn_rules.py` (one assertion: the old `ANY --> CLOSED` edge is now absent by design, item 5).

## Items
| # | Item | State |
|---|------|-------|
| 9 | status of validator rows | done (`Catches.validation_status`, `UCException.validator`, dash for unknown, `Reach.input_closure`) |
| 10 | validators of response/internal types -> table C | done (UC-GOA-04/05 E1 -> C1) |
| 11 | stored origin over loaded rows | done (`reach._paired`, `_restricts`); UC-GOA-04 gets C |
| 12 | D-29 action under its exception row | done (`UCException.after`, `exc_then`, status condition honoured) |
| 13 | swallow with a visible redirect | done (UC-ACC-03: one row "Redirect to <loc>") |
| 1 | conditional write wording | done (`write` / `write_may` with fields and gate; template only) |
| 2 | D-1, D-37 | done |
| 3 | E: UI text bound to the right client function | done (`ui_errors._error_source`, preferred path) |
| 4 | F: class of a row through tuple target / return annotation | done (`parsers._return_class`) |
| 5 | G: from-state by dominance | done (`origins.py`; LIVE replay: `queued/failed -> running`, `running -> succeeded` through the one caller hop, `phase -> complete` has no origin; no `ANY` edge anywhere (7 before, 0 after); page prose is template-only; "The order of these states is not determined from the code." under the diagram when no transition has an origin; states with no edge are still drawn) |
| 6 | H h1 / h2 / h3 | done. h1: a `ui` validation fact in the screen's own file attaches to its field; a catalogue-key message is resolved (`_resolved`), so "Confirm new password" shows BR-GEN-02. h2: `disabled=`/`readOnly=`/`aria-disabled=` stored as `disabled_when`, printed "Disabled when `<expr>`" (3 cells on the slice). h3: "Field Limits" table after the mocks (Field, Limit, Rule), at most 20 rows, rest linked to the rules page (4 tables on the slice) |
| 7 | N | done: goal fallback skips `check`/`validate_input` steps and raw constants (falls back to the title); `llm_part` keeps a bullet on its own line; `goal_reason` per use case in the run report (`goal_reasons`); `x is None` / `not x` check without a message -> "The system verifies that <x> exists."; UPPER_CASE message constants resolved by `ast` (`parsers.resolve_message_constants`; "Password is incorrect" now appears instead of the constant name); field names in steps were already worded (`ident_words`), kept |
| 8 | M-a / M-b | M-a: `parsers.sniff_navigation` (`<Link href|to>`, `<a href>`, `router.push|replace`, `navigate`, `redirect`; string or template literal; `${x}` -> `{x}`; `/api/` and `download` skipped); `fn_usecases.nav_target` gives an external node `ext:<path>` when no `ui.route` names the path (a route without component is still dropped); `nav_edges` also uses the file's own screen as source. M-b: control suffix rules (`*Password*`, `*Textarea`, `*NumberInput`, `*DatePicker`) and one-hop wrapper resolution (the one local component of that name; its root element decides) |

## Replay (cached extraction, stub model; `pages_x2_0` vs `pages_x2_3`)
- Navigation: 0 -> 3 `ui.navigation` facts (`/privacy`, `/onboarding`, `/knowledge/memory`); all three leave screens that belong to no feature of the slice, so 0 navigation diagrams are drawn (the rule "an edge must touch a feature screen" is kept). Unit-tested external node.
- Controls on the slice facts: input 8, select 6, text 5, radio 4, password 4, date 3, checkbox 2, number 1 (after). In the mock tables, text 7 -> 7, password 4 -> 4, select 5 -> 4, checkbox 2 -> 1 (the Task feature moved, see concern 1).
- Mocks 9 -> 7, mermaid blocks 45 -> 45, "Field Limits" tables 0 -> 4, "Disabled when" cells 0 -> 3, ANY edges 7 -> 0.
- Not replayable here: the audit items by number (1, 5, 7, 10, 37, 48, R1, R2, L2, L3, L5, L6, L7) are mapped through the diagnosis. FIXED: L5 (no `ANY --> complete`), L6 (`queued, failed -> running`), L7 (`running -> succeeded`, no "from any state"), L2 and L3 sentences (template-only prose; the phase order is NOT determined, stated once), h1, h2, h3, R1/R2 (UI texts bound to the client function), 10 (UC-GOA-04/05 C rows), 37 (actor labels), 1 and 5 by tests. NOT: the phase order itself (L3) is only listed as states without edges, as the brief rules; the "verifies that ... exists" wording does not fire on the slice (the guards there are compound conditions).

## Deviations (author's call)
- One-hop caller extension joins the callers with a union, not an intersection (sound when callers differ; same result for one caller).
- `_field_universe`: when the field has no enumeration, the universe for `!=` / `not in` is the set of states the code names (transitions and the column default).
- Heading is "Field Limits" (Title Case like the other headings).
- Item 7 "humanise raw field names" needed no code: step slots already used `ident_words`; the h3 table also words a bare field name.

## Concerns
1. The replay is not strictly comparable with `pages_x2_0`: the cached brief missed (another worker changed `llm.py` or `understand.py` in the same period), so the stub fallback grouped the capabilities differently (the Task feature merged into Goal, a GoogleIdentity feature appeared). Counts of mocks and controls moved for that reason, not because of this wave.
2. `test_und_fixwave_y4.py` and `test_und_fixwave_y5.py` had transient failures while the other worker edited; at the last run all 729 passed.
3. `sniff_navigation` also reads `redirect("/x")` in server-side TS code (`.ts`), which may add an edge from a non-screen file; it is dropped unless it has a source screen.
4. "Limit" text uses the layer values as given (a range or list is printed as `a and b`).
