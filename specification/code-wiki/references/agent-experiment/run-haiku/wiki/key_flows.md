# Key Flows

## Purpose and Scope

This page traces the request paths for sign-in, password change, Google linking, account deletion, plan acceptance and task updates. For the route table, see [Architecture](architecture). For the component code, see the component pages.

## Entry Points

- Browser sign-in starts at `POST /api/v1/auth/login`.
  Sources: [core/auth/routes.py:294-332](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L294-L332)
- Account deletion starts at `GET /api/v1/auth/account/deletion-preview`, then `POST /api/v1/auth/account/deletion`.
  Sources: [core/auth/deletion_routes.py:58-81](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L58-L81); [core/auth/deletion_routes.py:84-133](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L84-L133)
- Goal and task changes start at `POST /api/v1/goals`, `PATCH /api/v1/goals/{goal_id}`, `POST /api/v1/goals/{goal_id}/accept-plan` and `PATCH /api/v1/tasks/{task_id}`.
  Sources: [modules/goals/routes.py:86-103](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L86-L103); [modules/goals/routes.py:122-141](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L122-L141); [modules/goals/routes.py:166-184](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L166-L184); [modules/tasks/routes.py:154-173](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L154-L173)

## Main Flows

### Password sign-in

1. The request must pass the `Origin` check and carry a valid CSRF cookie and header. These checks run before any rate-limit counter changes.
   Sources: [core/auth/routes.py:311-316](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L311-L316)
2. The global and per-address attempt counters are incremented, and the per-account backoff lock is checked.
   Sources: [core/auth/routes.py:318-322](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L318-L322)
3. `_login_verify` resolves the account. A missing account still runs one password verification against a placeholder hash.
   Sources: [core/auth/routes.py:359-373](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L359-L373); [core/auth/service.py:24-32](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/service.py#L24-L32)
4. The owner row is locked, the password is checked again if the hash changed, and the account must be active.
   Sources: [core/auth/routes.py:376-401](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L376-L401)
5. A new `auth_session` row is written, and the session and CSRF cookies are set.
   Sources: [core/auth/routes.py:404-417](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L404-L417)

### First owner setup

1. The setup token must be configured, the `Origin` must match, and the `X-Setup-Token` header must match in constant time.
   Sources: [core/auth/routes.py:257-264](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L257-L264)
2. The CSRF check runs before the attempt is counted.
   Sources: [core/auth/routes.py:265-268](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L265-L268)
3. The owner, the default workspace and the display name are written in one transaction. The endpoint returns `created: true` and does not issue a session.
   Sources: [core/auth/routes.py:270-283](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L270-L283)

### Google link and sign-in

1. `google_start` requires the purpose `login`, `link` or `invitation`. A `link` needs an active session and recent reauthentication.
   Sources: [core/auth/routes.py:698-739](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L698-L739)
2. A random state and a binding value are stored in Redis for 300 seconds. The stored transaction holds hashes of the binding and the invitation token, not the raw values.
   Sources: [core/auth/routes.py:741-758](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L741-L758)
3. The callback consumes the state, checks the binding cookie, exchanges the code with Google, and checks the userinfo. The email must be verified and the issuer must be Google.
   Sources: [core/auth/routes.py:1046-1075](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1046-L1075); [core/auth/routes.py:1018-1028](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1018-L1028)
4. Sign-in resolves the account by the linked issuer and subject. The email alone does not resolve an account.
   Sources: [core/auth/routes.py:1038-1039](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1038-L1039); [core/auth/routes.py:899-904](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L899-L904)
5. A link writes or refreshes the `google_identity` row. When the Google email equals the owner email, it also records the owner email as verified. The old auth session is then deleted.
   Sources: [core/auth/routes.py:980-993](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L980-L993)

### Password change

1. The request must pass the account write check. The owner lock waits up to `OWNER_LOCK_WAIT_SECONDS` before it returns a retryable 409.
   Sources: [core/auth/routes.py:650-668](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L650-L668)
2. The current password must match, and the new password must differ from it.
   Sources: [core/auth/routes.py:670-675](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L670-L675)
3. The hash is replaced, every session of the owner is deleted, and one new session and CSRF cookie are issued.
   Sources: [core/auth/routes.py:676-690](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L676-L690)

### Account deletion

1. The preview route issues a receipt cookie, `bbd_account_deletion`, before the POST. It then returns blockers from `account_deletion_blockers`.
   Sources: [core/auth/deletion_routes.py:58-81](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L58-L81)
2. Accept requires the receipt cookie, the password, and no blockers. It then creates an `AccountDeletionOperation` with status `queued`, sets the owner's `account_state` to `disabled`, and deletes the owner's sessions.
   Sources: [core/auth/deletion_routes.py:99-130](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L99-L130)
3. The response is 202 with the status. The session cookies are cleared.
   Sources: [core/auth/deletion_routes.py:84](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L84); [core/auth/deletion_routes.py:130-133](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L130-L133)
4. The worker `recover_account_deletions` takes at most four due operations per sweep. Each one is advanced by `process_account_deletion` under a per-operation advisory lock.
   Sources: [core/auth/deletion_worker.py:166-202](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L166-L202); [core/auth/deletion_worker.py:60-99](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L60-L99)
5. `erase_account_data` runs the phases in this order: `auxiliary`, `remote`, `graph`, `storage`, `shared`, `database`, `references`, `verify`.
   Sources: [core/auth/deletion_cleanup.py:181-240](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_cleanup.py#L181-L240)
6. The database phase clears up to 16 inventory tables per call. Each table has its own session and commit.
   Sources: [core/auth/deletion_cleanup.py:115-151](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_cleanup.py#L115-L151)
7. When cleanup is complete, `finalize_account_erasure` clears the default workspace pointer, deletes sessions and Google identities, and marks the operation `succeeded` with a seven-day expiry.
   Sources: [core/auth/deletion_worker.py:18-57](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L18-L57)

### Goal plan acceptance

1. `accept_plan` locks the goal row and compares the stored `accepted_proposals` for the same `proposal_id`. A matching hash returns the stored result.
   Sources: [modules/goals/public.py:1045-1064](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1045-L1064)
2. A new proposal must pass the goal checks: the goal is active, the expected revision matches, the revision is below the safe limit, and the manifest holds fewer than 1000 entries.
   Sources: [modules/goals/public.py:1008-1033](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1008-L1033)
3. Tasks are created in order with deterministic IDs. Milestones link to them by index.
   Sources: [modules/goals/public.py:962-1005](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L962-L1005)
4. The goal revision increases by one, and a manifest entry is appended.
   Sources: [modules/goals/public.py:1089-1102](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1089-L1102)

### Task update with goal link

1. `update_task` takes the goal locks first, then locks the task row.
   Sources: [modules/tasks/public.py:578-598](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L578-L598)
2. The revision and goal link are checked against the values read before the lock.
   Sources: [modules/tasks/public.py:548-566](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L548-L566)
3. After the patch, each affected goal is reconciled. Its milestone completion and progress are updated.
   Sources: [modules/tasks/public.py:641-652](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L641-L652); [modules/goals/public.py:486-537](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L486-L537)

## Error Handling

- Authentication failures return 401, 403, 409, 429 or 503 as described in [Core Authentication and Session Layer](component--core-auth).
  Sources: [core/auth/routes.py:311-322](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L311-L322)
- Goal and task routes map domain errors to 404, 409 and 422 responses with a JSON `detail` that has `code`, `message` and `details`.
  Sources: [modules/goals/routes.py:42-59](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L42-L59); [modules/tasks/routes.py:43-60](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L43-L60)
- A failed erasure stage is stored as one of six fixed codes. The worker sets the operation to `failed` and retries after one minute. The error text is not stored.
  Sources: [core/auth/deletion_worker.py:127-153](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L127-L153); [core/auth/deletion_cleanup.py:48-54](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_cleanup.py#L48-L54)

## State Changes

- Sign-in and Google sign-in insert an `auth_session` row. Password change deletes the owner's rows and inserts one new row. Logout deletes the current row.
  Sources: [core/auth/routes.py:404-415](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L404-L415); [core/auth/routes.py:676-688](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L676-L688); [core/auth/routes.py:1196-1197](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/routes.py#L1196-L1197)
- Deletion acceptance sets `owner.account_state` to `disabled`, and finalization keeps the row for account 1 as a tombstone.
  Sources: [core/auth/deletion_routes.py:127](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_routes.py#L127); [core/auth/deletion_worker.py:42-49](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/core/auth/deletion_worker.py#L42-L49)
- Goal updates and task updates increment `revision`. A delete sets `deleted_at` on the task.
  Sources: [modules/goals/public.py:715](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L715); [modules/tasks/public.py:639](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L639); [modules/tasks/public.py:829-832](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L829-L832)
