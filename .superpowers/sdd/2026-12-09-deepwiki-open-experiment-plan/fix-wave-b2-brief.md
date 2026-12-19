# Fix wave B2 — leftovers of the re-review of wave B

Source: `rereview-b.md` in this directory, findings R-1 to R-6 (read each fully: file, line, evidence, smallest fix; probe scripts in `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/rereview-b/`). Fix exactly these six, each with a test that fails before the fix and passes after it. Do not weaken existing assertions, except the two named under R-5. Minor findings are not part of this wave.

Files you may edit: `fn_pages.py`, `fn_phrase.py`, `fn_usecases.py` in `api/services/wiki/understanding/`, and tests in `tests/backend/understanding/` (new file `test_und_fixwave_b2.py`; plus the two assertions named under R-5). Nothing else; `extract.py`, `brief.py`, `content.py` are read-only for you.

The image that runs this code uses Python 3.11: no nested quotes of the same kind inside an f-string, no backslash inside an f-string expression.

Decisions:
- R-1: a repaired free-text section is accepted only when, in addition to today's checks, every sentence of the repaired text carries a citation and no sentence is `_foreign`; otherwise the leaked tokens are replaced directly, as for the other sections.
- R-2: the state vocabulary is built the way `fn_rules` builds state machines: values of status-named fields plus the `from` / `to` values of transition facts. It no longer comes from the Brief's first enum field.
- R-3: the matcher accepts English inflection endings on a name: `s`, `es`, `d`, `ed`, `ing` (so `user` matches "users", `COMPLETE` matches "completed"), still on word boundaries and case-insensitive. A name whose lower-case form is in `COMMON = {"user", "new", "open", "done", "active", "any", "all", "none", "default", "system", "public"}` is matched only in its exact stored case (so the state `NEW` is found in "status NEW" but not in "a new task"). This applies to the slot check and to the `_foreign` check, which share the matcher.
- R-4: no change to the extraction prompt. Request types of an endpoint are the owners (class or type names) of validation targets whose names appear in the handler function's own source lines (take the lines from the snapshot by the handler fact's file and line range); their validations become the use case inputs, `validate_input` step and validation exceptions.
- R-5: `render_citations` produces exactly what the developer wiki produces: use `content._citation_link(path, start, end, ctx)` and keep the citation unchanged (`[path:a-b]()`) when it returns None. `test_render_citations` must assert equality with that helper's output, and the end-to-end evidence check in `test_und_engine_functional.py` is adjusted to the new form; these are the two existing assertions you may change.
- R-6: citations are never treated as leaks: the citation pattern is the first alternative of `_SKIP`. Test with a path that has bracket and parenthesis segments, such as `apps/web/src/app/(workspace)/tasks/[id]/page.tsx:3-5`.

Done when: `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` passes (243 passed before this wave) and the regression command in `plan-head.md` passes (49). Report to `fix-wave-b2-report.md` in this directory: per finding, file and function changed and the covering test.
