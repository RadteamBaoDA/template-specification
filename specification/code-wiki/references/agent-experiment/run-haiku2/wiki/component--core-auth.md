# Core Authentication and Session Layer

## Purpose and Scope

This page covers `core/auth/`: the owner account, password and Google sign-in, sessions and CSRF tokens, account deletion receipts, and the erasure coordinator. The package docstring describes it as the single-owner authentication contract.
Sources: [core/auth/__init__.py:1](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/__init__.py#L1)

## Responsibilities

- First-run owner setup, password login, logout, session listing, and CSRF token issue. Routes are in `core/auth/routes.py`.
  Sources: [core/auth/routes.py:234-291](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L234-L291); [core/auth/routes.py:294-332](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L294-L332)
- Password change, which revokes all sessions of the owner and issues a new one.
  Sources: [core/auth/routes.py:650-695](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L650-L695)
- Recent-password reauthentication, required before linking Google and unlinking it.
  Sources: [core/auth/routes.py:630-647](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L630-L647); [core/auth/routes.py:425-430](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L425-L430)
- Google OpenID Connect start, callback, link, and unlink.
  Sources: [core/auth/routes.py:698-797](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L698-L797); [core/auth/routes.py:1031-1150](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1031-L1150)
- Request dependencies that resolve the session cookie and check CSRF (`core/auth/dependencies.py`).
  Sources: [core/auth/dependencies.py:109-196](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L109-L196)
- Account deletion, its receipt cookie, and the background erasure worker.
  Sources: [core/auth/deletion_routes.py:58-156](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L58-L156); [core/auth/deletion_worker.py:60-202](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L60-L202)
- Host-only recovery of the bootstrap account after erasure (`core/auth/recovery.py`).
  Sources: [core/auth/recovery.py:16-81](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/recovery.py#L16-L81)

## Key Files and Symbols

- `routes.py`: router with prefix `/api/v1/auth`; 13 route handlers (listed under Endpoints in [Architecture](architecture)).
  Sources: [core/auth/routes.py:63](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L63)
- `dependencies.py`: cookie names `bbd_session` and `bbd_csrf`, CSRF lifetime of 600 seconds, and the `derive_key` function, which derives 32-byte keys from the configured secret with HMAC-SHA256 and a purpose label.
  Sources: [core/auth/dependencies.py:18-34](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L18-L34)
- `dependencies.py`: `is_instance_operator_id` returns true when the owner ID is `1`; `is_instance_operator` applies the same check to a session.
  Sources: [core/auth/dependencies.py:80-90](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L80-L90)
- `public.py`: detached account contracts used by other modules. Functions include `normalize_account_email`, `provision_bootstrap_account_in_uow`, `get_active_account`, `revalidate_account_session`, `lock_account_admission`, `lock_account_lifecycle`, `provision_invited_account_in_uow`, and `authenticated_session_ref`.
  Sources: [core/auth/public.py:22-109](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L22-L109); [core/auth/public.py:129-156](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L129-L156); [core/auth/public.py:207-349](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L207-L349); [core/auth/public.py:352-405](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L352-L405)
- `models.py`: `Owner` (password hash, email, account state, default workspace pointer, verification fields), `AuthSession` (token hash primary key, CSRF hash, reauthentication time, expiry, last seen), `GoogleIdentity` (issuer and subject, one row per owner).
  Sources: [core/auth/models.py:19-62](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L19-L62); [core/auth/models.py:65-82](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L65-L82); [core/auth/models.py:85-100](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L85-L100)
- `schemas.py`: request and response models, including `SetupRequest`, `LoginRequest`, `ChangePasswordRequest` (new password 12 to 128 characters), `AccountRead`, `SessionInfo`, and `AccountSessionRef`.
  Sources: [core/auth/schemas.py:9-116](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/schemas.py#L9-L116)
- `service.py`: Argon2 hashing with `time_cost=2`, `memory_cost=19_456`, `parallelism=1`; `verify_login_password` runs one verification even when the account is absent.
  Sources: [core/auth/service.py:1-32](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/service.py#L1-L32)
- `google.py`: Google issuer, metadata URL, callback path `/api/v1/auth/google/callback`, and the OAuth client with scope `openid email profile` and PKCE `S256`.
  Sources: [core/auth/google.py:6-25](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/google.py#L6-L25)
- `google_schemas.py`: `GoogleStartRequest` (purpose `login`, `link`, or `invitation`), `GoogleStatus`, `ReauthenticateRequest`.
  Sources: [core/auth/google_schemas.py:1-27](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/google_schemas.py#L1-L27)
- `erasure_contracts.py`: `AccountErasureScope` (operation ID, account ID, workspace ID) and `ErasureProgress` (phase, cursor, complete flag).
  Sources: [core/auth/erasure_contracts.py:8-31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/erasure_contracts.py#L8-L31)
- `deletion_models.py`: `AccountDeletionOperation`, with status values `queued`, `running`, `failed`, and `succeeded`.
  Sources: [core/auth/deletion_models.py:14-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_models.py#L14-L46)
- `deletion_schemas.py`: `DeletionPreview`, `DeletionRequest` (confirmation literal `DELETE`), `DeletionStatus`.
  Sources: [core/auth/deletion_schemas.py:8-29](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_schemas.py#L8-L29)
- `deletion_service.py`: `authorize_account_erasure`, `receipt_operation`, `deletion_status`.
  Sources: [core/auth/deletion_service.py:15-56](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_service.py#L15-L56)
- `deletion_cleanup.py`: erasure coordinator, `erase_account_data`, and the phase functions.
  Sources: [core/auth/deletion_cleanup.py:57-240](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_cleanup.py#L57-L240)
- `deletion_auxiliary.py`: `erase_auxiliary_data` removes account-owned Redis keys in SCAN pages; `_owned_cache_key` defines the matched key namespaces.
  Sources: [core/auth/deletion_auxiliary.py:19-109](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_auxiliary.py#L19-L109)
- `deletion_worker.py`: `finalize_account_erasure`, `process_account_deletion`, `recover_account_deletions`.
  Sources: [core/auth/deletion_worker.py:18-202](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L18-L202)
- `recovery.py`: `recover_bootstrap_account_in_uow`, documented as host-only.
  Sources: [core/auth/recovery.py:1](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/recovery.py#L1); [core/auth/recovery.py:16-25](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/recovery.py#L16-L25)

## Interfaces and Dependencies

- Dependencies of `routes.py`: `_account_session`, `_csrf_signature`, `_hash`, `_origin_allowed`, `_valid_csrf`, `require_account`, `require_account_write` from `dependencies.py`; `get_active_account`, `normalize_account_email`, `provision_bootstrap_account_in_uow` from `public.py`; and `provision_default_workspace_in_uow` through `public.py`.
  Sources: [core/auth/routes.py:20-44](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L20-L44)
- `public.py` calls the workspace package for the default workspace and for resolving the workspace context of an account.
  Sources: [core/auth/public.py:19](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L19); [core/auth/public.py:95-102](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/public.py#L95-L102)
- Redis is used for login throttling, OAuth state, and Google enrollment proofs.
  Sources: [core/auth/routes.py:148-173](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L148-L173); [core/auth/routes.py:756-762](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L756-L762); [core/auth/routes.py:865-867](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L865-L867)

## Data and State

- Session tokens are random values. The database stores their SHA-256 digests in `auth_session.token_hash`, and CSRF values are stored as digests in `csrf_hash`.
  Sources: [core/auth/dependencies.py:44-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L44-L46); [core/auth/routes.py:404-416](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L404-L416); [core/auth/models.py:71-75](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/models.py#L71-L75)
- Session cookie: `httponly`, `samesite="lax"`, path `/`, lifetime `session_lifetime_hours * 3600`.
  Sources: [core/auth/routes.py:808-816](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L808-L816)
- Default session lifetime is 24 hours and default idle timeout is 8 hours (`session_idle_hours`).
  Sources: [core/config.py:203](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L203); [core/config.py:216](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/config.py#L216)
- Last-seen time is written at most once per 300 seconds (`_LAST_SEEN_TOUCH_SECONDS`).
  Sources: [core/auth/dependencies.py:21-22](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L21-L22); [core/auth/dependencies.py:124-133](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/dependencies.py#L124-L133)
- Google identity is resolved by issuer and subject, not by email.
  Sources: [core/auth/routes.py:1037-1043](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1037-L1043); [core/auth/routes.py:899-904](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L899-L904)
- Deletion receipt: cookie `bbd_account_deletion`, path `/api/v1/auth/account`, lifetime 7 days, value matching a 43-character URL-safe pattern.
  Sources: [core/auth/deletion_routes.py:31-39](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L31-L39); [core/auth/deletion_routes.py:42-55](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L42-L55)
- Deletion operation row: stores the receipt digest, account and workspace IDs, status, phase, cursor, error code, and the next attempt time.
  Sources: [core/auth/deletion_models.py:14-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_models.py#L14-L46)

## Error Handling

- Login failures return `401` with the message `Email or password is incorrect`. Lockout and rate limits return `429` with `Retry-After`. Redis errors return `503`.
  Sources: [core/auth/routes.py:360-373](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L360-L373); [core/auth/routes.py:163-173](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L163-L173); [core/auth/routes.py:191-205](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L191-L205)
- Failed login attempts are counted per account identifier and client bucket. After three free failures, the lock is `2 ** (failures - 3)` seconds, capped at 900 seconds.
  Sources: [core/auth/routes.py:176-178](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L176-L178); [core/auth/routes.py:225-227](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L225-L227)
- Owner setup with a competing setup returns `409` with `Owner is already configured`.
  Sources: [core/auth/routes.py:277-281](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L277-L281)
- Account deletion: a wrong password returns `400` with `password_incorrect`; blockers return `409` with the blocker code.
  Sources: [core/auth/deletion_routes.py:104-113](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L104-L113)
- Erasure failures are stored as one of the fixed codes (`auxiliary_cleanup_failed`, `remote_cleanup_failed`, `graph_cleanup_failed`, `storage_cleanup_failed`, `shared_cleanup_failed`, `data_cleanup_failed`) or `cleanup_retry_required`, and retried after one minute.
  Sources: [core/auth/deletion_worker.py:127-151](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L127-L151)
</content>
