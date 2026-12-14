# Accuracy audit, developer pages run-gemma (agent wiki: Gemma 4 26B A4B)

Source of truth: checkout `cw-exp/repo/` at `31d120c` (HEAD checked: `31d120c`). `docs/`, `specs/` and some root .md files are deleted from the working tree; all code is intact; `README.md` read with `git show 31d120c:README.md`.
Pages: `cw-exp/run-gemma/wiki/` (10 pages, same page ids as run-haiku and slice19 per `manifest.json`; about 1.3K words in total, 12-32 lines a page). The pages carry **no citations at all** (no Sources lines, no file:line), so every unit was located in source by hand.
Method: same as `audit-haiku.md` and slice19. Unit = one sentence, table row or Mermaid edge; headings, code blocks, file lists and Sources lines are not units (the bare directory bullet on web goals `:12` is a file list). C correct, W contradicted by source (each with file:line evidence), V vague/unverifiable/meta/navigation/intro/near-duplicate/broken. Generic statements that are true and checkable against code are C; statements with no checkable content ("standard patterns", "manages data and state") are V. Every route, exclusivity word and named symbol was checked. Counts by hand, about ±5 %.
Audit date: 2026-12-14. Read only. No `.env` read. No page, repo or tool changed. This file is the only output.

Page facts: no Mermaid, 2 tables (4 route rows), no constants, defaults, codes or messages anywhere. Broken text: web tasks `:12`, `:13` carry a stray "Man:" token ("`task-form.tsx`: Man: Task entry and modification."; scored on their fact, C); architecture `:23` heading "Goals API" sits over a single `GET /api/v1/tasks` row.

## Page-by-page scoring

### overview.md (n 10: C 7 / W 1 / V 2)

W:
| Line | Statement | Source evidence |
|---|---|---|
| :4 | "Umwelt-OS is an open-source platform designed to manage environments through hierarchical goals, tasks, and geospatial intelligence." | Purpose misdescribed (likely inferred from the name "Umwelt"). `pyproject.toml:4` `description = "Self-hosted personal intelligence OS"`; `README.md:3` (at `31d120c`) "a self-hosted Personal Intelligence OS for collecting world and personal data, exploring retained knowledge, and arranging a live gadget dashboard with an AI chat drawer". Goals have no parent goal (no parent column, `modules/goals/models.py:86-110`); no root LICENSE file at `31d120c` (only skill-local `LICENSE.txt`). Geospatial data exists only as one observation feature (`modules/knowledge/observations/`, map gadget). |

V: `:12` "configured using standard development dependencies for Python and React" (no content); `:16` "Hierarchical goal and task management." (goals link tasks through `goal_id`, but "hierarchical" is unexplained and suggests goal nesting).

Checked and correct: `core/` holds auth and real-time (`core/auth/`, `core/realtime/__init__.py:1` "Realtime replay log, change events and SSE transport"); `modules/` holds goals, tasks, connectors (`modules/connectors/`); `apps/web/` front end; auth/session flow; Python backend; React/TypeScript front end; "Explore `modules/goals/` and `modules/tasks/`" (true locations).

### architecture.md (n 12: C 8 / W 0 / V 4)

W: none.

V: `:4` intro; `:26` row `GET /api/v1/tasks` → `modules/tasks/routes.py` (row is true, `tasks/routes.py:63`, but it is the only row under the heading "Goals API"; no goal route is listed; broken/mislabelled); `:29` "Data is managed through a modular service layer, with persistence handled by backend services." (no content); `:32` "Authentication and authorization are enforced across API routes." (loose: `/setup-status`, `/csrf`, `/google/callback` are anonymous, `core/auth/routes.py:234-291`, `:1031`).

Checked and correct: three component bullets; web client uses the API; `POST /api/v1/auth/login` (`routes.py:294`), `GET /api/v1/auth/session` (`:1153`), `POST /api/v1/auth/logout` (`:1186`) in `core/auth/routes.py`; real-time updates in a dedicated component (`core/realtime/`).

### configuration.md (n 4: C 2 / W 0 / V 2)

W: none.

V: `:4` intro; `:10` "standard deployment patterns" (no content).

Checked and correct: environment variables and a settings file (`core/config.py:31-33`, `env_file=".env"`); development/test/production modes (`core/config.py:35-37`, `ENVIRONMENT`).

### key_flows.md (n 9: C 6 / W 0 / V 3)

W: none.

V: `:4` intro; `:16` s2 "Tasks are updated as progress is made." (no content); `:22` s2 "Goal/task states transition through various lifecycle stages." (no content).

Checked and correct: login/OAuth entry; goal and task creation entry; password or Google sign-in establishes a session (`routes.py:294`, `:1031`); goals can contain tasks (`modules/tasks/models.py:95-97` `goal_id`); standardized error responses (`modules/goals/routes.py:38-59`, `modules/tasks/routes.py:39-60` JSON `code`/`message`/`details`); unauthenticated → session state.

### component--core-auth.md (n 17: C 15 / W 0 / V 2)

W: none.

V: `:15` "`core/auth/deletion_routes.py`: Handles the account deletion workflow, including previews and finalization." (preview, accept and status are there, `deletion_routes.py:58`, `:84`, `:136`; "finalization" is ambiguous: `finalize_account_erasure` lives in `deletion_worker.py:18`); `:20` "Depends on session management utilities to validate incoming requests." (no content).

Checked and correct: purpose (identity, sessions, deletion, reauthentication); five responsibility bullets (login/logout `routes.py:294`, `:1186`; deletion preview `deletion_routes.py:58`; Google link/unlink `routes.py:698`, `:1133`; password change and reauth `:630`, `:650`); `routes.py` endpoints; `_current_session` in `dependencies.py:93`; `lock_account_admission` in `public.py:207`; Google OIDC (`google.py`); session state (`models.py:65-82`); deletion status and blockers (`deletion_routes.py:73-80`); auth failures and expiry (401s, `expires_at`, idle check `dependencies.py:109-146`); blocker errors (409, `deletion_routes.py:111-113`).

### component--modules-goals.md (n 13: C 10 / W 1 / V 2)

W:
| Line | Statement | Source evidence |
|---|---|---|
| :23 | "Handles goal-related data through DTOs (Data Transfer Objects) defined via `_LAZY_DTO_MODULES`." | `_LAZY_DTO_MODULES` is `{"register_goal_tools": "modules.goals.tools"}` (`modules/goals/public.py:60-62`): a lazy PEP 562 re-export of one function to avoid an import cycle (`:57-58`, `:65-76`). No DTO is defined or loaded through it; the DTOs are the pydantic models in `modules/goals/schemas.py:15-271`. |

V: `:4` "managing hierarchical goals and their associated lifecycles" (hierarchy unexplained, no goal nesting); `:22` "Manages the state and lifecycle of goal entities." (no content).

Checked and correct: CRUD; state transitions (status set, `models.py:40-42`); tools (`tools.py:156`); `delete_goal` and `reconcile_task_milestone` in `public.py` (`:794`, `:486`); `get_goal` and `update_goal` routes (`routes.py:106-107`, `:122-123`); `GoalsDescriptor` with routes/routers (`descriptor.py:9-40`); `register_goal_tools` in `tools.py`; tasks used for milestone reconciliation (`public.py:486-537`); **`modules/news/` uses goals for relevance** (`modules/news/relevance.py:12-13`, correct and not on any other wiki); goal errors (`GoalConflict`, `GoalMissing`).

### component--modules-tasks.md (n 13: C 10 / W 2 / V 1)

W:
| Line | Statement | Source evidence |
|---|---|---|
| :8 | "Handling task assignments and ownership." | No assignment concept: the `Task` columns are workspace, id, owner, title, description, status, due date/instant, `completed_at`, `goal_id`, `entity_ids`, revision, `deleted_at`, timestamps (`modules/tasks/models.py:83-106`); `TaskCreate`/`TaskUpdate` have no assignee (`schemas.py:13-57`); no "assign" anywhere in the module (grep). Ownership (`owner_id`) is right. |
| :22 | "Uses DTOs (Data Transfer Objects) defined via `_LAZY_DTO_MODULES` for data consistency." | `_LAZY_DTO_MODULES = {"register_task_tools": "modules.tasks.tools"}` (`modules/tasks/public.py:61-63`), a lazy function re-export; DTOs are in `schemas.py` and re-exported through `__all__` (`public.py:80-88`). |

V: `:21` "Manages task-related data and state." (no content).

Checked and correct: lifecycle (create/update/delete); API endpoints (`routes.py:63-176`); `update_task`, `delete_task` (`public.py:569`, `:776`); `TasksDescriptor` (`descriptor.py:9-37`); goals use tasks for reconciliation (`linked_task_completion` `:902`, `detach_goal_tasks` `:968`); workspace scoping (`_admit`, `workspace_id` filters); validation errors (`ValueError` → 422); permission/scope errors (admission, `TaskMissing` for foreign rows).

### component--apps-web-modules-account.md (n 12: C 10 / W 1 / V 1)

W:
| Line | Statement | Source evidence |
|---|---|---|
| :7 | "Providing interfaces for user login and logout." | The login UI is not in this module: the login page is `apps/web/src/app/(public)/login/page.tsx` and the logout request is in `apps/web/src/core/app-shell/use-shell-session.ts:117`. The module exports no login component (`account/index.ts:2-8`); its only part in logout is the "Sign out" menu item calling the shell's `onSignOut` (`user-menu.tsx:130-131`). |

V: `:21` "Manages the local representation of the authenticated user's session." (the module only patches the cached CSRF token after a password change, `change-password-dialog.tsx:45`; loose).

Checked and correct: purpose; profile and security settings (preferences, password, Google); Google link/unlink; three key-file rows; `/api/v1/auth/` calls; global auth context (`useWorkspaceSession`, `google-link.tsx:102`); deletion preview and password dialog UI state; credential error feedback (`password.incorrect`).

### component--apps-web-modules-goals.md (n 7: C 6 / W 0 / V 1)

W: none.

V: `:7` "Providing a dashboard view of active goals." (the list fetches all goals without a status filter, `goal-list.tsx:185`; the dashboard is a separate module; loose).

Checked and correct: purpose; create/edit (`goal-form.tsx`); progress and linked-task display (`goal-list.tsx:37-46`, `goal-detail.tsx:50-57`); `/api/v1/goals` endpoints (`api.ts`); tasks integration (`types.ts:3`, `['tasks']` invalidation `goal-detail.tsx:292`); list/detail state via React Query; create/update/delete errors.

### component--apps-web-modules-tasks.md (n 11: C 8 / W 2 / V 1)

W:
| Line | Statement | Source evidence |
|---|---|---|
| :9 | "Task status tracking (completion, assignment)." | No assignment on the web either: the web `Task` type and form fields have no assignee (`apps/web/src/modules/tasks/types.ts`, `task-form.tsx:38-62`; grep "assign" in the module: none). |
| :21 | "UI reflects real-time updates from the backend." | Task writes commit with an empty replay-draft list (`commit_with_replay(session, [], …)`, `modules/tasks/public.py:475-477`, `:656`, `:847`), so no task change event is published (the descriptor's `task.*` events are never emitted). The web realtime invalidation list has no task key (`apps/web/src/core/realtime-events.ts:221-244`); task lists refresh only through their own mutations' `invalidateQueries(['tasks'])` (`task-list.tsx:353`, `task-form.tsx:217`, `task-detail.tsx:284`). |

V: `:17` "Interacts with `modules/goals/` for task-to-goal association." (the web module sends a `goal_id` to the tasks API, `task-form.tsx:61-62`; it never calls the server goals module; loose).

Checked and correct: purpose (create, update, complete); list and filtering; forms; `task-form.tsx`, `api.ts` rows (despite the "Man:" token); server `modules/tasks/` behind the API; state via the Task API; `TaskFields` validation (`task-form.tsx:38`, `required maxLength={500}`) and failure notices.

## Totals

| Run | n | C | W | V |
|---|---|---|---|---|
| slice19, 10 content pages (from `audit-haiku.md`) | 921 | 90.2 % (831) | 0.98 % (9) | 8.8 % (81) |
| run-haiku, 10 pages (from `audit-haiku.md`) | 412 | 93.0 % (383) | 0.24 % (1) | 6.8 % (28) |
| **run-gemma, 10 pages** | **108** | **75.9 % (82)** | **6.5 % (7)** | **17.6 % (19)** |

Per page (n C/W/V): overview 10 7/1/2; architecture 12 8/0/4; configuration 4 2/0/2; key_flows 9 6/0/3; core-auth 17 15/0/2; modules-goals 13 10/1/2; modules-tasks 13 10/2/1; web account 12 10/1/1; web goals 7 6/0/1; web tasks 11 8/2/1.

Reading: n is 26 % of run-haiku's and 12 % of slice19's. Most C units are generic restatements of the page title (e.g. "Managing the lifecycle of tasks (creation, update, deletion)"); the page set holds 4 routes, about 15 symbol names, no constants, defaults, error codes, flows in order or configuration keys. The only fact absent from both other wikis is that `modules/news/relevance.py` reads goals. The W are of a kind the source-reading runs never produce: invented features (task assignment, real-time task updates), a guessed product purpose, and a misread identifier (`_LAZY_DTO_MODULES` taken as a DTO registry, twice).

## Verdict

- W 6.5 % (7/108): bar < 1 % **not met** by a wide margin (run-haiku 0.24 %, slice19 0.98 %); the W are invented features, a guessed purpose and a name-based misreading, not paraphrase slips.
- C 75.9 % is mostly title-level generality; V 17.6 % is intros, empty statements and a mislabelled route table, and with no citations nothing on the pages can be checked without redoing the search.
- Not usable as a developer wiki: about 1.3K words and 108 units for 10 pages, with almost no routes, symbols, constants or flows, and seven false statements.
