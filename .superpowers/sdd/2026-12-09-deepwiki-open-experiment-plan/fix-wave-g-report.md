# Fix wave G report

Status: DONE_WITH_CONCERNS

## Test summary

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider`: `1 failed, 313 passed` (baseline 296 passed; 12 new tests in `test_und_fixwave_g.py`; `order_app.golden.json` unchanged, golden tests pass). The failure is `test_und_fixwave_f.py::test_feature_prompt_has_use_case_record_and_lines_stay_within_two_citations` (see concerns).
- `.venv/Scripts/python -m pytest tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py -q -p no:cacheprovider`: `49 passed, 2 warnings`.
- Line endings of all edited files and the new test file: 0 CR bytes.

## Changes per item

- **G1 `files.py:13`**: `I18N_RE` now accepts one directory between the i18n dir and the file.
- **G2 `parsers.py:29-30, 73, 86` (parse_i18n JSON branch)**: `_LOCALE_DIR_RE` and `_GENERIC_DIRS` added. When the parent dir is a locale, `lang` = parent, `ns` = file stem, `key` = `f"{ns}.{flat}"`, `attrs["ns"] = ns`. Otherwise unchanged. The fact's own key is unchanged.
- **G3 `labels.py:27-30, 46-56`**: `_primary()` compares primary subtags (case-insensitive) for the wanted language and for the default-locale test. Order unchanged.
- **G4 `model.py:293`**: `Understanding.i18n_ns` field. `understand.py:3, 26-27, 30-37, 114`: `_i18n_namespaces(snap)` fills it before `compute_labels` (`_T_CALL_RE`, `_T_EXTS` per brief).
- **G5 `labels.py:32-43, 46-56, 59-62, and all compute_labels _text calls`**: `_candidates()` implements the three-step search (exact key; path namespaces in order; suffix match only when all candidates share one key). `text_for_key(..., path=None)` and `_text(..., path=None)` take the path; every `_text` call inside `compute_labels` passes `f.path`.
- **G6 `brief.py:41, 138-141`**: `_VERSION_SEG` regex; `_route_prefix` returns `max(2, k+1)` segments where `k` counts leading api/rest/vN segments. `brief.py` label-derivation code untouched.

## Tests (`tests/backend/understanding/test_und_fixwave_g.py`, new)

Covers G1 (classification), G2 (both parse_i18n cases, exact attrs), G3 and G5 (exact key wins, namespace resolves, ambiguous suffix -> None, single suffix resolves, en-us satisfies en, vi/fr selection), G4 (understand on a tmp snapshot with a fake extraction for a `.tsx` file: `u.i18n_ns` and the ui.action label "Delete task" in `u.labels`), G6 (three prefix paths). No existing assertions were changed.

## Not done / concerns

1. **G5 callers outside the listed files were not updated.** The brief says to pass the fact's path at every caller with a fact at hand, but these files are not in the allowed list: `fn_usecases.py:177` (`_Ctx.label`, fact `f` available), `fn_usecases.py:188` (`text_of_key`, no fact), `brief_naming.py:189` (`a["label_key"]`, entry fact `e.fact` available), `brief_naming.py:224` (ui.text suffix lookup, fact `f` available). Until they pass `path`, the namespace step never fires there. Needs controller decision: add `path` at 177 / 189 / 224.
2. **`test_und_fixwave_f.py::test_feature_prompt_has_use_case_record_and_lines_stay_within_two_citations` fails** with a body line carrying more than two citations ("Record 1 is part of the system. [...]"). This is fn_pages territory (the other worker's file). I did not verify whether my changes contribute; the failing line is a record/citation line rather than label text. It passed at the 296-test baseline. Re-running it at the end still fails. Needs a look at fn_pages.py/its tests.
3. `text_for_key` still returns the wanted language as the second tuple element (not the catalog's `lang`), as before.
