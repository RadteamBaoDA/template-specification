# Core Authentication and Session Layer

## Purpose and Scope

The `core/auth/` package handles owner setup and sign-in, server-side sessions, CSRF checks, password change, Google OpenID Connect linking and sign-in, and account deletion with a background erasure worker. Its HTTP routes are mounted under `/api/v1/auth`.
Sources: [core/auth/routes.py:63](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L63)

Account 1 is the bootstrap owner. The instance operator check compares the owner id with 1.
Sources: [core/auth/dependencies.py:80-90](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L80-L90)

## Responsibilities

- Creates the first owner account. The request needs an `X-Setup-Token` header that matches the configured setup token, and an allowed `Origin`.
  Sources: [core/auth/routes.py:241-283](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L241-L283)
- Signs in with a normalized email or the bootstrap account, then issues a session cookie and a CSRF cookie.
  Sources: [core/auth/routes.py:294-332](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L294-L332); [core/auth/routes.py:335-417](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L335-L417)
- Changes the owner password. It stores the new hash, deletes every session of the owner, and creates one new session.
  Sources: [core/auth/routes.py:650-695](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L650-L695)
- Reauthenticates the caller with the current password. The reauthentication window is five minutes.
  Sources: [core/auth/routes.py:630-647](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L630-L647); [core/auth/routes.py:425-430](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L425-L430)
- Links, unlinks and signs in with a Google identity. Linking requires an active session and recent reauthentication.
  Sources: [core/auth/routes.py:698-797](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L698-L797); [core/auth/routes.py:1031-1130](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1031-L1130); [core/auth/routes.py:1133-1150](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1133-L1150)
- Lists, revokes one, or revokes all other sessions of the caller.
  Sources: [core/auth/routes.py:1208-1234](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1208-L1234); [core/auth/routes.py:1237-1253](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1237-L1253); [core/auth/routes.py:1256-1277](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1256-L1277)
- Requests account deletion behind a password check. It then disables the account and deletes its sessions.
  Sources: [core/auth/deletion_routes.py:84-133](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L84-L133)
- Runs resumable erasure of account data from a worker: `process_account_deletion`.
  Sources: [core/auth/deletion_worker.py:60-163](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L60-L163)
- Host-only recovery of an erased bootstrap account: `recover_bootstrap_account_in_uow`. The module docstring describes it as host-only and never an HTTP admission path.
  Sources: [core/auth/recovery.py:1](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/recovery.py#L1); [core/auth/recovery.py:16-25](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/recovery.py#L16-L25)

## Key Files and Symbols

| File | Symbols | Role | Source |
|---|---|---|---|
| `core/auth/routes.py` | `router`, `create_owner`, `login`, `_login_verify`, `change_password`, `google_start`, `google_callback`, `google_unlink`, `auth_session`, `logout` | Auth HTTP routes and lock-ordered session logic | [core/auth/routes.py:63](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L63); [core/auth/routes.py:241-283](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L241-L283) |
| `core/auth/dependencies.py` | `require_account`, `require_account_write`, `require_owner`, `_valid_csrf`, `derive_key` | FastAPI dependencies for session and CSRF checks, and key derivation | [core/auth/dependencies.py:149-196](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L149-L196); [core/auth/dependencies.py:25-34](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L25-L34) |
| `core/auth/deletion_routes.py` | `preview_account_deletion`, `accept_account_deletion`, `account_deletion_status` | Account deletion endpoints | [core/auth/deletion_routes.py:58-156](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L58-L156) |
| `core/auth/deletion_worker.py` | `finalize_account_erasure`, `process_account_deletion`, `recover_account_deletions` | Durable erasure worker | [core/auth/deletion_worker.py:18-202](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L18-L202) |
| `core/auth/deletion_cleanup.py` | `erase_account_data`, `account_erasure_tables` | Stage dispatch and table inventory for erasure | [core/auth/deletion_cleanup.py:57-60](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_cleanup.py#L57-L60); [core/auth/deletion_cleanup.py:181-240](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_cleanup.py#L181-L240) |
| `core/auth/deletion_service.py` | `authorize_account_erasure`, `receipt_operation`, `deletion_status` | Erasure authorization, receipt lookup, safe status projection | [core/auth/deletion_service.py:15-56](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_service.py#L15-L56) |
| `core/auth/models.py` | `Owner`, `AuthSession`, `GoogleIdentity` | SQLAlchemy models | [core/auth/models.py:19-100](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L19-L100) |
| `core/auth/deletion_models.py` | `AccountDeletionOperation` | Deletion operation and receipt model | [core/auth/deletion_models.py:14-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_models.py#L14-L46) |
| `core/auth/google.py` | `GOOGLE_CALLBACK_PATH`, `google_client` | Google OIDC client setup | [core/auth/google.py:6-25](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/google.py#L6-L25) |
| `core/auth/service.py` | `hash_password`, `verify_password`, `verify_login_password` | Argon2 password hashing | [core/auth/service.py:4-32](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/service.py#L4-L32) |
| `core/auth/recovery.py` | `recover_bootstrap_account_in_uow` | Host-only recovery of the bootstrap account | [core/auth/recovery.py:16-45](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/recovery.py#L16-L45) |

## Interfaces and Dependencies

- Deletion routes import `_allow_attempt`, `_lock_owner_session` and `get_auth_redis` from `core/auth/routes.py`.
  Sources: [core/auth/deletion_routes.py:25](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L25)
- Deletion routes import `account_deletion_blockers` from `core.workspaces.public`. Its result decides whether the account may be deleted.
  Sources: [core/auth/deletion_routes.py:28](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L28); [core/auth/deletion_routes.py:75-81](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L75-L81)
- Setup calls `set_initial_owner_display_name` from `core.capabilities` in the same transaction as the owner row.
  Sources: [core/auth/routes.py:57](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L57); [core/auth/routes.py:274-276](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L274-L276)
- Erasure builds its table list from module descriptors through `erasure_descriptors()`, which loads each module's erasure owner.
  Sources: [core/auth/deletion_cleanup.py:15](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_cleanup.py#L15); [core/auth/deletion_cleanup.py:22](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_cleanup.py#L22)
- Audit events go through `log_event` with a hashed client IP.
  Sources: [core/auth/routes.py:133-145](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L133-L145)

## Data and State

- `owner` table: `Owner` has a password hash, an optional email, `account_state` with values `active` or `disabled`, a default workspace pointer, and verification fields.
  Sources: [core/auth/models.py:27-62](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L27-L62)
- `auth_session` table: rows are keyed by the SHA-256 hash of the session token. Each row stores the CSRF hash, the reauthentication time, and the expiry time.
  Sources: [core/auth/models.py:65-82](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L65-L82); [core/auth/dependencies.py:44-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L44-L46)
- `google_identity` table: keyed by owner, with a unique issuer and subject pair.
  Sources: [core/auth/models.py:85-100](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L85-L100)
- `account_deletion_operations` table: holds the receipt hash, the status, the phase, the cursor and the error code.
  Sources: [core/auth/deletion_models.py:14-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_models.py#L14-L46)
- Redis keys: throttling counters use `auth:{action}:ip:...` and `auth:{action}:all:...`. Google OAuth state uses `auth:google:state:{state}` with a 300-second TTL.
  Sources: [core/auth/routes.py:156](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L156); [core/auth/routes.py:756-758](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L756-L758)
- Cookies: the session cookie is `bbd_session`, the CSRF cookie is `bbd_csrf` with a 600-second maximum age, and the deletion receipt cookie is `bbd_account_deletion`.
  Sources: [core/auth/dependencies.py:18-20](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L18-L20); [core/auth/deletion_routes.py:31-33](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L31-L33)

## Error Handling

- Wrong credentials return 401 with `Email or password is incorrect`.
  Sources: [core/auth/routes.py:364](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L364); [core/auth/routes.py:373](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L373)
- Failed logins back off after three free failures. The lock is `2 ** (failures - 3)` seconds, capped at 900.
  Sources: [core/auth/routes.py:176-178](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L176-L178); [core/auth/routes.py:208-231](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L208-L231)
- Per-address rate limit: more than five attempts in one minute returns 429. For actions other than `login`, a global count above 20 in the same minute also returns 429.
  Sources: [core/auth/routes.py:148-173](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L148-L173)
- Redis failures return 503 with `Authentication is temporarily unavailable`.
  Sources: [core/auth/routes.py:163-166](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L163-L166); [core/auth/routes.py:196-199](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L196-L199)
- A busy owner row during login returns 503 with `Retry-After: 1`. It is not counted as a failed attempt.
  Sources: [core/auth/routes.py:376-385](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L376-L385)
- Lock contention with `55P03` maps to 409 `Authentication state changed; retry the request`.
  Sources: [core/auth/routes.py:433-441](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L433-L441)
- A CSRF mismatch returns 403 `CSRF token is invalid`.
  Sources: [core/auth/dependencies.py:63-77](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L63-L77); [core/auth/dependencies.py:165-186](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L165-L186)
- Deletion accept without a preview receipt returns 409 `deletion_preview_required`. Remaining blockers return 409 with the blocker list.
  Sources: [core/auth/deletion_routes.py:99-113](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L99-L113)
</content>