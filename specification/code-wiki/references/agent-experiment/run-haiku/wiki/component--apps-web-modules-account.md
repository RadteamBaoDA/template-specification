# Web Account Feature

## Purpose and Scope

`apps/web/src/modules/account/` holds the account UI: Google link controls, account deletion, password change, preferences, appearance and skin pickers, and the user menu. Its public entry file exports these components.
Sources: [apps/web/src/modules/account/index.ts:1-8](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/index.ts#L1-L8)

## Responsibilities

- Starts account deletion. The dialog loads a preview, asks for the current password and the text `DELETE`, then submits.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:28-38](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L28-L38); [apps/web/src/modules/account/account-deletion.tsx:61-135](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L61-L135)
- Submit is enabled when the preview allows deletion, a password is present, and the confirmation text equals `DELETE`.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:158](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L158); [apps/web/src/modules/account/deletion-api.ts:37](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-api.ts#L37)
- Shows the link to the data export at `/api/v1/exports/json`. The link is in the account deletion section.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:51-55](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L51-L55)
- Shows Google link state and runs link and unlink. Each action first calls `/api/v1/auth/reauthenticate` with the password.
  Sources: [apps/web/src/modules/account/google-link.tsx:53-97](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L53-L97); [apps/web/src/modules/account/google-link.tsx:111-139](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L111-L139)

## Key Files and Symbols

| File | Symbols | Role | Source |
|---|---|---|---|
| `account-deletion.tsx` | `AccountDeletionSection`, `useAccountDeletionController` | Deletion dialog and its state | [apps/web/src/modules/account/account-deletion.tsx:28-196](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L28-L196) |
| `deletion-api.ts` | `readAccountDeletionStatus`, `acceptAccountDeletion`, types `DeletionPreview` and `DeletionStatus` | Client calls for deletion | [apps/web/src/modules/account/deletion-api.ts:3-74](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-api.ts#L3-L74) |
| `google-link.tsx` | `GoogleLink`, `useGoogleLinkController` | Google link and unlink panel | [apps/web/src/modules/account/google-link.tsx:17-143](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L17-L143) |
| `index.ts` | exports | Public surface of the module | [apps/web/src/modules/account/index.ts:2-7](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/index.ts#L2-L7) |

The same index file also exports `AppearanceControl`, `ChangePasswordDialog`, `AccountDeletionStatus`, `PreferencesDialog` and `UserMenu`. Their implementations are in `appearance-control.tsx`, `change-password-dialog.tsx`, `deletion-status.tsx`, `preferences-dialog.tsx` and `user-menu.tsx` in the same folder.
Sources: [apps/web/src/modules/account/index.ts:3-7](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/index.ts#L3-L7)

## Interfaces and Dependencies

- The preview call is `GET /api/v1/auth/account/deletion-preview`. The query is enabled while the dialog is open.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:144-149](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L144-L149)
- Acceptance posts to `/api/v1/auth/account/deletion` with the password and the `DELETE` confirmation. Status reads use `/api/v1/auth/account/deletion-status`.
  Sources: [apps/web/src/modules/account/deletion-api.ts:17-18](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-api.ts#L17-L18); [apps/web/src/modules/account/deletion-api.ts:32-40](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-api.ts#L32-L40)
- Google panel calls `/api/v1/auth/google/status`, `/api/v1/auth/reauthenticate`, `/api/v1/auth/google/start` (with `purpose: 'link'`), and `/api/v1/auth/google/unlink`.
  Sources: [apps/web/src/modules/account/google-link.tsx:110-133](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L110-L133)
- Calls to the CSRF-protected routes pass the token from `useWorkspaceSession`, with `csrfHeaders`.
  Sources: [apps/web/src/modules/account/google-link.tsx:9](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L9); [apps/web/src/modules/account/google-link.tsx:102](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L102)

## Data and State

- The preview query key is `['account-deletion-preview']`, with `staleTime: 0`. Its `enabled` flag is the dialog's `open` state.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:144-149](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L144-L149)
- Closing the dialog clears the password and confirmation. While a deletion request is pending, the close handler returns without change.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:167-173](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L167-L173)
- The password is cleared after each deletion attempt.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:150-157](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L150-L157)
- The Google status query key is `['auth-google-status']`. It is invalidated after an unlink.
  Sources: [apps/web/src/modules/account/google-link.tsx:110](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L110); [apps/web/src/modules/account/google-link.tsx:135-138](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L135-L138)

## Error Handling

- If the acceptance request fails in transport, or returns 5xx or 401, the client first tries to read the deletion status. If a receipt exists, that status is returned.
  Sources: [apps/web/src/modules/account/deletion-api.ts:27-65](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-api.ts#L27-L65)
- The dialog maps `password_incorrect` to a password message, a 429 to a rate-limit message, and anything else to a generic failure.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:159-164](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L159-L164)
- The Google panel maps `password_incorrect` to `password.incorrect` and other errors through `apiFailureKey`, with `change.failed` as the fallback.
  Sources: [apps/web/src/modules/account/google-link.tsx:84-92](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L84-L92)
