# Configuration

## Purpose and Scope

This page lists the settings in `core/config.py` that control the auth, session and Google features on this page's scope, plus the database and Redis defaults. It also lists the npm scripts that build and run the app.

## Configuration Values

Settings use pydantic field names. Where a field has an alias, the alias is listed as the environment variable name.

| Field | Alias | Default | Source |
|---|---|---|---|
| `environment` | `ENVIRONMENT` | `auto` | [core/config.py:35-37](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L35-L37) |
| `database_url` | none | `postgresql+asyncpg://bbd:bbd@postgres:5432/bbd` | [core/config.py:38](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L38) |
| `pgbouncer_enabled` | `PGBOUNCER_ENABLED` | `False` | [core/config.py:50](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L50) |
| `redis_url` | none | `redis://redis:6379/0` | [core/config.py:55](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L55) |
| `public_origin` | none | `http://localhost:3000` | [core/config.py:194](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L194) |
| `secure_cookies` | none | `False` | [core/config.py:195](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L195) |
| `setup_token` | none | empty secret | [core/config.py:196](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L196) |
| `csrf_signing_secret` | none | empty secret | [core/config.py:197](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L197) |
| `auth_trust_forwarded_for` | `AUTH_TRUST_FORWARDED_FOR` | `False` | [core/config.py:200-202](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L200-L202) |
| `session_lifetime_hours` | none | `24` (valid range 1 to 720) | [core/config.py:203](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L203) |
| `auth_client_ip_header` | `AUTH_CLIENT_IP_HEADER` | empty string | [core/config.py:215](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L215) |
| `session_idle_hours` | `SESSION_IDLE_HOURS` | `8` (valid range 1 to 720) | [core/config.py:216](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L216) |
| `multi_workspace_enabled` | `MULTI_WORKSPACE_ENABLED` | `False` | [core/config.py:220](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L220) |
| `google_client_id` | none | empty string | [core/config.py:223](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L223) |
| `google_client_secret` | none | empty secret | [core/config.py:224](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L224) |

Notes on the table:

- `session_lifetime_hours` sets the expiry of new sessions and the session cookie's `max_age`.
  Sources: [core/auth/routes.py:411](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L411); [core/auth/routes.py:815](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L815)
- `session_idle_hours` is checked on each request. The sliding `last_seen_at` is written at most every 300 seconds.
  Sources: [core/auth/dependencies.py:21-22](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L21-L22); [core/auth/dependencies.py:123-133](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L123-L133)
- `multi_workspace_enabled` defaults to off. The config comment says to enable it only after scope review and security validation.
  Sources: [core/config.py:218-220](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L218-L220)
- Google sign-in needs both `google_client_id` and `google_client_secret`. When either is missing, the start route returns 503.
  Sources: [core/auth/routes.py:420-422](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L420-L422); [core/auth/routes.py:716-717](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L716-L717)
- The Google callback URL is `public_origin` joined with `/api/v1/auth/google/callback`.
  Sources: [core/auth/routes.py:612-614](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L612-L614); [core/auth/google.py:8](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/google.py#L8)
- The `auth_trust_forwarded_for` comment says to enable it only behind a proxy that overwrites the header.
  Sources: [core/config.py:198-199](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L198-L199)

## Build and Deployment

The root `package.json` defines the workspace and these scripts. Each script calls `uv run`, `npm run` or `arq`.
Sources: [package.json:4-6](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L4-L6); [package.json:16-30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L16-L30)

- `dev:be` starts Uvicorn with `apps.api.main:create_app --factory` on 127.0.0.1:8000 with reload.
  Sources: [package.json:18](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L18)
- `dev:worker`, `dev:cron`, `dev:model` and `dev:chat` run arq workers for `apps.worker.main`.
  Sources: [package.json:19-22](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L19-L22)
- `dev:fe` runs the `apps/web` dev server.
  Sources: [package.json:23](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L23)
- `dev:migrate` runs Alembic upgrade to head, then `core.chat_sql_provision`.
  Sources: [package.json:24](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L24)
- `build`, `lint`, `typecheck`, `test:e2e` and `check:api-types` delegate to the `apps/web` workspace.
  Sources: [package.json:25-29](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/package.json#L25-L29)

## Environments

- `ENVIRONMENT` accepts `development`, `dev`, `test`, `production` and `auto`. The comment says `auto` picks development when `PUBLIC_ORIGIN` is a local or LAN host, and production otherwise. An unknown value fails closed to production.
  Sources: [core/config.py:35-37](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L35-L37)
- In production mode the validator rejects a non-HTTPS public origin for a non-local host. It also requires `secure_cookies` when the origin is HTTPS, and it requires a password in `redis_url`.
  Sources: [core/config.py:638-659](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L638-L659)
- The API docs routes `/docs`, `/redoc` and `/openapi.json` are set when `is_dev` is true, and set to `None` otherwise.
  Sources: [apps/api/main.py:171-177](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/api/main.py#L171-L177)
