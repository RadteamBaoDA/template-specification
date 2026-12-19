# Fix wave Y11 — developer wiki, precision of the older checks (last developer wave)

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice10.md. It lists removals #4, #5, #6, #17, #38, #60 and #81, the broken text, and the W causes. Replay on slice10-design_run_report.json `pre_check_pages`. The source repo is read-only: C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Files you may change: engine v2 only (engine_v2, writer, page_checks, validate, brief, context, model, llm) and tests/backend/understanding/test_und_fixwave_y11.py. Functional files are frozen.

Target: 0 false removals in the replay, with no W added. Every item gets a must-not-fire test taken from the audit's false removals.

## Items, precision first

1. Identifier check (false removals #4, #5, #81, #38).
   - a. Skip dotted `Component.prop` names (an upper-case first segment followed by a lower-case member) and glob or wildcard names such as `_LOGIN_*`. Never remove a unit because of these.
   - b. D-41: an identifier whose defining module lies outside the indexed directories (the import path or module prefix points to a directory the run did not include) is unknown, not invented. Keep the unit. This applies only on a partial run. On a whole-repo run, keep the current behaviour.
2. call_pair check (false removals #6, #17, #60). Fire only when both X and Y are functions defined in the indexed snapshot. If either one is not defined there, keep the sentence. Re-check the three cases. Two true facts must come back: `fetchTasksByIds` (api.ts:36-55) and the `get_entity_refs(for_write=True)` delegation (tasks/public.py:340-365).
3. Dangling chain. Run the dangling-opener and pronoun rule after identifier and call_pair removals too, not only after meta removals.
4. Citations and labels.
   - a. When the `sources` and `tidy` checks find a citation line of resolved whole-file citations without the "Sources:" label, add the label. Do not remove the line. This fixes the 8 dropped whole-file citations and the two Purpose sections left without Sources.
   - b. An empty "Sources:" label (no citations after it) is removed.
   - c. Raw prose labels `[C1]`…`[E5]` are deleted from prose, never replaced by names. Delete the glued names on overview ("goalstasksproposal reviewsign-inaccount deletion") by fixing the replacement so it no longer runs.
   - d. Raw labels never get into a merged Sources line (`[C3]()`, `[E5]()`).
   - e. A merged Sources line stays right after the paragraph it belongs to (4 lines landed after a later paragraph).
5. Meta patterns: add "supplied context", "described in the component text", "This section …" (as a sentence opener about the section itself) and "not described further here". Apply them at clause level.
6. Two small W rules:
   - a. "silent / without an error / nothing is surfaced" about a guard is removed when the guarded block makes any call before its `return` (account:119, preferences-dialog.tsx:642, :665).
   - b. The `stored` check also covers the forms "derived / computed … not entered / not set by hand" (key_flows:130, `manual_progress`).

Out of scope:
- "handlers delegate to services";
- the raise-count claim;
- prose module names;
- the "runs" verb in call_pair;
- `_google_link_branch`.

Record each one as a remaining W.

## Replay and gates

Replay on slice10 `pre_check_pages`. Report:
- removals before and after;
- each of the 7 false removals: kept yes/no;
- every new fire with its audit class.

Gates:
- the full suite (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`) is green, from a baseline of 1079;
- the v1 diff is empty.
