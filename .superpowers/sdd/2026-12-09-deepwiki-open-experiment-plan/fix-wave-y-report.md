# Fix wave Y report

Status: DONE_WITH_CONCERNS (second worker; first worker was interrupted).

Tests: `pytest tests/backend/understanding services routers schemas` -> 586 passed (baseline 578; +8 new in `test_und_fixwave_y.py`). `git diff --stat HEAD` on content.py / structure.py / prompts.py is empty.

## State found and what was finished
The interrupted worker had implemented Y1-Y8 in code (llm.py room/B/prompt_max, writer.py page-mode check + `_cut`, context.py room(), planner.py greedy pass B with candidate trim, page_checks.py dotted rule + META2 + drop_duplicate_sentences, model.declared_only, context._row marker, brief._external skip, validate._clean call) but left the package unimportable and without tests:
- writer.py `_cut`: a broken string literal (SyntaxError) -> fixed.
- page_checks.py imported `writer.PURPOSE` (circular import: writer -> generated -> page_checks) -> local constant `PURPOSE`.
- Y7 bug: with no Purpose copy, `victims` was empty (two body copies were never dropped) -> now: Purpose copies go only when a body copy also exists, else the later copies go.
- Old pins updated (behaviour changed by Y1): `test_und_llm.test_budgets` (B = 8000, `room` = 21491 / 10649; with_budget 6000), `test_und_fixwave_q2.test_e2...` (summarizer B == 8000).

## Per item (all proven by tests in test_und_fixwave_y.py)
- Y1 `Settings.prompt_max=8000`, `room()`, `B()` (llm.py). Test: B == 8000 for writer/planner/summarizer, room unchanged; extraction chunk limit expression (cache key input, `extract.py:404`) is 3000 with and without the cap, extract.py untouched. Functional path (rollup/fn_phrase) unchanged.
- Y2 page mode only if `tok(prompt) <= B` (writer.py:309); `assemble` uses `room()` (context.py:112). Test: fixture with ~18K tokens of bodies -> section mode, every write.section / write.purpose prompt <= 8000, no write.page.
- Y3 `_cut` counts +1 per item and continues past oversized items.
- Y4 plan.B packed by real prompt size, tail-trim of an oversized block (planner.py). Test: 6 components x 30 files with long purposes -> >= 2 plan.B calls, all <= 8000.
- Y5 dotted names >= 3 segments (page_checks `_known`): literal / adjacent pairs / module path. Test: `tasks.emit.task.created` removed; real module path, `request.app.state.settings`, `admission.py` kept.
- Y6 `Understanding.declared_only`, block-2 row marker "declared only; no emit call found", brief external systems skip. Test on fixture (only the real producer remains in external_systems).
- Y7 `drop_duplicate_sentences` called in `validate._clean`. Tests: Purpose copy removed when a body copy exists; body-only duplicates keep first; short (<8 words) repeats kept.
- Y8 `_META_SENT2` with code-span guard. Test: 8 escaped phrasings removed; 2 config sentences with code spans, "user-provided text", "in the context of a request" kept.

## Offline replay on the 15 saved pages (checks only; script in scratchpad `replay_y.py`)
Repo snapshot from `~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`, minimal Understanding (no components/functions).
- meta (Y8): 6 lines hit: architecture:35 (section-of-this-page sentence), apps-web-goals "emits no events in the provided text", modules-goals:46, key_flows:38, overview:22 and :114 lead-in. The first and the "emits no events" / overview:114 ones are the hedged-but-informative kind the diagnosis already predicted (3 expected).
- duplicates (Y7): 3 sentences, all architecture.md (matches diagnosis: 3/3 true duplicates).
- identifiers: 4 lines hit on component--apps-web-modules-account/tasks and modules-tasks (x2); modules-tasks:88 is the intended `tasks.emit.task.created` sentence. The other three are almost certainly artefacts of the minimal Understanding used in replay (names like `apps/web/modules/account` come from component keys that replay lacks); not confirmed.

## Concerns
- The identifier replay is not faithful (no real Understanding saved in evidence); the 3 non-`tasks.emit` hits need a real run to confirm they are not true removals.
- Y6 `declared_only` matches facts with the same `id`; consumers are not treated as declarations.
- Other-worker (fn_*) areas: no failures seen in the final run.
