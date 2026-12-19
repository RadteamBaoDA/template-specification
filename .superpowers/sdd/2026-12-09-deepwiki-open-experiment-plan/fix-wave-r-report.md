# Fix wave R report: developer wiki (engine v2)

Status: **DONE_WITH_CONCERNS**. R1, R2 and R3 are implemented and tested. Offline acceptance removes the
invented diagram edges and the invented identifiers the audit names. Six of the ten audited WRONG statements
are claims (attribution, reversed gating, a computed value) that no validation rule can see; they remain.
Details and deviations below.

Clone: `d:/Project/AIProject/template-specification/deepwiki-open` (the `understanding/` package and its tests
are untracked in this clone, so `git diff` shows nothing for them). No commit, stash, checkout or reset was run.
The three wiki files (`content.py`, `structure.py`, `prompts.py`) are untouched: `git diff --stat HEAD` prints nothing.

## Test summary

- `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_fixwave_r.py -q -p no:cacheprovider`
  -> `15 passed, 1 warning`
- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider`
  -> `461 passed, 72 warnings` (438 at the start of the wave; 15 are mine; the other 8 were added to the same
  directory by other workers while I worked)
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`
  -> `79 passed, 2 warnings`
- Line endings of all new and edited files: 0 CR bytes.

## What changed (file:line)

New module `api/services/wiki/understanding/page_checks.py` (pure code):
- `apply_edits` (l.35): shared edit helper; `validate.remove_bad` now calls it (validate.py:192).
- `import_pairs` (l.68) and `_imports` (l.47): file-to-file import pairs and imported names, resolved with the
  existing `parse_imports` / `resolve_module`, cached per snapshot object.
- `resolved_calls` (l.87): exact calls; inferred calls only when the callee is in the caller's own file or an
  imported file; HTTP link edges when `links=True`.
- R1 `check_diagrams` (l.181), `_backed` (l.128), `_entity` (l.109), `_reaches` (l.160): drops a drawn edge
  between two known things when nothing backs it; a graph block with no edge left becomes `DIAGRAM_REMOVED_NOTE`.
- R2 `check_identifiers` (l.303), `_known` (l.282), `_unit` (l.240), `_token` (l.270): removes the sentence,
  table row or list item of each code span that is not in the repository; fenced code is blanked before the scan.
- R3 `strip_meta` (l.406), `_cut_lines` (l.391), `_cut_line` (l.369), `_cut_ends` (l.350): meta-text lines and
  sentences, and cut section ends.

`validate.py`:
- `Validation` gains `diagram_edges_removed`, `unknown_identifiers_removed`, `meta_lines_removed` (l.63-65).
- `_clean` (l.318) runs R3, then citations (unchanged), R2, R1, links, fact markers; counts go into `acc`.
  Signature keeps `u` and `acc` optional, so the existing `_clean` call in test_und_fixwave_a still works.
- `validate_page` (l.390) takes `u: Understanding | None = None`; without `u`, R1 and R2 are skipped.

`generated.py`:
- `_component_counts` (l.28) replaces `component_edges` for the component diagram: import pairs between
  components, plus resolved calls (exact, or inferred into own/imported file). The goals -> tasks web import
  (`apps/web/src/modules/goals/types.ts` imports `@/modules/tasks`) now produces edge `c2 -->|1| c3`.

`engine_v2.py`:
- `_Out.removed` (l.45); `validate_page(..., u=u)` (l.101); report keys `removed` (totals) and `removed_pages`.

Tests:
- `tests/backend/understanding/test_und_fixwave_r.py` (new, 15 tests): R1 import/exact/inferred/reach/note/no-u,
  generated web edge, R2 invented sentence/row/item, dotted names, routes/paths/fences, short and spaced spans,
  R3 meta line/sentence, cut section end/table row, untouched complete lines, adjacent sentences, same-file and
  indirect backing, and `validate_page` counts.

## Changed existing assertions (test_und_generated.py)

1. `test_component_diagram_exact`: expected `c0 -->|2| c1` -> `c0 -->|1| c1`. The inferred cross-file call in the
   fixture is no longer counted (the caller's file does not import the callee's file). Behaviour change by design.
2. `test_edge_cap_keeps_60_of_100`: fixture edges `conf="inferred"` -> `conf="exact"`. Expected values unchanged
   (60 edges, 40 nodes); inferred-only edges are no longer drawn, so the cap test needs exact edges to keep
   testing the cap.

## Acceptance (offline)

Setup: Understanding rebuilt from a copy of the extraction cache (`tasks,goals,auth,account,en-us`), stub model, no
writes to `~/.adalflow/wikicache`. Pages: the 7 saved v2 pages in `slice2-design_pages/`, bodies after `</details>`,
file lists read from each page's header. The scripts are in
`C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/fixwave_r/` (`accept.py`, `audit_check.py`).
All seven file lists are fully present in the rebuilt snapshot.

Diagram edges removed: 5
- architecture.md: `c1 -->|4| c2`, `c2 -->|3| c1`, `c3 -->|1| c1`, `c3 -->|2| c2` (the four inferred web edges).
- component--core-auth.md: `R --> D2[require_owner]`.

Identifier units removed: 10
- overview.md: list item `core/workspaces/` (`admit_scope`) [offline false removal, see below]; list item
  `modules/knowledge/` [offline false removal]; sentence with `account_deletion.recover_sweep`.
- key_flows.md: sentence with `read_deletion_operation_by_receipt`; sentence with `read_by_id`.
- component--core-auth.md: sentence with `authorize_owner_write` (real name `_authorize_owner_write`); sentence
  with `auth_session_invalid`; three sentences with `account_deletion.invariant_account_workspace`,
  `account_deletion.lock_connection_changed`, `account_deletion.checkpoint_changed`.

Meta lines removed: 8
- overview.md (3): "The provided context does not include build, install, or run commands, ..." (sentence); "The context
  does show several configuration constants." (sentence); "The context lists the external events ..." (sentence,
  same line as the recover_sweep sentence).
- architecture.md (2): "The call graph ... appears in the `component_diagram` already on this page ..." (sentence);
  "The `table:http_endpoints` table already on this page ..." (sentence).
- key_flows.md (2): unfinished last sentence of the section ("... start from `useTaskSaveMutation`,"); truncated
  Sources line `Sources: [core/auth/routes.` (last line of its section).
- component--core-auth.md (1): "The provided context does not show this component publishing or consuming events." (sentence).

Audit's ten most damaging WRONG statements (saved page -> after R1-R3):
| # | Statement | Result |
|---|---|---|
| 1 | Four invented web edges (architecture diagram) | REMOVED |
| 2 | "Goal operations run through the `GoalService` facade" | still present (GoalService exists; a claim, not an identifier) |
| 3 | "`create_task_in_uow` creates tasks and reconciles them" | still present (attribution claim) |
| 4 | Admin checkbox gating reversed | still present (claim) |
| 5 | CSRF endpoint updates `csrf_hash` / validation updates it | claim still present; the "authorize_owner_write ... csrf_hash" sentence removed for its name only (partial) |
| 6 | "Each request ... updates `last_seen_at`" | still present (claim) |
| 7 | Edge `R[routes.py] --> D2[require_owner]` | REMOVED |
| 8 | Invented identifiers (`auth_session_invalid`, `account_deletion.invariant_account_workspace`, `lock_connection_changed`, `checkpoint_changed`, `read_deletion_operation_by_receipt`, `read_by_id`, job `account_deletion.recover_sweep`) | all seven REMOVED (their sentences) |
| 9 | "Locator checks in `delete_task` reject ..." | still present (claim) |
| 10 | JSONB progress/status; "export snapshots are stored with content digests" | still present (claim) |

Net: 3 of 10 handled (1, 7, 8), 1 partial (5), 6 not reachable by a validation rule (claims about behaviour or
attribution).

False removals (audit-CORRECT units that were removed), after tightening: 3
- `core/workspaces/` and `modules/knowledge/` list items (overview.md): the directories are outside the rebuilt slice
  snapshot, so the offline run cannot see them. Likely false in any slice-limited run; not a rule error.
- The `authorize_owner_write` sentence (core-auth): its claim is roughly right; removed because the name lacks the
  leading underscore. Arguably correct under the rule, flagged for review.

Kept on purpose: `GoalService`, `_csrf_signature`, `CSRF_MAX_AGE_SECONDS`, the route and constant table rows
(`RECEIPT_COOKIE`, the `GET /api/v1/...` rows), `require_account -> D1` and `DR -> D1` edges, `c5 -->|10| c6`.

Regenerated component diagram (shown, not written back):
`c2 -->|1| c3` (web goals -> web tasks, new), `c5 -->|13| c6`, `c6 -->|1| c4` (modules/tasks/public.py imports
core/auth/models.py, new), `c6 -->|7| c5`. The four invented web edges are gone.

## Deviations from the brief (and why)

1. R2 searches the whole snapshot (a word index of all snapshot text, plus names and paths), not only the page's
   allowed files. The first version used the page's files only and removed 90 identifier units, most of them
   correct route, constant and directory rows that exist elsewhere in the repo. Routes are checked segment by
   segment (`/api/v1/auth/login` needs `auth` and `login` as words of the repo; `{param}` segments are skipped);
   directories match by prefix. With these, 10 units are removed.
2. R1 "resolved call" = exact call, or an inferred call whose callee is in the caller's own file or an imported
   file. Exact-only removed correct same-file edges (`require_account_write -> require_account`, etc.). Inferred
   cross-file name guesses (`menu.ts openMenu -> goals reset`) are what drew the four invented web edges.
3. R1 also accepts HTTP link edges (exact) as backing, and a function-to-function edge whose target is reachable
   through at most three resolved calls (`require_owner_write -> require_owner` is indirect via
   `_authorize_owner_write`). File-to-function edges still need a direct call or an import of that name.
4. R1 maps a file label by basename when the basename is ambiguous in the snapshot but unique among the page's
   files.
5. R3 cut rule: applied to the last non-blank line of every H2 section, not only the page's last line
   (key_flows.md:73 is mid-page). For a prose line, only the unfinished last sentence goes; the whole line goes
   when no sentence is left. Table rows are cut when their pipe count differs from the header; Sources lines
   without their closing bracket are cut.
6. The brief refers to an existing "diagram removed" note; none exists in the code. Added
   `DIAGRAM_REMOVED_NOTE = "Diagram removed: none of its edges is backed by an import or a call in the code."`.
7. `meta_lines_removed` counts lines changed or removed by R3 (a line with one meta sentence counts once).
   `unknown_identifiers_removed` counts removed units (sentence, row, list item), not spans.
8. Headings are not checked by R2 (a heading span is left alone).

## Not verified / not done

- The offline run uses the slice snapshot only. Items outside it (e.g. `core/workspaces`) cannot be verified.
- Saved pages are post-processed (headers, Sources, citation links); the rules ran on those bodies, not on raw
  writer output. The engine path (validate_page inside `_write_content_page`) is covered by unit tests only, not by
  a full engine run (no model calls allowed).
- Generated diagram still draws no HTTP link edges (kept as the earlier design; pinned by the existing
  `test_component_diagram_exact` fixture comment). The brief asked for "every real component edge"; web-to-backend
  links are real edges and are not drawn. Open point for the controller.
- Not in scope and still present: overview diagram nodes whose labels are not files or components
  (`PUB --> core/auth public.py`, `JOB --> AUTH`), and the "AI-proposed" wording; these are left alone by R1.
- The `understanding/` package is untracked in this clone, so no commit-level diff is available.
