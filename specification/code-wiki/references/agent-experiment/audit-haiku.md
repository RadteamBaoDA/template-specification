# Accuracy audit, developer pages run-haiku (agent wiki: opencode + Claude Haiku)

Source of truth: checkout `cw-exp/repo/` at `31d120c` (HEAD checked: `31d120c`). `docs/`, `specs/` and some root .md files are deleted from the working tree; all code is intact. The test repository is a web application.
Pages: `cw-exp/run-haiku/wiki/` (10 pages, about 5.7K words, written by an autonomous coding agent from the code at `31d120c`; `manifest.json` lists the same 10 page ids as slice19, no index pages). Baseline: `slice19-design_pages/` (15 pages incl. 5 index pages, about 13.8K words) and `accuracy-audit-developer-slice19.md`. Lexical citation check: `cw-exp/score/haiku-cit.json` (391 cites, file 100 %, range 100 %, names 96.3 %, 3 problems, all the bare name "index" on the three web `index.ts` rows; not a factual issue).
Method: same as slice19. Every statement on every page is scored (unit = one sentence, table row or Mermaid edge; headings, code blocks, file lists and Sources lines are not units; C correct, W contradicted by source, V vague/unverifiable/meta/navigation/intro/near-duplicate/broken; advice naming a true code location is C, a pointer to another wiki page is V). Every W is checked against source with file:line evidence; every exclusivity word, route, constant and default was checked. Counts by hand, about ±5 %.
Audit date: 2026-12-14. Read only. No `.env` read. No page, repo or tool changed. This file is the only output.

Page facts: no Mermaid diagrams on any page (0 edges). No removal pipeline, so no removed units, tail cuts or broken-text leftovers to score: every page ends whole, every paragraph and bullet carries its own Sources line, no dangling fragments, empty sections or orphan intros were found.

## Task 1: page-by-page scoring

### overview.md (n 28: C 19 / W 0 / V 9)

W: none.

V: `:5` s2 "This wiki covers the authentication and session layer, …" (scope meta); `:18` s2 "This wiki covers `modules/goals/` and `modules/tasks/`." (scope meta); `:26` Configuration pointer; `:31`, `:33`, `:35` the three Main Flows bullets are only pointers to Key Flows (the named sections "First owner setup" and "Password sign-in" exist, but the bullets state no flow fact); `:55`, `:57`, `:59` Where to Start points to wiki pages, not to code (navigation).

Checked and correct (examples): process topology "Python API, background workers and a Next.js web app"; `create_app` factory and `/health` (`apps/api/main.py:282`, `:333-336`); root `overrides` names `next` (`package.json:7-11`); four arq settings classes `WorkerSettings`, `CronWorkerSettings`, `ModelWorkerSettings`, `ChatWorkerSettings` (`package.json:19-22`); `npm run dev` runs be + 4 workers + fe (`package.json:17`); `uv`, Uvicorn, SQLAlchemy/asyncpg and the default `postgresql+asyncpg` URL (`core/config.py:38`); Redis for throttling and OAuth state (`core/auth/routes.py:148-173`, `:756-758`); Authlib (`core/auth/google.py:2`); Argon2 (`core/auth/service.py:1-4`); TanStack Query and `next-intl` (`account-deletion.tsx:3`, `:5`).

vs slice19: the slice19 overview W (deletion-worker SHA-256 subject, `onClick`/`onConfirm` inversion) have no counterpart; the agent overview names no web handler and no hashing subject. It is much thinner: no route tables, no config constants, no flow prose (Main Flows is three pointers).

### architecture.md (n 68: C 60 / W 0 / V 8)

W: none.

V: `:5` three intro/scope sentences; `:12`-`:15` four Components bullets (pure links to component pages); `:110` list intro "Tables owned by the pages' scope:".

Checked and correct (examples): `create_app` adds session, body-limit, header and metrics middleware and mounts descriptor routers (`apps/api/main.py:183-200`, `:204-215`, `:320`; publication gate also added, not denied); goals and tasks import each other's `public` inside functions (`modules/goals/public.py:462`, `:821`, `:1068`; `modules/tasks/public.py:330`, `:616`, `:643`); tasks reads `Owner` (`modules/tasks/public.py:25`, `:156`); both use `commit_with_replay` and `admit_scope` (`goals/public.py:32-33`, `tasks/public.py:36-37`); deletion imports `account_deletion_blockers` (`deletion_routes.py:28`); all 29 route rows and the three prefixes (`routes.py:63`, `deletion_routes.py:30`, `goals/routes.py:28-30`, `tasks/routes.py:29-31`), router-level `module_dependency(...)`; "29 HTTP routes in total: 15 authentication, 3 deletion, 6 goal and 5 task" (counted from the `@router` lines: 15 + 3 + 6 + 5); table names (`core/auth/models.py:27`, `:68`, `:92`, `deletion_models.py:17`); composite FK `fk_w2_tasks_goal_id` on workspace + goal (`tasks/models.py:70-78`); Redis throttle counters, login lock, OAuth state, enrollment handle (`routes.py:156`, `:181-189`, `:756-758`, `:865-867`); account-1 tombstone fields incl. `created_at` 1970-01-01 (`deletion_worker.py:42-47`); Argon2 `time_cost=2`, `memory_cost=19_456`, `parallelism=1` (`service.py:4`); session token, CSRF and invitation hashes (`routes.py:405-409`, `:741-752`); HKDF labels `csrf-hmac`, `session-cookie` (`dependencies.py:25-41`, `:54-60`); Origin vs `public_origin`, CSRF cookie/expiry/header (`dependencies.py:49-77`); `_no_store` = `set_private_no_store` on every goal and task route (`goals/routes.py:11`, 6 calls; `tasks/routes.py:13`, 5 calls); `_audit` hashed IP, no raw IP (`routes.py:133-145`); `BodyLimitMiddleware` with separate `upload_limit` (`main.py:193-197`).

vs slice19: item A ("session persistence private to `core/auth`") is not written; the page says the opposite, correctly ("Tasks reads the owner row from `core.auth.models`"). No exclusivity word on the page is false.

### component--core-auth.md (n 56: C 56 / W 0 / V 0)

W: none.

V: none (the Purpose sentences are factual: package scope, mount prefix, account 1 as bootstrap owner, `is_instance_operator_id` compares with 1 `dependencies.py:80-90`).

Checked and correct (examples): setup needs configured token, `X-Setup-Token` constant-time match and allowed Origin (`routes.py:257-264`); login by normalized email or bootstrap account (identifier omitted → account 1, `routes.py:353-370`), session + CSRF cookies (`:404-417`, `:806-818`); password change stores hash, deletes all owner sessions, creates one (`:676-688`); reauthentication window five minutes (`:425-430`); link needs `require_account_write` + recent reauth (`:732-739`); deletion password check then `account_state = "disabled"` and session delete (`deletion_routes.py:103-129`); `recover_bootstrap_account_in_uow` host-only docstring (`recovery.py:1`); all 11 key-file rows (every named symbol exists in its file); deletion routes import `_allow_attempt`, `_lock_owner_session`, `get_auth_redis` (`deletion_routes.py:25`); `set_initial_owner_display_name` in the setup transaction (`routes.py:274-276`); `erasure_descriptors()` → `load_erasure()` (`deletion_cleanup.py:15`, `:22`); Owner/AuthSession/GoogleIdentity/AccountDeletionOperation fields and constraints (`models.py:27-100`, `deletion_models.py:14-46`); Redis key shapes and 300 s TTL; cookies `bbd_session`, `bbd_csrf` (600 s), `bbd_account_deletion` (`dependencies.py:18-20`, `deletion_routes.py:31`); error catalogue: 401 "Email or password is incorrect" (`routes.py:364`, `:373`), backoff `2 ** (failures - 3)` capped 900 after three free failures (`:176-178`, `:223-227`, docstring wording), per-address > 5 and non-login global > 20 → 429 (`:169-173`), 503 "Authentication is temporarily unavailable" (`:163-166`), busy owner → 503 `Retry-After: 1`, not counted (`:376-385`, `:348-349`), `55P03` → 409 (`:433-441`), CSRF 403 (`dependencies.py:180-186`), 409 `deletion_preview_required` and blocker list (`deletion_routes.py:99-113`).

vs slice19: neither slice19 W is here: item A is not written, and the page gives no endpoint count (slice19 said 17 over an 18-row table). The agent page is a "what are the rules and constants" page; slice19's is a "what are the symbols" page (see coverage).

### component--modules-tasks.md (n 36: C 36 / W 0 / V 0)

W: none.

V: none.

Checked and correct (examples): tombstone so accepted-plan IDs stay replayable (`tasks/models.py:26-31`); docstring "owner-scoped, revision fenced" (`public.py:1-8`); list filters and default time zone `Asia/Ho_Chi_Minh` (`routes.py:63-78`); views: `today`/`upcoming` exclude `done` and `cancelled`, `completed` = `done` (`public.py:687-711`); update and delete need current revision (`:553-566`, `:815-822`); `completed_at` set on `done`, cleared otherwise (`:515-522`); linked completion = `done` and `completed_at` set (`:928`); `list_due_within` for the automations sweep (`:1075-1086`, caller `modules/automations/producers.py:289`); 5 key-file rows; `require_active_goal_link` on update and `lock_owned_goal_links` first (`:612-620`, `:368-387`, `:580-585`); reconciliation in the same transaction (`:641-652`); entity validation via `modules.knowledge.entities.public` (`:340-365`); six-status check, one due kind, `completed_at` iff `done` (`models.py:37-49`); `goal_id` FK `ON DELETE SET NULL` plus composite workspace FK (`models.py:96-98`, `:70-78`); soft delete keeps status and `completed_at` (`public.py:829-831`); `_call` mapping 404/409/422 and list-filter 422 (`routes.py:39-60`, `:99-107`); "goal link changed" → `stale_revision` (`public.py:553-554`).

vs slice19: the slice19 W (`create_task_in_uow` "reconciles goals") is not written; the agent page puts reconciliation on `update_task` correctly.

### component--modules-goals.md (n 36: C 36 / W 0 / V 0)

W: none.

V: none.

Checked and correct (examples): Purpose and docstring sentences (`public.py:1-6`); list filter, limit 1-100 default 50 (`routes.py:62-83`); `stale_revision` on update and delete (`public.py:656-660`, `:809-814`); replay vs `idempotency_key_reused` (`:851-872`, `:1048-1058`); progress = equal share per completed milestone, rounded to one decimal, unless `manual_progress` (`:296-302`, `:479`, `:525`, `:710-714`, `:1090`); `reconcile_task_milestone` "each affected already-locked goal once" (`:486-537`); 6 key-file rows (all symbols exist; `list_deadlines_within` caller `modules/automations/producers.py:323`); router dependency; `require_workspace_observer_read`/`require_workspace_write` (`routes.py:12`, `:31-35`); in-function imports in `_task_rows_for_goal` and `_resolve_milestone_update` (`:462`, `:609`); `detach_goal_tasks` before `session.delete(goal)` (`:821-829`); entities via `modules.knowledge.entities` (`:365`); goal columns and three JSONB arrays (`models.py:91-104`); status set, 100/100/1000 bounds (`models.py:42-68`); manifest fields incl. SHA-256 `content_hash` (`:839-848`, `:1093-1101`); deterministic task IDs `uuid5(goal_id, f"accepted:{key}:task:{position}")` (`tasks/public.py:410-413`); `_call` 404 `goal_not_found`, 409 with `current_revision`, 422 `invalid_goal_request` (`routes.py:38-59`); `goal_inactive`, `stale_revision`, `revision_exhausted` order (`public.py:1016-1031`).

vs slice19: item A clause (slice19 `:24`) is not written.

### component--apps-web-modules-account.md (n 32: C 30 / W 0 / V 2)

W: none.

V: `:5` s2 "Its public entry file exports these components." (the list before it includes "appearance and skin pickers"; `index.ts:2-8` exports seven components and no skin or accent picker; loose, not exclusive); `:39` "Calls to the CSRF-protected routes pass the token from `useWorkspaceSession`, with `csrfHeaders`." (true for `GoogleLink`, `google-link.tsx:102`; `AccountDeletionSection` and `ChangePasswordDialog` take `csrfToken` as a prop, `account-deletion.tsx:28`, `change-password-dialog.tsx:78`; loose as a module-wide statement).

Checked and correct (examples): deletion dialog flow (preview, password, `DELETE`, submit) and `ready` (`account-deletion.tsx:61-135`, `:158`); export link `/api/v1/exports/json` inside the deletion section (`:51-55`; worded as a link, so the slice8-19 "reads … before the user confirms" V is not written); link/unlink each call `/reauthenticate` first (`google-link.tsx:111-134`); 4 key-file rows; index exports (`index.ts:3-7`); routes `deletion-preview`, `deletion`, `deletion-status`, Google status/start (`purpose: 'link'`)/unlink (`deletion-api.ts:18`, `:33`; `google-link.tsx:110-133`); query key `['account-deletion-preview']`, `staleTime: 0`, `enabled: open` (`account-deletion.tsx:144-149`); close clears fields and is ignored while pending (`:167-173`); `onSettled` clears password (`:156`); `['auth-google-status']` invalidated after unlink (`google-link.tsx:135-138`); receipt fallback on transport error, 5xx or 401 (`deletion-api.ts:41-65`); failure mapping `password_incorrect`/429/generic (`account-deletion.tsx:159-164`); Google error mapping with `apiFailureKey` and `change.failed` (`google-link.tsx:84-92`).

### component--apps-web-modules-goals.md (n 24: C 24 / W 0 / V 0)

W: none.

V: none.

Checked and correct (examples): module contents and barrel (`index.ts:1-6`, exports `public-api` plus four components); `fetchGoals` query params (`api.ts:5-14`); `fetchGoalsByIds` 100 unique IDs, four at a time, 404 → `missing`, other errors rethrown (`api.ts:22-40`); the four write wrappers and six routes incl. `?expected_revision=` on DELETE (`api.ts:43-87`); CSRF via `csrfHeaders` (`api.ts:1`, `:48`); `GoalCard` title, localized status, summary with `milestones.length`, clamped bar (`goal-list.tsx:13-50`); `taskGoal` namespace and `goal-skin.css` import (`:11`, `:15`); `useInfiniteQuery` (`:3`, `:173-187`); `goal.loadFailed` + retry, `missing.goalIds`, `selectedIdsTruncated` (`:77-94`).

vs slice19: no AI-unverified wording (slice19 had 3 sites on this page); "plan-proposal review view" is neutral.

### component--apps-web-modules-tasks.md (n 26: C 26 / W 0 / V 0)

W: none.

V: none.

Checked and correct (examples): `TASK_FILTER_KEYS` in wire order, empty values skipped (`api.ts:4-26`); `fetchTasksByIds` 100 / four / 404 → `missing` (`api.ts:37-56`); `TaskUpdate` body and `expected_revision` query (`:71-91`); six views (`task-list.tsx:18`, `types.ts:6`); client-side view filter for explicit IDs "which the server cannot filter by view" (`task-list.tsx:44-60`); 3 key-file rows; `TaskDetail`, `TaskForm` exports; five routes; list imports (`task-list.tsx:10-15`); props `csrfToken`, `ids`, `filters` (`:71-80`); `calendarDay` (`:20-27`); `matchesKeywords` (`:62-69`).

vs slice19: the two slice19 broken leftovers (dangling "Other modules import only from this file.", orphan "The `dueAt` pattern appears twice.") have no counterpart.

### key_flows.md (n 65: C 59 / W 1 / V 5)

W:
| Line | Statement | Source evidence |
|---|---|---|
| :105 | "A failed erasure stage is stored as one of six fixed codes." | Count / false exhaustiveness, low impact. The worker stores the exception's `safe_code` only when it is one of six stage codes, and otherwise stores a seventh code, `"cleanup_retry_required"` (`core/auth/deletion_worker.py:137-149`). Stages that can fail without a safe code exist: `_erase_references_stage` and `_verify_erasure_stage` raise unwrapped (`core/auth/deletion_cleanup.py:154-178`), and the database stage raises `ValueError("Invalid account erasure table checkpoint")` outside its `try` (`:128`). The other two sentences of the bullet (status `failed`, retry after one minute `:151`, no error text stored) are C. |

V: `:5` three intro/navigation sentences; `:94` "The revision and goal link are checked against the values read before the lock." (the goal link is checked against the unlocked `locator`, right, `modules/tasks/public.py:553-554`; the revision is checked against the client's `expected_revision`, `:555-560`, not a value read before the lock; half-right, loose); `:101` "Authentication failures return 401, 403, 409, 429 or 503 as described in …" (navigation; the list is not complete: deletion with a wrong password returns 400 `deletion_routes.py:106-110`, a reused new password 422 `routes.py:672-675`).

Checked and correct (examples): entry routes; password sign-in 5 steps (Origin and CSRF before counters `routes.py:311-316`; login increments both counters and checks the lock `:318-319`, `:156-160`; dummy-hash verification for a missing account `service.py:24-32`; owner lock, recheck if the hash changed, active account `:376-401`; session row and cookies `:403-417`); setup 3 steps incl. "does not issue a session" (`:255`, `:283`); Google 5 steps (purposes `login|link|invitation` `google_schemas.py:7`; state + hashed binding/invitation in Redis 300 s `routes.py:741-758`; binding cookie, code exchange, `iss`/`email_verified` `:1018-1075`; issuer+subject resolution, never email `:899-904`, docstring `:1038-1039`; link upsert, verified email only on equal address, old session deleted `:980-993`); password change 3 steps (409 after `OWNER_LOCK_WAIT_SECONDS` docstring `:661-663`; new must differ `:672-675`); deletion 7 steps (receipt before POST; blockers; `queued`/`disabled`/session delete; 202 and cookie clear `deletion_routes.py:84`, `:130-133`; at most four per sweep `deletion_worker.py:194`; advisory lock `:76`; eight phases in order `deletion_cleanup.py:209-240`; 16 tables per call, session+commit per table `:115-151`; finalize fields, seven-day expiry `deletion_worker.py:37-57`); plan acceptance 4 steps (`public.py:1045-1102`); task update (goal locks before the task row `tasks/public.py:580-598`; reconcile `:641-652`); `_call` JSON detail shape (`goals/routes.py:42-59`, `tasks/routes.py:43-60`); State Changes 6 sentences (logout deletes the row `routes.py:1196`; tombstone; revision increments `goals/public.py:715`, `tasks/public.py:639`; `deleted_at` `:831`).

vs slice19: neither slice19 key_flows W is written (`lock_account_admission` timing; `create_task_in_uow` reconcile). One new W of the count kind.

### configuration.md (n 41: C 37 / W 0 / V 4)

W: none.

V: `:5` two scope sentences; `:9` two table-intro sentences ("Settings use pydantic field names. Where a field has an alias, …").

Checked and correct (examples): all 15 settings rows, field names, aliases and defaults (`core/config.py:37-38`, `:50`, `:55`, `:194-203`, `:215-224`; `session_lifetime_hours` `gt=0, le=720`, `session_idle_hours` default 8 same bounds); `session_lifetime_hours` sets session expiry and cookie `max_age` (`routes.py:410`, `:815`); idle check per request and `last_seen_at` touch every 300 s (`dependencies.py:21-22`, `:123-133`); `multi_workspace_enabled` comment (`config.py:218-220`); Google needs id + secret, start returns 503 (`routes.py:420-422`, `:716-717`); callback URL (`:612-614`, `google.py:8`); `auth_trust_forwarded_for` comment (`config.py:198-199`); 6 build sentences (`package.json:16-29`); `ENVIRONMENT` modes and fail-closed comment (`config.py:35-36`); production validator: non-HTTPS non-local origin, `secure_cookies` on HTTPS, password in `redis_url` (`config.py:649-659`); docs routes only when `is_dev` (`main.py:171-177`).

vs slice19: the slice19 page had no settings table, no build section ("Not covered by the indexed sources.") and no environments section; this page fills all three with C statements.

## Totals (Task 1)

| Run | n | C | W | V |
|---|---|---|---|---|
| slice19 (all 15 pages, from its audit) | 931 | 90.0 % (838) | 1.07 % (10) | 8.9 % (83) |
| slice19, 10 content pages only (index row 10 7/1/2 removed) | 921 | 90.2 % (831) | 0.98 % (9) | 8.8 % (81) |
| **run-haiku (10 content pages)** | **412** | **93.0 % (383)** | **0.24 % (1)** | **6.8 % (28)** |

Per page (n C/W/V):

| Page | slice19 | run-haiku |
|---|---|---|
| overview | 81 69/2/10 | 28 19/0/9 |
| architecture | 147 134/1/12 | 68 60/0/8 |
| core-auth | 129 122/2/5 | 56 56/0/0 |
| modules-tasks | 108 102/1/5 | 36 36/0/0 |
| modules-goals | 114 106/1/7 | 36 36/0/0 |
| web account | 52 48/0/4 | 32 30/0/2 |
| web goals | 66 56/0/10 | 24 24/0/0 |
| web tasks | 76 66/0/10 | 26 26/0/0 |
| key_flows | 122 108/2/12 | 65 59/1/5 |
| configuration | 26 20/0/6 | 41 37/0/4 |
| total | 921 831/9/81 | 412 383/1/28 |

Reading: W 0.24 % (1/412) against 0.98 % for the same ten slice19 pages, under the < 1 % bar with room. None of the slice19 W families recurs: item A is not written (the agent states the true opposite), no count against the page's own table, no handler-role inversion, no misattribution of a call. V is lower (6.8 % vs 8.8 %) and its kind differs: no run/context meta, no "AI-proposed" wording, no near-duplicates; it is navigation pointers (11 of 28) and intros (12), plus 5 loose sentences. n is 45 % of slice19's, so in absolute terms the agent wiki states 383 correct things against 831.

## Coverage

Per page: up to 5 important facts the baseline states correctly (C in the slice19 audit) that the agent page omits, then up to 5 important correct facts on the agent page that the baseline lacks (checked by grep over all slice19 pages; "lacks" means absent from the whole baseline wiki unless noted).

### overview
Baseline only:
1. The handler names grouped by flow (`setup_status`/`create_owner`/`login`/`csrf`; `auth_session`, `list_sessions`, `revoke_session`, `revoke_other_sessions`, `change_password`, `logout`).
2. Goal and task route tables (method, path, handler).
3. Auth and deletion constants on the landing page (`SESSION_COOKIE`, `CSRF_MAX_AGE_SECONDS` rule, login-throttle trio, `RECEIPT_SECONDS` seven days).
4. Deletion sweep at startup and every thirty seconds, four stages per sweep, terminal records expire after seven days.
5. Code-level Where to Start (`receipt_token`/`set_receipt_cookie`, `register_goal_tools` read vs approval-gated write tools, `_call` error mapping, `_current_entity_projection`).
Agent only:
1. Process topology: Python API + background workers + Next.js app; `npm run dev` runs API, four workers and web together.
2. The four arq worker settings classes in `apps.worker.main`.
3. `create_app` app factory and the `/health` route.
4. Runtime stack: `uv`, Uvicorn, SQLAlchemy with asyncpg and its default URL, Redis for throttling and OAuth state.
5. Authlib for Google OIDC, Argon2 for passwords, TanStack Query and `next-intl` on the web.

### architecture
Baseline only:
1. Component dependency diagram and the `delete_goal` → `detach_goal_tasks`, `accept_plan` → `create_task_in_uow` cross-module calls (agent has these on the goals page and key_flows only).
2. Web-to-server HTTP dependencies, incl. `usePreferencesSave` PUT `/api/v1/settings/preferences` and `useChangePassword` (absent from the agent wiki).
3. `_account_session` → `get_active_account` chain (active, password hash, default workspace with owner membership).
4. `authorize_account_erasure` status/scope rule (`queued`/`running`/`failed`, disabled account).
5. Per-route authorization table (workspace observer read vs workspace write; deletion `require_account` vs `require_account_write`) and the web admin-viewer guards.
Agent only:
1. `create_app` middleware set and descriptor-declared router mounting.
2. Goals and tasks import each other only inside functions; both use `commit_with_replay` and `admit_scope`.
3. Composite tasks → goals foreign key on workspace + goal.
4. HKDF-SHA256 per-purpose keys (`csrf-hmac`, `session-cookie`) and the Argon2 parameters.
5. Route total 29 = 15 + 3 + 6 + 5, `_no_store` on every goal/task response, `BodyLimitMiddleware` separate upload limit, `_audit` hashes the IP.

### component--core-auth
Baseline only:
1. The dependency family: `require_owner(_write)` vs `require_account(_write)`, `_current_session` bootstrap-only, `is_instance_operator`, `_authorize_owner_write`.
2. `authenticated_session_ref` and its use with `lock_access_fence`.
3. `erase_auxiliary_data` (Redis caches, OAuth cleanup state, discovery hints, numeric SCAN cursor) and `_table_owner`.
4. `provision_bootstrap_account_in_uow` order (owner flush, workspace, membership, default pointer last, no commit).
5. `normalize_account_email` syntax rules and `_consume_google_state` 503-vs-`None` behaviour; session-row lifecycle (`last_seen_at` throttled touch).
Agent only:
1. Setup preconditions: configured setup token, constant-time `X-Setup-Token`, allowed Origin.
2. Concrete Redis key shapes (`auth:{action}:ip:…`, `auth:{action}:all:…`, `auth:google:state:{state}` with 300 s TTL).
3. Cookie names `bbd_session`, `bbd_csrf` (600 s), `bbd_account_deletion` together.
4. Error catalogue with messages and codes: 401 "Email or password is incorrect", backoff formula, 429 thresholds, 503 Redis, busy owner → 503 `Retry-After: 1` not counted, `55P03` → 409, CSRF 403.
5. Deletion accept 409 `deletion_preview_required` and 409 with the blocker list; setup writes the display name in the same transaction.

### component--modules-tasks
Baseline only:
1. Agent tools via `register_task_tools` (read-only list, approval-gated create/update/complete/delete; `tasks.write`).
2. Demo seeding `ensure_demo_tasks` (stable per-workspace IDs, skips live and tombstoned rows, flush only).
3. `_admit` semantics (label "task workspace", all scope types, admin read-only on lock) and `detach_goal_tasks` behaviour.
4. Schema constraints table (title 1-500, description 10000, entity_ids unique ≤ 100, aware datetimes, export bounds).
5. Descriptor events `task.created/updated/deleted` declared but never emitted; `list_tasks` keyset order.
Agent only:
1. Default list time zone `Asia/Ho_Chi_Minh`.
2. View semantics (`today`/`upcoming` exclude `done` and `cancelled`; `completed` = `done`).
3. `completed_at` set on `done`, cleared otherwise; linked completion = `done` and `completed_at` set.
4. DB check constraints (six statuses, one due kind, `completed_at` iff `done`) and `goal_id` `ON DELETE SET NULL`.
5. "Goal link changed during update" → `stale_revision`; router-level `module_dependency("tasks")`.

### component--modules-goals
Baseline only:
1. Goal agent tools (`goals.list`/`goals.get` vs approval-gated `goals.create/update/delete`).
2. Demo seeding `ensure_demo_goals` and `_admit_seed` errors.
3. `_admit` wrapper semantics and `lock_owned_goal_links` (≤ 2 goals, ordered locks before task locks).
4. Schema validation (`GoalCreate` title 1-500, progress 0-100, ≤ 100 milestones, `patch_has_mutation`, combined 100-reference bound).
5. Full 15-row guard table (`require_active_goal_link`, `_check_plan_bounds`, `milestone_id_conflict`, export guards).
Agent only:
1. List parameters and limit 1-100 default 50.
2. Progress formula: equal share per completed milestone, one decimal, unless `manual_progress`.
3. DB check constraints: status set, `milestones`/`entity_ids` ≤ 100, `accepted_proposals` ≤ 1000.
4. Deterministic accepted-task IDs derived from goal, proposal and task index.
5. Router-level `module_dependency("goals")` and the read/write workspace dependencies.

### component--apps-web-modules-account
Baseline only:
1. `PreferencesDialog` (theme, locale, timezone, accent, display name; draft, save, reload, conflict) and `usePreferencesSave` PUT.
2. `ChangePasswordDialog`/`useChangePassword` (POST `/api/v1/auth/password`, min length 12, mismatch message).
3. `AccountDeletionStatus` page polling the receipt (404 `noReceipt`, `status.unavailable`).
4. `UserMenu` actions and `SkinPicker`/`AccentPicker`/`AppearanceControl` roles.
5. Field-rule table (display name 80, password 128, `DELETE` check).
Agent only:
1. Query keys and options: `['account-deletion-preview']` with `staleTime: 0`, `enabled: open`; `['auth-google-status']` invalidated after unlink.
2. Dialog close is ignored while the deletion is pending and clears password and confirmation; password cleared after every attempt.
3. Receipt fallback triggers: transport failure, unreadable OK body, 5xx or 401.
4. Deletion failure mapping: `password_incorrect`, 429, generic.
5. Google link and unlink each POST `/reauthenticate` first; `GoogleLink` reads the token from `useWorkspaceSession`.

### component--apps-web-modules-goals
Baseline only:
1. `GoalDetail` (milestone checklist, delete dialog hidden from admin viewers).
2. `GoalForm` with draft milestone editor and save-conflict handling; 100-milestone cap and 500-char titles.
3. `ProposalReview` flow (confirmation dialog, revision check, `AcceptError`, `GoalReadStatus`).
4. `CurrentGoalReview` read-only adoption of the server revision.
5. `asciiProgressBar` 10-cell bar and the terminal skin.
Agent only:
1. `fetchGoalsByIds`: at most 100 unique IDs, four concurrent requests, 404 → `missing`, other errors rethrown.
2. `GoalCard` content (title, localized status, summary with milestone count, bar clamped 0-100).
3. The list uses `useInfiniteQuery` over owner pages.
4. Notices: `goal.loadFailed` with retry, `missing.goalIds`, `selectedIdsTruncated`.
5. `taskGoal` translation namespace; DELETE sends `expected_revision` in the query.

### component--apps-web-modules-tasks
Baseline only:
1. `useTaskToggle` completion checkbox with conflict reload, disabled for admin viewers.
2. `TaskDetail` read-only for admin viewers; delete only after confirmation with the intent's revision.
3. `TaskForm`/`useTaskSaveMutation` fields and expected revision; `handleSubmit` guards.
4. `dueLabel` relative due labels.
5. Web `Task` type vs server model differences (no `workspace_id`, `deleted_at`).
Agent only:
1. `TASK_FILTER_KEYS` wire order, empty values omitted.
2. Explicit-ID mode applies the view on the client because the server cannot.
3. `calendarDay` converts an instant to a zone-local `YYYY-MM-DD`.
4. List imports (`useDisplayPreferences`, `useWorkspace`, `getDateTimeFormat`, `ownerFailureKey`).
5. `TaskList` props (`csrfToken`, `ids`, keyword `filters`).

### key_flows
Baseline only:
1. Session-management entry table (check, reauthenticate, list, revoke one, revoke others, logout).
2. `_account_session` 401 cases and `get_active_account` rollout rule; `_authorize_owner_write` messages.
3. `authorize_account_erasure` `PermissionError` rule; `update_task` `ValueError` messages.
4. `finalize_account_erasure` ordered diagram incl. `finalize_account_workspace_erasure` and the non-bootstrap owner delete.
5. Auxiliary erasure after the PostgreSQL checkpoint; `_lock_goal` `FOR UPDATE` as first domain lock.
Agent only:
1. Password sign-in order: Origin + CSRF before any counter moves, then counters, then credentials.
2. First-owner setup order: token, Origin, constant-time header, CSRF before counting, one transaction, no session.
3. Google flow: hashed binding and invitation in Redis for 300 s, binding cookie check, `iss`/`email_verified` checks, issuer + subject resolution (never email), verified-email rule, old session deleted on link.
4. Erasure engine: eight phases in order, 16 tables per database call with a session and commit each, four operations per sweep under an advisory lock, one-minute retry.
5. Plan acceptance order (replay check, four acceptance checks, deterministic task IDs, revision + manifest) and task update lock order (goal locks before the task row).

### configuration
Baseline only:
1. `OWNER_LOCK_WAIT_SECONDS` 3.0 (agent names it without the value).
2. `RECEIPT_SECONDS` 604800 (agent wiki has the cookie name but not the lifetime).
3. `MAX_REVISION` and `GOAL_EXPORT_PAGE_BYTES` values.
4. `ERASURE_TABLES` for goals and tasks, goals `erasure_order` 60, tasks descriptor `id`/`version`.
5. Login throttle window 3600 s.
Agent only:
1. The real `Settings` table: 15 fields with env aliases and defaults (`database_url`, `redis_url`, `public_origin`, `secure_cookies`, `setup_token`, `csrf_signing_secret`, session lifetime/idle hours and bounds, Google credentials, `MULTI_WORKSPACE_ENABLED`, `PGBOUNCER_ENABLED`, `AUTH_TRUST_FORWARDED_FOR`, `AUTH_CLIENT_IP_HEADER`).
2. `ENVIRONMENT` modes, `auto` resolution and fail-closed rule.
3. Production validator rules (HTTPS for non-local origin, `secure_cookies` on HTTPS, Redis password).
4. npm scripts: Uvicorn factory on 127.0.0.1:8000, four arq workers, `dev:migrate` (Alembic + `core.chat_sql_provision`), web delegation.
5. API docs routes only in dev; Google callback URL built from `public_origin`.

Judgement: a new developer learns more true things from the baseline in raw count (831 correct statements against 383) and gets the wider map: symbols, agent tools, seeding, schemas, guard tables, the web screens (preferences, password, detail, form, proposal review) and the dependency family, none of which the agent wiki covers. The agent wiki is the more trustworthy and more operational of the two: 1 W against 9, no meta or AI wording, and it holds facts the baseline lacks entirely and that a newcomer needs first: how to run the stack, the `Settings` with defaults and env names, the production checks, Redis keys and cookies, the exact HTTP codes and messages, and the order of checks in each flow. Read alone, the baseline teaches more; the agent wiki teaches less but almost nothing in it has to be unlearned, and its configuration and flow pages beat the baseline's outright. Best value would be the baseline's breadth with the agent's configuration, error and flow-order content.

## Verdict

- W 0.24 % (1/412): **met** (bar < 1 %); slice19's ten content pages are at 0.98 % (9/921). The one W is a count ("six fixed codes", a seventh fallback exists).
- C 93.0 %, V 6.8 %: both better than slice19 (90.2 / 8.8 %); V is navigation and intros, no run/context meta, no AI-unverified wording, no broken text.
- Coverage: the agent wiki is 45 % of slice19's size and states 46 % as many correct facts; it misses agent tools, seeding, schemas, guards and most web screens, and adds run/config/error/flow-order facts the baseline never had.
- The slice19 recurrent families (item A, page-internal counts, handler-role inversion, call misattribution) do not appear; source-reading by an agent avoids the paraphrase W that the pipeline's context-only generation produces.
- For a new developer: baseline for breadth, agent wiki for accuracy and for how to run, configure and debug; neither alone is complete.
