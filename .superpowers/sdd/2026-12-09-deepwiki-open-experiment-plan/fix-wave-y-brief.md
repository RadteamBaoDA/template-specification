# Fix wave Y — developer wiki engine v2: prompt cap and page checks

Read first: `implementer-rules.md`, `fix-wave-q-common.md` (same folder) and `fix-wave-y-diagnosis.md` (the diagnosis; it names files, functions and the proposed code for every item below). This brief only says which proposals are ruled IN and OUT.

Scope: only files under `deepwiki-open/api/services/wiki/understanding/` and tests under `deepwiki-open/tests/backend/understanding/` (new tests in `test_und_fixwave_y.py`). Do NOT touch `api/services/wiki/content.py`, `structure.py`, `prompts.py`, the functional path modules (`fn_*.py`, `reach.py`, `guards.py`, `ui_errors.py`, `actors.py`, `parsers.py`) — another worker edits those at the same time. No git commit/stash/checkout/reset. Never read `.env`.

## IN
- Y1-Y4 (diagnosis §1): `prompt_max` = 8000 inside `Settings.B`; page mode only when the REAL assembled page prompt is <= B; evidence assembled with the uncapped budget so section mode keeps its evidence; plan.B pages packed by real prompt size. The functional path and the extraction cache keys must not change (test it: cache key before == after for a fixture).
  - Test: with a fixture whose page prompt is over 8000 tokens, every prompt sent to the stub model is <= 8000 (count with the package's own token counter), for write.page / write.section / plan.B.
- Y5 dotted identifiers (diagnosis §2a): a dotted name with >= 3 segments in a code span must occur in the repository as written, or as adjacent segment pairs, or as a module path; else the unit is removed like other invented identifiers. Tests: `tasks.emit.task.created` (not in repo) removed; a real module path, a real `obj.attr.sub` and a file name kept.
- Y6 declared-only events (diagnosis §2b): producer facts with `fn is None` are marked in the writer's fact block as "declared only; no emit call found" and are left out of the Brief's external systems. Test on a fixture.
- Y7 exact duplicate sentences (diagnosis §3): drop exact repeats of a sentence of >= 8 words on one page; when one copy is in the Purpose section, the Purpose copy is the one removed. Test.
- Y8 meta patterns (diagnosis §3): add the escaped phrasings with the code-span guard (a sentence that carries a code span is kept). Tests: the 7 escaped phrasings removed; the 2 configuration sentences with code spans kept.

## OUT (do not build)
- Function-attribution check, conditional-vs-unconditional check, enable/disable direction check, "does not raise" check, near-duplicate matching, publish-claim output check.

## Done when
- From the clone root: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` passes (baseline 578; tests may be failing transiently in fn_* areas because of the other worker — report those separately, do not fix them).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` is empty.
- Offline replay on the 15 saved pages in `experiment-evidence/umwelt-os/slice3-design_pages/` (checks only, no model): report units removed per check and list any removal that looks like a true statement.

Report to `fix-wave-y-report.md` (same folder): status, files changed, tests added, numbers above, deviations, concerns. Return only: status, one-line test summary, concerns.
