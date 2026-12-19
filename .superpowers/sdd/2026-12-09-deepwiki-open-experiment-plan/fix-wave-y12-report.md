# Fix wave Y12 report

Status: DONE_WITH_CONCERNS. Tests: new file 24 passed; full suite 1138 passed (baseline 1114 + 24), 0 failed.
Gates: engine v1 diff (`content.py`, `structure.py`, `prompts.py`) is empty; the six user files were not touched by me; all changed files have 0 CR bytes.

Replay harness: `scratchpad/y12/replay12.py` (the Y11 harness pointed at `slice11-design_run_report.json` `pre_check_pages`, whole_repo False). Outputs `replay12_base.json` (before), `replay12_final.json` (after), `cmp.py` diffs them.
Removal entries: before 82, after 75. Fires after: label 5, meta 26, duplicate 4, identifier 4, sources-merge 32, verb 1, guard 1, count 1, stored 1.

## Per item

### 1. Component display path keeps `src`
- `files.py`: new `component_dir(files, key)` (longest common directory of the member files; the key when none). `component_of` and the id are unchanged.
- `frame.py:build_frame`: component slot `title` = `component_dir(...)` (page tag in the writer prompt, index link labels, navigation). `key` and `scope` stay the component id, so the slug is `component--apps-web-modules-goals` as before.
- `generated.py:component_diagram`: node label = `component_dir(...)`.
- `context.py:assemble` block 3: `<summary of="{key}" dir="{real dir}" ...>`, the `dir` attribute only when it differs from the key.
- `page_checks.py`: `_entity` resolves a diagram label equal to a component's real directory to that component (edge checks keep working); `check_identifiers` treats the real directory (and its last segment) as a known name, so the writer's new path is not removed as invented.
- `evaluate.py` (not in the brief's file list; consumer of the diagram label): G1 `components_covered` also accepts the real-directory label. Without it `test_eval_fixture_with_fake` fell to 0.875.
- Existing test changed: `test_und_fixwave_r.py::test_r1_generated_component_diagram_has_the_web_import_edge` read labels `web/goals`, `web/tasks`, `web/account`; its fixture components have files under `src/modules/...`, so the label is now `src/modules/goals` etc. Only the three expected label strings changed; the edge assertions are untouched.
- Tests: `test_1_*` (5): id/slug unchanged, display path, fallback, title + diagram + writer context, no `dir` attribute when equal, identifier check and `_entity`.
- Replay: the replay reuses pre-check text written by the old run, so the old component titles and diagram inside those pages cannot change (the string `apps/web/modules` is still in 6 replayed pages for that reason). Effect shows only on a live run. Not changed: the rollup prompt (`rollup.py`, `<component key=...>`) and the repo summary still carry the id; a live run will show whether the summaries repeat `apps/web/modules`.

### 2. Widened W rules
- `_NOT_STORED` (`check_stored_claims`): adds "derived/computed/calculated ... rather than / instead of (being) entered / set / typed / keyed / stored / persisted".
- `_SILENT_CLAIM` (`check_guard_exits`): adds "does/do/did not raise (an) error/exception", "simply stops", "plain return" (backticks allowed). Firing condition unchanged (guarded block calls before its return, or paragraph fallback).
- Tests `test_2a_*` (3), `test_2b_*` (3), including non-guard function and no-call guard must-not-fire.
- Replay: both audit sites now removed and nothing else: key_flows "Goal progress is calculated from milestones rather than entered by hand." (stored, right) and account "In both cases the function exits with a plain `return` and does not raise an error, so the reload action simply stops." (guard, right).

### 3. Sources line never moves up
- Root cause was `page_checks._realign_run` (Y8-7a): a Sources line moved to an earlier paragraph that names its functions, then `merge_sources` folded it into the line there. Fix: a line is never moved to a paragraph before its natural one (`p < prev` skipped). Moving down (Y8-7a test) is unchanged; `merge_sources` is unchanged.
- Tests `test_3_*` (3): stays after own paragraph, duplicate-cite lines under different paragraphs are not merged, down-move kept.
- Replay: overview `deletion_routes.py:84-133` now stays under its own paragraph (before: merged up into the first paragraph); architecture `tasks/public.py:569-665` and account `google-link.tsx:53-97` each stay under their paragraph. 4 sources-merge entries fewer. I keep both lines when the same cite sits under two paragraphs (dropping the later one would recreate the audit's "no Sources after :211").

### 4. Precision
- a. `page_checks.py`: `_subject_led`, `_chain_led`, `_opener_led` replace the raw `_PRONOUN_LED`/`_OPENER` tests in `_dangling_after`, `_map_sentences`, `strip_meta` and the duplicate chain. "This component/module/package/page/library/service/app/application/project/repository" never chains; "Its" does not chain on a one-subject page. One-subject is a `ContextVar` (`ONE_SUBJECT`) set by `validate._clean` (component page with one scope key); `_clean` now wraps `_clean_page` (old body) with set/reset. Ponytail: a ContextVar instead of threading a parameter through ten check signatures.
- b. `check_identifiers`: a span with regex syntax (`_REGEX_SPAN`: backslash, `^ $ | + ?`, `{n}`, a class with a range) inside a table row is skipped. Unknown paths in table cells and regex in prose are still removed.
- Tests `test_4a_*` (4), `test_4b_*` (2).
- Replay: #35 "This component exposes its own HTTP interface under `/api/v1/auth`.", #62 "Its only outbound interface ..." and #72 the `TaskFields` / `dueAt` row are all kept. Removals before/after: 3 false removals, 0 new false ones (`cmp.py a3 final` shows no removals only in the new run; every removal that disappeared across the wave is one of the audit's right removals turned into a keep? No: the only removals that went are #35, #62, #72 and its Sources line `api.ts:13-79`, which belonged to #61/#62's paragraph, see concern 3).

### 5. Repair-pass cites
- Cause: `strip_sources_prose` treats `[path:a-b](path:a-b)` as prose (only `[x]()` is a cite), logs it as `sources` and drops the line. Fix: with `snap`, `[X](X)` where the path of X is a snapshot file becomes `[X]()` (`_SELF_LINK`, `_own_link`); `validate._clean` passes `snap`. Outside the snapshot it is still prose.
- Configuration #87/#88: a bare `Sources:` followed by list items that are only cites (`- [core/auth/service.py:1-32]()`) now becomes one `Sources: ...` line (`strip_raw_labels`, `_CITE_ITEM`); a bare label with nothing under it is still removed (Y11 4b).
- Tests `test_5_*` (4).
- Replay: not reproducible; `pre_check_pages` is the writer text, the repair output exists only in the live run. Verified on the audit's exact shape with unit tests.

## Concerns
1. Item 1 effect needs a live run (replay input holds the old titles and diagram).
2. `evaluate.py` and one existing test assertion (three expected label strings) were changed, both because the diagram label now shows the real directory.
3. In the replay, the Sources line `apps/web/src/modules/goals/api.ts:13-79` that used to go with the removed meta paragraph (#61) now also went in the old run only; with #62 kept it stays with its paragraph. Harmless.
4. `ONE_SUBJECT` makes "Its ..." on component pages exempt from the orphan chain also for the Y10-5 case "Its default is not shown." after a removed sentence on a component page; such sentences are still caught by the meta rules when they are meta.
