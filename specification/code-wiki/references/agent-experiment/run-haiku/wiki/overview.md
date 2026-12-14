# Overview

## Purpose and Scope

Umwelt-OS is a single-repository application with a Python API, background workers and a Next.js web app. This wiki covers the authentication and session layer, account deletion, the goals and tasks server modules, and the web account, goals and tasks features.
Sources: [package.json:4-6](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L4-L6); [apps/api/main.py:171-177](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/api/main.py#L171-L177)

## Repository Layout

- `apps/api/` holds the FastAPI app factory, `create_app`. It also defines the `/health` route.
  Sources: [apps/api/main.py:171-177](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/api/main.py#L171-L177); [apps/api/main.py:333-336](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/api/main.py#L333-L336)
- `apps/web/` is the web workspace. The root `overrides` block names `next`, and the feature modules live in `apps/web/src/modules/`.
  Sources: [package.json:5](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L5); [package.json:9](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L9); [apps/web/src/modules/account/index.ts:1-8](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/index.ts#L1-L8)
- Worker entry points are referenced as `apps.worker.main`, with `WorkerSettings`, `CronWorkerSettings`, `ModelWorkerSettings` and `ChatWorkerSettings`.
  Sources: [package.json:19-22](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L19-L22)
- `core/` holds shared server code. Auth lives in `core/auth/`.
  Sources: [core/auth/routes.py:63](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L63)
- `modules/` holds server feature modules. This wiki covers `modules/goals/` and `modules/tasks/`.
  Sources: [modules/goals/routes.py:28-30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L28-L30); [modules/tasks/routes.py:29-31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L29-L31)

## Build, Run and Configuration

The root npm scripts start each process. `npm run dev` runs the API, the four workers, and the web dev server together.
Sources: [package.json:16-17](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L16-L17)

The full settings list, defaults and environment modes are on [Configuration](configuration).
Sources: [core/config.py:33-38](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L33-L38)

## Main Flows

- Owner setup and password sign-in: [Key Flows](key_flows), section "First owner setup" and "Password sign-in".
  Sources: [core/auth/routes.py:241-283](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L241-L283); [core/auth/routes.py:294-332](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L294-L332)
- Google link and sign-in, password change, and account deletion: [Key Flows](key_flows).
  Sources: [core/auth/routes.py:698-797](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L698-L797); [core/auth/deletion_routes.py:84-133](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L84-L133)
- Goal plan acceptance and task updates that touch goal progress: [Key Flows](key_flows).
  Sources: [modules/goals/public.py:1036-1123](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1036-L1123); [modules/tasks/public.py:569-665](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L569-L665)

## Technology Stack

- Python with `uv` runs the API and workers.
  Sources: [package.json:18-19](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L18-L19)
- FastAPI and Uvicorn serve the API.
  Sources: [apps/api/main.py:171-177](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/api/main.py#L171-L177); [package.json:18](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L18)
- SQLAlchemy with the asyncpg PostgreSQL driver is the data layer. The default URL uses `postgresql+asyncpg`.
  Sources: [core/auth/routes.py:16](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L16); [core/config.py:38](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L38)
- Redis is used for throttling and short-lived OAuth state.
  Sources: [core/auth/routes.py:14](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L14); [core/auth/routes.py:756-758](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L756-L758)
- Authlib provides the Google OIDC client. Argon2 hashes passwords.
  Sources: [core/auth/google.py:2](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/google.py#L2); [core/auth/service.py:1](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/service.py#L1)
- The web app uses TanStack Query and `next-intl`.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:3](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L3); [apps/web/src/modules/account/account-deletion.tsx:5](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L5)

## Where to Start

- The auth routes and the session dependencies: [Core Authentication and Session Layer](component--core-auth).
  Sources: [core/auth/routes.py:63](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L63); [core/auth/dependencies.py:93-162](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L93-L162)
- The goal and task public contracts: [Goals Server Module](component--modules-goals) and [Tasks Server Module](component--modules-tasks).
  Sources: [modules/goals/public.py:1-6](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1-L6); [modules/tasks/public.py:1-8](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L1-L8)
- The route table for all in-scope endpoints: [Architecture](architecture).
  Sources: [core/auth/deletion_routes.py:30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L30)
