# Core Authentication and Session Layer

## Purpose and Scope

This component covers owner sign-in, session cookies, CSRF checks, password change, Google account linking, session listing and revocation, and account deletion on the server. Its code lives in `core/auth/`. The router prefix for sign-in and session routes is `/api/v1/auth`.

Sources: [core/auth/routes.py:63](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L63-L63)

Account deletion routes use the prefix `/api/v1/auth/account`.

Sources: [core/auth/deletion_routes.py:30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L30-L30)

The two routers are registered as core routers with order 10 and 20.

Sources: [core/modules.py:82-88](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/modules.py#L82-L88)

## Responsibilities

- Create the first owner account through `POST /api/v1/auth/setup`. The handler needs a configured setup token, an allowed Origin, a matching `X-Setup-Token` header and a valid CSRF pair. It does not issue a session.
  Sources: [core/auth/routes.py:241-283](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L241-L283)
- Sign in with `POST /api/v1/auth/login`. Email-based login normalizes the identifier. The password is checked with Argon2 before the owner row lock is taken, then the session row is written.
  Sources: [core/auth/routes.py:294-332](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L294-L332), [core/auth/routes.py:335-417](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L335-L417)
- Rate-limit and lock out sign-in attempts. Per-address and global counters live in Redis. Failed attempts from the same account and IP bucket start an exponential lock after three free failures, capped at 900 seconds.
  Sources: [core/auth/routes.py:148-173](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L148-L173), [core/auth/routes.py:176-178](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L176-L178), [core/auth/routes.py:208-231](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L208-L231)
- Issue and rotate the CSRF token. `GET /api/v1/auth/csrf` returns a token and sets a signed cookie. `GET /api/v1/auth/session` returns the current CSRF token and rotates it when the stored hash no longer matches.
  Sources: [core/auth/routes.py:286-291](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L286-L291), [core/auth/routes.py:1153-1183](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1153-L1183)
- Require recent password re-entry for sensitive actions. The check accepts a `reauthenticated_at` value no older than five minutes.
  Sources: [core/auth/routes.py:425-430](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L425-L430)
- Change the password. The handler verifies the current password, rejects a new password equal to the current one with 422, stores a new hash, deletes every session of that owner, and issues a fresh session.
  Sources: [core/auth/routes.py:650-695](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L650-L695)
- Link, unlink and sign in with Google. The start route stores a state record in Redis for 300 seconds. The callback validates issuer, subject and verified email before it touches the database.
  Sources: [core/auth/routes.py:698-797](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L698-L797), [core/auth/routes.py:1018-1028](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1018-L1028), [core/auth/routes.py:1031-1130](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1031-L1130)
- List and revoke sessions. `GET /api/v1/auth/sessions` returns up to 100 unexpired sessions. Revocation by opaque id matches a 16-character prefix of the stored token hash. The current session cannot be revoked that way.
  Sources: [core/auth/routes.py:1208-1234](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1208-L1234), [core/auth/routes.py:1256-1277](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1256-L1277)
- Start and track account deletion. The deletion routes issue a receipt cookie, disable the account, revoke its sessions, and queue erasure. The background worker performs the erasure in stages.
  Sources: [core/auth/deletion_routes.py:58-156](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L58-L156), [core/auth/deletion_worker.py:60-163](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L60-L163)

## Key Files and Symbols

- `core/auth/routes.py`: the auth router with 15 routes. Route list: `setup_status`, `create_owner`, `csrf`, `login`, `reauthenticate`, `change_password`, `google_status`, `google_start`, `google_callback`, `google_unlink`, `auth_session`, `logout`, `list_sessions`, `revoke_other_sessions`, `revoke_session`.
  Sources: [core/auth/routes.py:234-1277](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L234-L1277)
- `core/auth/deletion_routes.py`: three routes, `preview_account_deletion`, `accept_account_deletion` and `account_deletion_status`. The receipt cookie is named `bbd_account_deletion` and is valid for 7 days.
  Sources: [core/auth/deletion_routes.py:31-33](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L31-L33), [core/auth/deletion_routes.py:58-156](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L58-L156)
- `core/auth/dependencies.py`: cookie names `bbd_session` and `bbd_csrf`, the dependency functions `require_account` and `require_account_write`, and the signed-CSRF check.
  Sources: [core/auth/dependencies.py:18-20](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L18-L20), [core/auth/dependencies.py:63-77](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L63-L77), [core/auth/dependencies.py:157-186](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L157-L186)
- `core/auth/public.py`: `normalize_account_email`, `provision_bootstrap_account_in_uow`, `get_active_account` and `revalidate_owner_session`. The module docstring describes these as the detached identity and lock interface for other modules.
  Sources: [core/auth/public.py:1-5](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L1-L5), [core/auth/public.py:22-109](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L22-L109)
- `core/auth/deletion_worker.py`: `finalize_account_erasure`, `process_account_deletion` and `recover_account_deletions`.
  Sources: [core/auth/deletion_worker.py:18-202](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L18-L202)
- `core/auth/deletion_service.py`: `authorize_account_erasure`, `receipt_operation` and `deletion_status`.
  Sources: [core/auth/deletion_service.py:15-56](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_service.py#L15-L56)
- `core/auth/recovery.py`: `recover_bootstrap_account_in_uow`. It is not imported by `core/auth/routes.py` or `core/auth/deletion_routes.py`.
  Sources: [core/auth/recovery.py:1](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/recovery.py#L1-L1), [core/auth/recovery.py:16-25](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/recovery.py#L16-L25)
- `core/auth/google.py`: the Google OIDC client with the `openid email profile` scope and PKCE `S256`.
  Sources: [core/auth/google.py:6-25](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/google.py#L6-L25)

## Interfaces and Dependencies

The helper `get_active_account` in `core/auth/public.py` returns a detached `AccountRead` or `None`.

Sources: [core/auth/public.py:57-109](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L57-L109)

The workspace layer supplies the default workspace and membership checks used inside `get_active_account`.

Sources: [core/auth/public.py:19](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L19-L19), [core/auth/public.py:95-102](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L95-L102)

The deletion routes import `account_deletion_blockers` from `core.workspaces.public`, and erasure calls into workspace erasure during finalization.

Sources: [core/auth/deletion_routes.py:28](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L28-L28), [core/auth/deletion_worker.py:26-39](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L26-L39)

Password hashing uses the `argon2` `PasswordHasher` with `time_cost=2`, `memory_cost=19456` and `parallelism=1`.

Sources: [core/auth/service.py:1-4](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/service.py#L1-L4), [core/auth/service.py:11-21](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/service.py#L11-L21)

## Data and State

Tables in this component:

- `owner` (the `Owner` model). Holds the password hash, email, account state, default workspace pointer and verification provenance.
  Sources: [core/auth/models.py:19-62](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L19-L62)
- `auth_session` (the `AuthSession` model). Stores `token_hash` and `csrf_hash` as hashes, plus `reauthenticated_at`, `expires_at` and `last_seen_at`.
  Sources: [core/auth/models.py:65-82](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L65-L82)
- `google_identity` (the `GoogleIdentity` model). It is keyed by owner and has a unique index on issuer and subject.
  Sources: [core/auth/models.py:85-100](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L85-L100)
- `account_deletion_operations` (the `AccountDeletionOperation` model). Stores the receipt hash, status, phase and cursor. Its check constraint requires `account_id` and `workspace_id` to be set until the status is `succeeded`.
  Sources: [core/auth/deletion_models.py:14-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_models.py#L14-L46)

Session tokens are random values that are stored only as SHA-256 hashes.

Sources: [core/auth/dependencies.py:44-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L44-L46), [core/auth/routes.py:404-416](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L404-L416)

On account deletion, the worker deletes the owner's sessions and Google identities and then clears identity fields. Account 1 keeps a tombstone row. Other accounts are deleted.

Sources: [core/auth/deletion_worker.py:34-57](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L34-L57)

## Error Handling

- Lock contention on the owner row maps to a retryable 503 during sign-in, because the password was already verified. A 401 is not returned in that case, and the attempt is not counted as a failure.
  Sources: [core/auth/routes.py:371-385](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L371-L385)
- Redis failures in the rate-limit and lockout helpers raise 503 with the detail `Authentication is temporarily unavailable`.
  Sources: [core/auth/routes.py:163-166](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L163-L166), [core/auth/routes.py:228-231](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L228-L231)
- Wrong passwords on the change and reauthenticate routes return 403 with the code `password_incorrect`.
  Sources: [core/auth/routes.py:68](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L68-L68), [core/auth/routes.py:670-671](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L670-L671)
- A deletion attempt without a preview receipt returns 409 with the code `deletion_preview_required`.
  Sources: [core/auth/deletion_routes.py:99-101](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L99-L101)
- A failed erasure stage records one of six safe error codes, or `cleanup_retry_required`. The operation is retried after one minute.
  Sources: [core/auth/deletion_worker.py:127-153](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L127-L153)
