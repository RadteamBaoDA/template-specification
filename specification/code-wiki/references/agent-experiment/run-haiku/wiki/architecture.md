# Architecture

## Purpose and Scope

This page covers the server routes and the data layer for authentication, account deletion, goals and tasks, and how those parts connect. It also covers the web modules that call them. Component details are on the component pages linked from [Overview](overview).

The FastAPI app is built by `create_app`, which adds the session, body-limit, header and metrics middleware, and mounts descriptor-declared routers.
Sources: [apps/api/main.py:171-201](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/api/main.py#L171-L201); [apps/api/main.py:204-215](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/api/main.py#L204-L215)

## Components

- Authentication and sessions: [Core Authentication and Session Layer](component--core-auth)
- Goals server module: [Goals Server Module](component--modules-goals)
- Tasks server module: [Tasks Server Module](component--modules-tasks)
- Web account, goals and tasks features: [Web Account Feature](component--apps-web-modules-account), [Web Goals Feature](component--apps-web-modules-goals), [Web Tasks Feature](component--apps-web-modules-tasks)

## Dependencies

- Goals and tasks call each other through their `public` modules. Goals imports tasks inside functions, and tasks imports goals inside functions.
  Sources: [modules/goals/public.py:460-470](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L460-L470); [modules/tasks/public.py:328-337](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L328-L337)
- Tasks reads the owner row from `core.auth.models`.
  Sources: [modules/tasks/public.py:25](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L25)
- Goals and tasks both use `commit_with_replay` from `core.realtime` and `admit_scope` from `core.workspaces.admission`.
  Sources: [modules/goals/public.py:32-33](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L32-L33); [modules/tasks/public.py:36-37](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L36-L37)
- Account deletion uses `core.workspaces.public.account_deletion_blockers`.
  Sources: [core/auth/deletion_routes.py:28](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L28)

## Endpoints

### Authentication and session routes

Prefix: `/api/v1/auth`.
Sources: [core/auth/routes.py:63](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L63)

| Method | Path | Handler | Source |
|---|---|---|---|
| GET | `/api/v1/auth/setup-status` | `setup_status` | [core/auth/routes.py:234-238](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L234-L238) |
| POST | `/api/v1/auth/setup` | `create_owner` | [core/auth/routes.py:241-283](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L241-L283) |
| GET | `/api/v1/auth/csrf` | `csrf` | [core/auth/routes.py:286-291](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L286-L291) |
| POST | `/api/v1/auth/login` | `login` | [core/auth/routes.py:294-332](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L294-L332) |
| GET | `/api/v1/auth/session` | `auth_session` | [core/auth/routes.py:1153-1183](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1153-L1183) |
| POST | `/api/v1/auth/logout` | `logout` | [core/auth/routes.py:1186-1200](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1186-L1200) |

### Session management routes

| Method | Path | Handler | Source |
|---|---|---|---|
| GET | `/api/v1/auth/sessions` | `list_sessions` | [core/auth/routes.py:1208-1234](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1208-L1234) |
| POST | `/api/v1/auth/sessions/revoke-others` | `revoke_other_sessions` | [core/auth/routes.py:1237-1253](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1237-L1253) |
| DELETE | `/api/v1/auth/sessions/{session_id}` | `revoke_session` | [core/auth/routes.py:1256-1277](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1256-L1277) |

### Password and reauthentication routes

| Method | Path | Handler | Source |
|---|---|---|---|
| POST | `/api/v1/auth/reauthenticate` | `reauthenticate` | [core/auth/routes.py:630-647](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L630-L647) |
| POST | `/api/v1/auth/password` | `change_password` | [core/auth/routes.py:650-695](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L650-L695) |

### Google routes

| Method | Path | Handler | Source |
|---|---|---|---|
| GET | `/api/v1/auth/google/status` | `google_status` | [core/auth/routes.py:617-627](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L617-L627) |
| POST | `/api/v1/auth/google/start` | `google_start` | [core/auth/routes.py:698-797](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L698-L797) |
| GET | `/api/v1/auth/google/callback` | `google_callback` | [core/auth/routes.py:1031-1130](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1031-L1130) |
| POST | `/api/v1/auth/google/unlink` | `google_unlink` | [core/auth/routes.py:1133-1150](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1133-L1150) |

### Account deletion routes

Prefix: `/api/v1/auth/account`.
Sources: [core/auth/deletion_routes.py:30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L30)

| Method | Path | Handler | Source |
|---|---|---|---|
| GET | `/api/v1/auth/account/deletion-preview` | `preview_account_deletion` | [core/auth/deletion_routes.py:58-81](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L58-L81) |
| POST | `/api/v1/auth/account/deletion` | `accept_account_deletion` | [core/auth/deletion_routes.py:84-133](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L84-L133) |
| GET | `/api/v1/auth/account/deletion-status` | `account_deletion_status` | [core/auth/deletion_routes.py:136-156](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L136-L156) |

### Goal routes

Prefix: `/api/v1/goals`. Every route in this router depends on `module_dependency("goals")`.
Sources: [modules/goals/routes.py:28-30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L28-L30)

| Method | Path | Handler | Source |
|---|---|---|---|
| GET | `/api/v1/goals` | `list_goals` | [modules/goals/routes.py:62-83](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L62-L83) |
| POST | `/api/v1/goals` | `create_goal` | [modules/goals/routes.py:86-103](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L86-L103) |
| GET | `/api/v1/goals/{goal_id}` | `get_goal` | [modules/goals/routes.py:106-119](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L106-L119) |
| PATCH | `/api/v1/goals/{goal_id}` | `update_goal` | [modules/goals/routes.py:122-141](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L122-L141) |
| DELETE | `/api/v1/goals/{goal_id}` | `delete_goal` | [modules/goals/routes.py:144-163](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L144-L163) |
| POST | `/api/v1/goals/{goal_id}/accept-plan` | `accept_plan` | [modules/goals/routes.py:166-184](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L166-L184) |

### Task routes

Prefix: `/api/v1/tasks`. Every route in this router depends on `module_dependency("tasks")`.
Sources: [modules/tasks/routes.py:29-31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L29-L31)

| Method | Path | Handler | Source |
|---|---|---|---|
| GET | `/api/v1/tasks` | `list_tasks` | [modules/tasks/routes.py:63-115](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L63-L115) |
| POST | `/api/v1/tasks` | `create_task` | [modules/tasks/routes.py:118-135](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L118-L135) |
| GET | `/api/v1/tasks/{task_id}` | `get_task` | [modules/tasks/routes.py:138-151](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L138-L151) |
| PATCH | `/api/v1/tasks/{task_id}` | `update_task` | [modules/tasks/routes.py:154-173](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L154-L173) |
| DELETE | `/api/v1/tasks/{task_id}` | `delete_task` | [modules/tasks/routes.py:176-195](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L176-L195) |

The scope has 29 HTTP routes in total: 15 authentication, 3 deletion, 6 goal and 5 task.

## Data and Persistence

Tables owned by the pages' scope:

- `owner`, `auth_session`, `google_identity` and `account_deletion_operations` belong to the auth layer.
  Sources: [core/auth/models.py:27](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L27); [core/auth/models.py:68](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L68); [core/auth/models.py:92](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L92); [core/auth/deletion_models.py:17](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_models.py#L17)
- `goals` and `tasks` belong to the goal and task modules. Task rows reference goals through a composite foreign key on the workspace and goal ID.
  Sources: [modules/goals/models.py:40](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/models.py#L40); [modules/tasks/models.py:36](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L36); [modules/tasks/models.py:70-78](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L70-L78)
- Redis holds throttling counters, login backoff locks, Google OAuth state and the invitation enrollment handle.
  Sources: [core/auth/routes.py:148-173](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L148-L173); [core/auth/routes.py:756-758](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L756-L758); [core/auth/routes.py:865-867](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L865-L867)
- Account 1 is kept as a tombstone after erasure. Its password hash and email are cleared, and its `created_at` is reset to 1970-01-01.
  Sources: [core/auth/deletion_worker.py:42-49](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L42-L49)

## Cross-cutting Concerns

- Passwords are hashed with Argon2 using `time_cost=2`, `memory_cost=19456` and `parallelism=1`.
  Sources: [core/auth/service.py:4](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/service.py#L4)
- Session tokens, CSRF tokens and invitation secrets are stored as SHA-256 hashes.
  Sources: [core/auth/dependencies.py:44-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L44-L46); [core/auth/routes.py:741-752](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L741-L752)
- Secrets are derived per purpose with HKDF-SHA256. The CSRF signing key uses the label `csrf-hmac`. The session middleware key uses `session-cookie`.
  Sources: [core/auth/dependencies.py:25-41](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L25-L41); [core/auth/dependencies.py:54-60](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L54-L60)
- The `Origin` header must match `public_origin`. The CSRF check compares the cookie, a signed expiry and the submitted header.
  Sources: [core/auth/dependencies.py:49-51](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L49-L51); [core/auth/dependencies.py:63-77](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L63-L77)
- Goal and task routes call `_no_store` on each response. It is imported from `core.http_cache` as `set_private_no_store`.
  Sources: [modules/goals/routes.py:11](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L11); [modules/goals/routes.py:74](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L74); [modules/tasks/routes.py:83](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L83)
- Audit events record the account, the event name and a hash of the client IP. Raw IPs are not logged by `_audit`.
  Sources: [core/auth/routes.py:133-145](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L133-L145)
- Request bodies are limited by `BodyLimitMiddleware`, with a separate upload limit.
  Sources: [apps/api/main.py:193-197](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/api/main.py#L193-L197)
