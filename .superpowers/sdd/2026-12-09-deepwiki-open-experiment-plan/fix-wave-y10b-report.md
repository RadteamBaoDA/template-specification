# Fix wave Y10b report

Brief: `fix-wave-y10b-brief.md`. Rules: `implementer-rules.md`. Prior wave: `fix-wave-y10-report.md`.
Status: DONE_WITH_CONCERNS (see Concerns).

## Files touched

Engine v2 only (`deepwiki-open/api/services/wiki/understanding/`):
- `page_checks.py`: `check_unused_paths` and `check_way_claims` take `whole_repo` (keyword, default True). `strip_meta` hands the citations of an orphaned Sources line to the paragraph before it (new helper `_adopt_cites`).
- `context.py`: `_hints` takes `whole_repo` (gates "used only by tests" and "no callers found"); `assemble` takes `whole_repo` and passes it on.
- `validate.py`: `validate_page` and `_clean` take `whole_repo` and pass it to the two zero-caller checks.
- `engine_v2.py`: new `is_whole_repo(filters)`; `generate_v2` computes the flag from the request filters and passes it to `_write_content_page`, then to `assemble` and `validate_page`.

Tests: `deepwiki-open/tests/backend/understanding/test_und_fixwave_y10.py` (10 new tests appended, plus two imports at the top).

Not touched: `run.py` (the flag comes from `filters` inside `generate_v2`, so the plumbing needed no change), `content.py`, `structure.py`, `prompts.py`, and every functional file.

## Item 1: whole-repository flag (D-41)

- `is_whole_repo(filters)` is False when `included_dirs` or `included_files` is set; True otherwise.
- With the flag False: the zero-caller path rules (`check_unused_paths`, `check_way_claims`) do not fire; the writer hints "used only by tests" and "no callers found" are not given.
- Tests (Y10b-1, 7 tests): the partial-run way sentence is kept (page-level `_clean` too); whole-run with no caller still removes it; partial-run unused-path claim kept; partial-run hints absent; whole-run hints present (the Y8/Y9 tests still pass); flag values.

## Item 2: citations of an orphaned Sources line (strip_meta)

Rule as implemented in `_adopt_cites`: the nearest non-blank line before the removed paragraph decides.
- Sources line: the orphan's citations are merged into it (unique, in order).
- Prose line: the orphan's citations become a new Sources line directly after it.
- Heading, table, fence or quote, or nothing before it: the citations are dropped.

Tests (Y10b-2, 3 tests): merge case; attach case; no previous paragraph in the section (dropped).

## Replay on slice9 `pre_check_pages`

Harness: `scratchpad/y10/replay10b.py` (the Y10 harness, with `whole_repo` taken from its own filters, `included_dirs` tasks,goals,auth,account,en-us, so `whole_repo` = False). Output: `scratchpad/y10/replay10_after4.json` (scratchpad at `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/`).

- Removal entries: 89 (Y10 `after3`: 91). The two `way` removals are gone; the other 89 are unchanged, and no other page changed except the two pages below.
- getGoal sentence kept: YES. Architecture: "Goal reads go through `getGoal` in the web proposal review and through `list_deadlines_within`..." is in the final text.
- Citations, merge/attach case (goals page): `apps/web/src/modules/goals/api.ts:13-79` is kept (was lost in `after3`).
- Citations, drop case (key_flows): `core/auth/routes.py:355-414` is still lost. Its Sources line (`Sources: [core/auth/routes.py:355-414](), [core/auth/dependencies.py:132]()`) follows a removed paragraph under `## Purpose and Scope`; the heading is the only block above it, so the rule drops the whole line. `core/auth/dependencies.py:132` from the same line also disappears from that line, but it is still cited on the same page through `[core/auth/dependencies.py:132]()` in the final text (kept).

## Gates

- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`: 1060 passed, 0 failed (baseline 1050 + 10 new). Output: `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/y10b_suite.txt`.
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py`: empty.
- CRLF check: `page_checks.py`, `validate.py`, `context.py`, `engine_v2.py`, `test_und_fixwave_y10.py` all 0 CR bytes.

## Concerns

1. "Whole repository" is read as "no included dirs or files". A request whose `included_dirs` covers every source directory is treated as partial (conservative: the sentence is kept). `excluded_dirs` is not counted either, so a run that excludes a caller directory still counts as whole. Brief says "a filter that covers every source directory"; this does not check coverage. Decide if excluded dirs should count.
2. The orphan-citation rule is applied in `strip_meta` only. The same loss exists in `drop_duplicate_sentences` (the "a paragraph left with only its Sources line loses that line too" block) and in `_remove_units` through `_follow_cites` (identifier and call-pair removals). Not changed: outside the brief's named case; same fix shape if wanted.
3. key_flows `routes.py:355-414` remains dropped on the replay. The rule as written has no previous paragraph in that section. If the owner wants that citation kept, the rule needs a "previous section" fallback, which the brief does not give.
