# Accuracy audit, developer pages run-haiku2 (agent wiki: opencode + Claude Haiku, coverage checklist, partial run)

Source of truth: checkout `cw-exp/repo/` at `31d120c` (HEAD checked: `31d120c`). `docs/`, `specs/` and some root .md files are deleted from the working tree; all code is intact.
Pages: `cw-exp/run-haiku2/wiki/` (5 pages: core-auth, modules-goals, modules-tasks, web account, web goals). The run stopped at 5/10 pages when the API budget ran out; no manifest, no overview/architecture/key_flows/configuration/web tasks page. The variant was told to read every non-test file in scope and to cover every route, tool, public function, schema, guard, seeding/erasure hook and web screen.
Comparison: the same 5 pages of `cw-exp/run-haiku/wiki/` (scores from `audit-haiku.md`) and of `slice19-design_pages/` (scores from `accuracy-audit-developer-slice19.md`).
Method: same as `audit-haiku.md` and slice19. Every statement on every page is scored (unit = one sentence, table row or Mermaid edge; headings, code blocks, file lists and Sources lines are not units; C correct, W contradicted by source, V vague/unverifiable/meta/navigation/intro/near-duplicate/broken; advice naming a true code location is C, a pointer to another wiki page is V). Every W is checked against source with file:line evidence; every exclusivity word, route, constant, default and count was checked. Counts by hand, about ±5 %.
Audit date: 2026-12-14. Read only. No `.env` read. No page, repo or tool changed. This file is the only output.

Page facts: no Mermaid diagrams, no tables (bullets only), every bullet carries its own Sources line. New section "Strings" on the two web pages (locale file and line ranges). One dangling link: core-auth `:27` points to `[Architecture](architecture)`, a page this partial run never wrote (scored inside the W unit, not separately). No broken text or empty sections.

## Page-by-page scoring

### component--core-auth.md (n 47: C 46 / W 1 / V 0)

W:
| Line | Statement | Source evidence |
|---|---|---|
| :27 | "`routes.py`: router with prefix `/api/v1/auth`; 13 route handlers (listed under Endpoints in [Architecture](architecture))." | Count. `core/auth/routes.py` has 15 `@router` handlers: `:234` setup-status, `:241` setup, `:286` csrf, `:294` login, `:617` google/status, `:630` reauthenticate, `:650` password, `:698` google/start, `:1031` google/callback, `:1133` google/unlink, `:1153` session, `:1186` logout, `:1208` sessions, `:1237` sessions/revoke-others, `:1256` sessions/{session_id}. The prefix is right (`:63`). The Architecture link is dead in this partial run. |

V: none.

Checked and correct (examples): package docstring "Single-owner authentication contracts" (`core/auth/__init__.py:1`); password change revokes all owner sessions and issues one (`routes.py:676-688`); reauth (five minutes) required by link start and unlink (`routes.py:425-430`, `:733-739`, `:1141-1142`); `derive_key` HKDF-SHA256 32-byte keys, cookie names, CSRF 600 s, `_LAST_SEEN_TOUCH_SECONDS` 300 (`dependencies.py:18-34`); `is_instance_operator_id` == 1 (`:80-90`); eight `public.py` functions all exist (`public.py:22-388`); model fields, `GoogleIdentity` keyed by `owner_id` (`models.py:27-100`); `ChangePasswordRequest.newPassword` 12-128 (`schemas.py:100`); Argon2 `time_cost=2, memory_cost=19_456, parallelism=1` and dummy verification (`service.py:4-32`); Google issuer, metadata URL, callback path, scope `openid email profile`, PKCE `S256` (`google.py:6-25`); purposes `login|link|invitation` (`google_schemas.py:7`); `AccountErasureScope` and `ErasureProgress` fields (`erasure_contracts.py:8-31`); deletion statuses and row columns (`deletion_models.py:20`, `:31-40`); `DeletionRequest` literal `DELETE` (`deletion_schemas.py:21`); `erase_auxiliary_data` SCAN pages and `_owned_cache_key` namespaces (`deletion_auxiliary.py:19-60`); `routes.py` imports from `dependencies.py` and `public.py` (`routes.py:20-44`), `provision_default_workspace_in_uow` via `public.py:19`, `:53`; Redis for throttling, OAuth state, enrollment proof (`routes.py:148-173`, `:756`, `:865`); session cookie attributes (`:808-816`); defaults 24 h / 8 h (`config.py:203`, `:216`); issuer+subject resolution (`:899-904`); receipt cookie name, path, 7 days, 43-char pattern (`deletion_routes.py:31-39`); 401 message, 429 + `Retry-After`, 503 (`routes.py:163-205`, `:360-373`); per identifier + client bucket and `2 ** (failures - 3)` capped 900 (`:211-227`); setup 409 "Owner is already configured" (`:277-281`); deletion 400 `password_incorrect`, 409 blockers (`deletion_routes.py:104-113`); six safe codes or `cleanup_retry_required`, retry +1 min (`deletion_worker.py:137-151`, sweep picks non-succeeded due rows `:185-195`).

vs run-haiku (56 56/0/0): the run-haiku error catalogue is thinner here (no busy-owner 503 `Retry-After: 1`, no `55P03` → 409, no CSRF 403, no 5 / 20 per-minute thresholds, no setup token/Origin preconditions, no Redis key shapes). In return the page lists every file of the package with its symbols (schemas, google, erasure contracts, auxiliary, recovery). vs slice19: neither slice19 W (item A, "17 endpoints") is written, but a new count W of the same family appears ("13 route handlers").

### component--modules-goals.md (n 39: C 39 / W 0 / V 0)

W: none.

V: none.

Checked and correct (examples): descriptor description, dependency `tasks`, optional `agents`/`knowledge.entities`, `erasure_order` 60 (`descriptor.py:15-41`); router prefix, `module_dependency("goals")`, six handlers, `_call` 404/409/422 (`routes.py:28-59`, `@router` lines `:62-166`); revision checks on update and delete (`public.py:656-660`, `:809-814`); accept-plan in one unit of work (`:1036-1123`); progress unless `manual_progress` (`:296-302`, `:1091-1092`); every name in the public-contract list exists (`public.py:161-1221`); model status set, progress 0-100, JSONB bounds 100/100/1000 (`models.py:40-66`); schema class names (`schemas.py:15-271`); tools: reads `goals.list`/`goals.get`, writes wrapped by `run_approved_write`, "Proposal acceptance is not a tool" (`tools.py:1-4`, `:87-104`); seed: two fictional goals with the two titles, flush without commit (`seed.py:1`, `:43`, `:77`, `:104-158`); `ERASURE_TABLES = ("goals",)` (`erasure.py:12`); tasks contract for entity validation, linked completion, `create_task_in_uow` (`public.py:462`, `:552-562`, `:956-980`); entity references via tasks → `modules.knowledge.entities.public` (`tasks/public.py:340-365`); `commit_with_replay` (`public.py:582`); manifest fields and `idempotency_key_reused` (`:851-872`, `:1094-1102`); `uuid5(goal_id, f"accepted:{key}:task:{position}")` (`tasks/public.py:410`); goal-then-task lock order (`public.py:424`, `tasks/public.py:368-387`); detach then delete (`public.py:821-829`); `stale_revision`/`revision_exhausted`/`goal_inactive` (`:656-667`, `:1016-1031`); `milestone_id_conflict` (`:926-938`).

vs run-haiku (36 36/0/0): agent tools and seeding are now written; list limit 1-100 default 50, the one-decimal progress rounding and the read/write workspace dependencies are no longer stated.

### component--modules-tasks.md (n 47: C 46 / W 0 / V 1)

W: none.

V: `:16` "Public contracts for goals and the agent layer: create inside a caller's unit of work, linked-completion lookup, accepted-task replay, export pages, and the due-window query." (all five contracts exist, but the due-window query is documented "for the automations due sweep" `public.py:1087` and the export pages serve the export module; loose attribution).

Checked and correct (examples): descriptor description, no required dependencies, optional `agents`/`goals`/`knowledge.entities`, `erasure_order` 200 (`descriptor.py:15-37`); five routes and `_call` mapping (`routes.py:39-60`, `:63-176`); six views (`schemas.py:10`); list filters, `Asia/Ho_Chi_Minh`, limit 1-100 default 50 (`routes.py:63-78`); tools: one read, four approval-gated writes, `tasks.read`/`tasks.write`, model-validated args, `accepted`/`status_code`/`result_reference` output (`tools.py:1`, `:22-27`, `:47`, `:162`); every listed public function exists; model checks (six statuses, revision bound, one due kind, `completed_at` iff `done`, entity bound, deferred workspace+goal FK) (`models.py:37-78`); `TaskCreate` bounds (`schemas.py:18-40`); seven fictional seed tasks, workspace-derived IDs, flush only (`seed.py:1`, `:34-100`, `:149`); goal link active + same workspace (`goals/public.py:405-421`); create with a goal locks the goal then reconciles in the same transaction (`tasks/public.py:448-482`; the slice19 "`create_task_in_uow` reconciles" W is avoided, the sentence is about creation, which is `create_task`); entity `ValueError` (`:340-365`); `list_due_within` tuple (`:1075-1087`); `completed_at` rule (`:510-522`); soft delete keeps status/`completed_at`, revision +1 (`:828-832`); order `created_at desc, id desc` with encoded cursor (`:752-760`); `today`/`upcoming` semantics (`:687-711`); `MAX_REVISION` (`:117`); "Task link changed during update" → `stale_revision` (`:553-554`); validation errors (`schemas.py:72-77`, `public.py:621-623`).

vs run-haiku (36 36/0/0): tools, seeding, schemas, list ordering and the descriptor are added; the goal FK `ON DELETE SET NULL` is no longer stated (the page says only "deferred").

### component--apps-web-modules-account.md (n 52: C 51 / W 0 / V 1)

W: none.

V: `:12` "User settings dialog: theme, skin, accent, display name, language, and time zone, saved with `PUT /api/v1/settings/preferences`." (borderline W: the skin is outside the draft and applied and persisted per device by `applySkin` at selection, not by the PUT, `skin-picker.tsx:11-13`, `:31`; the PUT body has no skin, `preferences-dialog.tsx:411-418`; the other five fields are right; scored V as a loose list, as `audit-haiku.md` scored the run-haiku account entry-file list).

Checked and correct (examples): seven exported components (`index.ts:2-8`); `UserMenu` six items in order and the `sm:hidden` mobile block (`user-menu.tsx:100-133`); `initialsOf` (`:28`); `PreferencesDialog` split, Terminal skin hides theme and accent (`preferences-dialog.tsx:110`, `:158`, `:201`, `:236-267`); `timezoneOptions` via `Intl.supportedValuesOf`, keeps current (`:64-71`); `ChangePasswordDialog` ready rule (`change-password-dialog.tsx:71-73`), POST and CSRF cache update (`:39-46`), failure mapping (`:49-56`); `AccountDeletionSection` dialog and export link (`account-deletion.tsx:51-55`); status key maps (`deletion-status.tsx:10-30`, `:105-112`); `AppearanceControl` theme radios and two locales (`appearance-control.tsx:50`, `:70-71`); five accents (`core/accent.ts:1`); two skins, `applySkin`, CSS (`skin-picker.tsx:31`, `:36`, `skin-picker.css:1-3`); deletion preview query key and `enabled: open` (`account-deletion.tsx:144-149`), `announceAccountErasure` (`:152`); POST body and fallback on transport error / 5xx / 401 (`deletion-api.ts:27-65`); 3000 ms polling, stop on `succeeded` or 404 (`deletion-status.tsx:94-97`); Google status, reauth then start `purpose: 'link'` then redirect, unlink route (`google-link.tsx:110-133`); `OWNER_PREFERENCES_KEY` with `enabled: false` (`user-menu.tsx:57`); display preference and accent helpers (`preferences-dialog.tsx:7`, `:328`); save body incl. trimmed `display_name` and `accent` null for `ink` (`:411-418`); dismiss restores preview (`:695-720`); conflict keeps the draft until "Discard draft and reload" (`:631-652`, `preferences.json:40`); password cleared `onSettled` (`account-deletion.tsx:156`); 409 → `conflict`, else `saveFailed` (`preferences-dialog.tsx:296`); `?google=error` → `linkFailed` (`google-link.tsx:105-108`, `:60-62`); every string file and line number checked (`shell.json:28-31`, `account.json:21`, `:33`, `accountDeletion.json:20-49`, `preferences.json:8-18`, `login.json:27-28`).

vs run-haiku (32 30/0/2): the run-haiku V "exports these components" (list with skin pickers) and "CSRF from `useWorkspaceSession`" are not written; the page now covers all screens (preferences, password, status, menu, pickers). Lost: `staleTime: 0`, close ignored while pending, Google status invalidation after unlink.

### component--apps-web-modules-goals.md (n 45: C 43 / W 1 / V 1)

W:
| Line | Statement | Source evidence |
|---|---|---|
| :58 | "`goal-list.tsx` and `goal-detail.tsx` import shared helpers from `@/modules/shared` and `@/core/...`, which are outside this feature." | File attribution, low impact. `goal-list.tsx` imports only `@tanstack/react-query`, `react`, `next-intl`, `@/components/ui/button`, `@/components/bare-button` and local files (`goal-list.tsx:3-11`); it imports nothing from `@/modules/shared` or `@/core`. Only `goal-detail.tsx` does (`:5`, `:7`, `:23`). |

V: `:50` "`GoalDetail` reads the current workspace role through `useWorkspace` and disables edit and delete for administrator viewers." (outcome right, mechanism wrong: the Edit/Delete actions and the edit form are hidden, not disabled, `{!isAdminViewer && …}` `goal-detail.tsx:406`, `:466`, `:538`, `:558`; only the milestone toggles are disabled, `:426`).

Checked and correct (examples): index re-exports `public-api` plus four components (`index.ts:2-6`); `public-api.ts:3` four types; `api.ts` seven functions, 100 IDs four at a time (`api.ts:5-87`); six routes incl. `?expected_revision=` (`:43-87`); card content and ASCII bar (`goal-list.tsx:13-46`); component lists of detail, form and proposal review all exist (`goal-detail.tsx:29-506`, `goal-form.tsx:24-333`, `proposal-review.tsx:22-339`); `CurrentGoalReview` (`goal-current-review.tsx:7-31`); `asciiProgressBar` 10 cells clamped (`goal-progress-bar.ts:10-13`); skin CSS (`goal-skin.css:6-19`); types list (`types.ts:6-112`); query keys and `useInfiniteQuery` (`goal-list.tsx:169-185`, `goal-detail.tsx:328`); milestone `updateGoal` with revision (`:306-307`); delete invalidates `goals`, `tasks`, `task` (`:291-293`); form `expected_revision`, `createGoal`, cache updates (`goal-form.tsx:277-291`); acceptance invalidates and sets `goal` (`proposal-review.tsx:262-272`); read-only linked milestones with Open task (`goal-detail.tsx:24-57`); `uuid7` drafts (`goal-form.tsx:326-328`); delete intent rule (`:84-141`); acceptance enable rule and confirmation repeat (`proposal-review.tsx:147-155`, `:205`, `:411`); deadline validity (`:304-309`); 409 retention and current-goal review (`goal-form.tsx:95-124`, `proposal-review.tsx:98-120`); `goal.ownerMissing` on 404 (`shared/owner-failure.ts:13`); `goal.loadFailed`, `missing.goalIds` "Unavailable selected goal IDs" (`taskGoal.json:28`, `:66`); string line ranges (`taskGoal.json:29-33`, `:123-160`, loose but not wrong).

vs run-haiku (24 24/0/0): detail, form, proposal review, current-goal review and the ASCII bar are new; one W and one V come with the new breadth.

## Totals (same 5 pages)

| Run | n | C | W | V |
|---|---|---|---|---|
| slice19 (5 pages, from its audit) | 469 | 92.5 % (434) | 0.85 % (4) | 6.6 % (31) |
| run-haiku (5 pages, from `audit-haiku.md`) | 184 | 98.9 % (182) | 0 % (0) | 1.1 % (2) |
| **run-haiku2 (5 pages)** | **230** | **97.8 % (225)** | **0.87 % (2)** | **1.3 % (3)** |

Per page (n C/W/V):

| Page | slice19 | run-haiku | run-haiku2 |
|---|---|---|---|
| core-auth | 129 122/2/5 | 56 56/0/0 | 47 46/1/0 |
| modules-goals | 114 106/1/7 | 36 36/0/0 | 39 39/0/0 |
| modules-tasks | 108 102/1/5 | 36 36/0/0 | 47 46/0/1 |
| web account | 52 48/0/4 | 32 30/0/2 | 52 51/0/1 |
| web goals | 66 56/0/10 | 24 24/0/0 | 45 43/1/1 |
| total | 469 434/4/31 | 184 182/0/2 | 230 225/2/3 |

## Coverage

Against the items `audit-haiku.md` listed as baseline-only (omitted by run-haiku):
- Agent tools: **closed** on both server pages (goals: reads vs approval-gated writes, "proposal acceptance is not a tool"; tasks: one read, four writes, `tasks.read`/`tasks.write`, output shape).
- Seeding: **closed** (`ensure_demo_goals` two fictional goals; `ensure_demo_tasks` seven tasks, workspace-derived IDs; both flush-only). The "skips live and tombstoned rows" detail is still missing.
- Schemas: **partly** (tasks `TaskCreate` bounds title 1-500, description 10000, ≤ 100 unique entities; `ChangePasswordRequest` 12-128; goals only class names, no `GoalCreate` bounds or `patch_has_mutation`).
- Guard tables: **partly** (goal conflict codes `stale_revision`, `revision_exhausted`, `goal_inactive`, `milestone_id_conflict`, `idempotency_key_reused`; task validation errors; still no `_admit` semantics, no `lock_owned_goal_links` ≤ 2 bound, no `_check_plan_bounds`, no core-auth dependency family beyond `require_account(_write)` and `is_instance_operator`).
- Web screens: **closed** for account (preferences dialog with draft/save/conflict/reload, password dialog, deletion status polling, user menu items, skin/accent/appearance pickers) and goals (detail, form, proposal review, current-goal review, ASCII bar). Field limits (display name 80, 500-char titles, 100 milestones) still missing.
The checklist raised n by 25 % (230 vs 184) and correct statements by 24 % (225 vs 182), still about half of slice19 (434). It also displaced some run-haiku content: the core-auth error catalogue and Redis key shapes, goals list limits and rounding, tasks `ON DELETE SET NULL`, account query options. W rose from 0 to 2 (0.87 %, the same rate as slice19's 0.85 % on these pages). Both are of the low-impact count/file-attribution kind, and both sit in the newly widened inventory sentences.

## Verdict

- W 0.87 % (2/230): bar < 1 % **met**, but up from 0 % on run-haiku; both W are inventory sentences (handler count 13 vs 15; a `goal-list.tsx` import claim), the family the checklist widened.
- Coverage of the omitted items improved clearly: agent tools, seeding and all web screens are now written; schemas and guard tables only in part; some run-haiku error/config detail was lost in exchange.
- C 97.8 %, V 1.3 % (no meta, no AI wording, no broken text); the run is partial (5/10 pages, one dead link to the unwritten Architecture page).
