# Fix wave G — UI labels from namespaced locale catalogs; capability grouping on versioned APIs

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. Files you may edit: `files.py`, `parsers.py`,
`labels.py`, `model.py`, `understand.py`, `brief.py`, and tests in `tests/backend/understanding/` (new file
`test_und_fixwave_g.py`). Another worker is editing `fn_pages.py` and its tests at the same time: do not touch
them; if a test about page text fails while you work, re-run it later before judging. Python 3.11 in the image: no
nested same-type quotes inside f-strings. `extract.py` and its prompt are frozen (a cache depends on them).

## Why (measured on the real repository)

The target repository keeps translations as `apps/web/locales/en-us/<namespace>.json` (44 files, 5,738 keys) and the
UI code says `const t = useTranslations('taskGoal'); … t('delete.task')`. The model extracts
`label_key: "delete.task"`. Today 0 of the 63 extracted label keys resolve to a text, because (a) the file pattern
wants the JSON directly under `locales/`, (b) the language is taken from the file name, (c) the catalog key lacks the
namespace. Measured with the rule below: 63 of 63 resolve (19 exact, 44 through the file's namespace). Without the
texts, use-case titles and triggers come from identifier words ("task goal delete goal").

## G1 — file classification (`files.py`)

`I18N_RE` also accepts one directory between the i18n directory and the file:
`(^|/)(i18n|locales?|lang|translations)/([^/]+/)?[^/]+\.json$` (the `.properties` alternative is unchanged).

## G2 — catalog facts (`parsers.py`, `parse_i18n`, JSON branch)

Let `parent` be the name of the file's directory and `stem` the file name without `.json`. When `parent` matches
`^[A-Za-z]{2,3}([-_][A-Za-z0-9]{2,4})?$` and is not one of `i18n, locale, locales, lang, translations`:
language = `parent`, namespace = `stem`, and each fact's `attrs["key"]` is `f"{stem}.{flat}"` with
`attrs["ns"] = stem`. Otherwise everything is as today. The fact's own `key` (`f"{f.path}:{flat}"`) is unchanged.

## G3 — language match (`labels.py`, `text_for_key`)

A catalog language matches the wanted language when their primary subtags are equal, case-insensitive (primary
subtag = text before the first `-` or `_`): `en-us` matches `en`. Use the same comparison for the default-locale
test (`"en"`). Order is unchanged: wiki language, then default locale, then any.

## G4 — namespaces used by a source file (`model.py`, `understand.py`)

`Understanding` gets a field `i18n_ns: dict[str, list[str]] = Field(default_factory=dict)`: file path -> namespaces
in order of first appearance, no duplicates. `understand()` fills it from the snapshot's source files (read how
`understand` iterates the snapshot; use the file text it already has) with
`re.compile(r"\b(?:useTranslations?|getTranslations)\(\s*['\"]([\w.-]+)['\"]")`, only for paths ending in
`.ts, .tsx, .js, .jsx, .vue, .svelte`. Files with no match get no entry. Fill it before `compute_labels` runs.

## G5 — key lookup (`labels.py`)

`text_for_key(u, key, language, path: str | None = None)`. Candidates are searched in this order; the first
non-empty set wins and then the language order of G3 picks inside it:
1. facts whose `attrs["key"] == key` (today's rule);
2. when `path` is given: for each namespace `ns` in `u.i18n_ns.get(path, [])`, in order, facts whose key is
   `f"{ns}.{key}"`;
3. facts whose key ends with `"." + key`, only when all of them share one key (one catalog key in several
   languages is one key).
`_text` gets a `path` parameter and passes it on; every caller passes the path of the fact it is labelling
(`f.path`). Search the package for other callers of `text_for_key` (`grep -rn text_for_key api/`) and pass the
fact's path wherever a fact is at hand; leave a caller without a fact as it is.

## G6 — route prefix on versioned APIs (`brief.py`, `_route_prefix`)

Today the group key is the first two path segments, so every endpoint under `/api/v1/…` falls in one capability.
New rule: let `k` be the number of leading segments that are `api`, `rest`, or match `v\d+` (case-insensitive);
return the first `max(2, k + 1)` segments. `/api/orders/{}` -> `/api/orders` (unchanged), `/api/v1/tasks/{}` ->
`/api/v1/tasks`, `/orders/{}/items` -> `/orders/{}` (unchanged). Read how the prefix becomes a capability name or
code further down in `brief.py`; if a name is derived from the prefix's last segment it now reads `tasks` instead
of `v1`, which is intended. Do not change that code.

## Tests (`tests/backend/understanding/test_und_fixwave_g.py`)

- `locales/en-us/taskGoal.json` and `i18n/en.json` are both classified i18n; `src/data/en-us/x.json` is not.
- `parse_i18n` on `apps/web/locales/en-us/taskGoal.json` with `{"delete": {"task": "Delete task"}}` gives one
  fact with `attrs == {"text": "Delete task", "lang": "en-us", "key": "taskGoal.delete.task", "ns": "taskGoal",
  "role": "label"}`; on `i18n/en.json` the attrs are as before (key `delete.task`, lang `en`, no `ns`).
- `text_for_key`: exact key wins; `path` with namespace `taskGoal` resolves `delete.task`; a second namespace
  file with the same leaf and no path given -> `None` (ambiguous suffix); a single suffix candidate resolves;
  catalog language `en-us` satisfies wiki language `en`; with `vi-vi` and `en-us` both present, wiki language
  `vi` gets the Vietnamese text and wiki language `fr` gets the English one.
- `understand` on a tiny snapshot (see how `test_und_understand.py` builds one with the fake model) with a `.tsx`
  file calling `useTranslations('taskGoal')` fills `u.i18n_ns` for that path; a `ui.action` fact with
  `label_key: "delete.task"` in that file gets the label text "Delete task" in `u.labels`.
- `_route_prefix` for the three paths of G6.

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — all pass (296 before
  you start, plus yours). `order_app.golden.json` must not change; if a golden test fails because of G6 or G1,
  stop and report the exact difference instead of editing the golden.
- `.venv/Scripts/python -m pytest tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py -q -p no:cacheprovider`

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-g-report.md`:
status, test summary lines, per item G1–G6 what changed (file:line), changed assertions, anything not verified.
Final message to the controller: status, the two test summary lines, concerns — under 15 lines.
