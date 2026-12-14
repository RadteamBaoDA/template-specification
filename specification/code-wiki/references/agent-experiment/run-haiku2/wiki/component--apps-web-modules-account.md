# Web Account Feature

## Purpose and Scope

This page covers `apps/web/src/modules/account/`: the signed-in account menu, user settings dialog, password change, Google link control, account deletion, and the appearance controls shown before sign-in. The module's public entry lists seven exported components.
Sources: [apps/web/src/modules/account/index.ts:1-8](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/index.ts#L1-L8)

## Responsibilities

- Header avatar menu with the links and dialog openers listed below.
  Sources: [apps/web/src/modules/account/user-menu.tsx:35-136](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/user-menu.tsx#L35-L136)
- User settings dialog: theme, skin, accent, display name, language, and time zone, saved with `PUT /api/v1/settings/preferences`.
  Sources: [apps/web/src/modules/account/preferences-dialog.tsx:236-309](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L236-L309); [apps/web/src/modules/account/preferences-dialog.tsx:407-419](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L407-L419)
- Password change through `POST /api/v1/auth/password`.
  Sources: [apps/web/src/modules/account/change-password-dialog.tsx:27-75](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/change-password-dialog.tsx#L27-L75)
- Google link and unlink control.
  Sources: [apps/web/src/modules/account/google-link.tsx:17-143](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L17-L143)
- Account deletion request and the deletion status screen.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:28-196](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L28-L196); [apps/web/src/modules/account/deletion-status.tsx:35-115](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-status.tsx#L35-L115)
- Pre-sign-in appearance dialog (theme and language, this browser only).
  Sources: [apps/web/src/modules/account/appearance-control.tsx:15-79](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/appearance-control.tsx#L15-L79)

## Key Files and Symbols

- `user-menu.tsx`: `UserMenu` and `initialsOf`. The menu items are: user settings (`onOpenPreferences`), workspace onboarding (`/onboarding`), assistant memory (`/knowledge/memory`), account settings (`onOpenAccount`), change password (`onOpenChangePassword`), and sign out (`onSignOut`).
  Sources: [apps/web/src/modules/account/user-menu.tsx:28-33](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/user-menu.tsx#L28-L33); [apps/web/src/modules/account/user-menu.tsx:121-132](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/user-menu.tsx#L121-L132)
- `user-menu.tsx`: below 640 px the menu shows the workspace switcher and notification items (`sm:hidden` block).
  Sources: [apps/web/src/modules/account/user-menu.tsx:46-48](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/user-menu.tsx#L46-L48); [apps/web/src/modules/account/user-menu.tsx:100-120](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/user-menu.tsx#L100-L120)
- `preferences-dialog.tsx`: exported `PreferencesDialog`, with the form split into status panels, theme field, timezone field, and form. The Terminal skin hides the theme and accent fields.
  Sources: [apps/web/src/modules/account/preferences-dialog.tsx:75-105](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L75-L105); [apps/web/src/modules/account/preferences-dialog.tsx:247-251](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L247-L251); [apps/web/src/modules/account/preferences-dialog.tsx:267](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L267)
- `preferences-dialog.tsx`: `timezoneOptions` lists platform time zones through `Intl.supportedValuesOf` and keeps the saved zone selectable.
  Sources: [apps/web/src/modules/account/preferences-dialog.tsx:63-72](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L63-L72)
- `change-password-dialog.tsx`: `ChangePasswordDialog` with fields `current`, `new`, and `confirm`. Submit is enabled when the current password is set, the new password has at least 12 characters, and the two new values match.
  Sources: [apps/web/src/modules/account/change-password-dialog.tsx:37-75](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/change-password-dialog.tsx#L37-L75); [apps/web/src/modules/account/change-password-dialog.tsx:78-155](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/change-password-dialog.tsx#L78-L155)
- `google-link.tsx`: `GoogleLink`, with a status panel and controls.
  Sources: [apps/web/src/modules/account/google-link.tsx:17-97](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L17-L97)
- `account-deletion.tsx`: `AccountDeletionSection`, the dialog with a password field and the typed `DELETE` confirmation, and a link to `/api/v1/exports/json` for export.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:28-58](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L28-L58); [apps/web/src/modules/account/account-deletion.tsx:61-135](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L61-L135)
- `deletion-status.tsx`: `AccountDeletionStatus`, which maps the server phase and failure codes to fixed translation keys.
  Sources: [apps/web/src/modules/account/deletion-status.tsx:10-30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-status.tsx#L10-L30); [apps/web/src/modules/account/deletion-status.tsx:88-115](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-status.tsx#L88-L115)
- `appearance-control.tsx`: `AppearanceControl` with a theme radio group (`light`, `dark`, `system`) and a language select (`en-us`, `vi-vi`).
  Sources: [apps/web/src/modules/account/appearance-control.tsx:19-79](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/appearance-control.tsx#L19-L79)
- `accent-picker.tsx`: `AccentPicker`, with five accents: `ink`, `moss`, `sea`, `earth`, `plum`.
  Sources: [apps/web/src/modules/account/accent-picker.tsx:8-52](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/accent-picker.tsx#L8-L52)
- `skin-picker.tsx`: `SkinPicker` with two skins, `default` and `terminal`. It applies the skin immediately through `applySkin`. `skin-picker.css` holds the option card styles.
  Sources: [apps/web/src/modules/account/skin-picker.tsx:18-63](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/skin-picker.tsx#L18-L63); [apps/web/src/modules/account/skin-picker.css:7-74](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/skin-picker.css#L7-L74)
- `deletion-api.ts`: `readAccountDeletionStatus` and `acceptAccountDeletion`, plus the `DeletionPreview` and `DeletionStatus` types.
  Sources: [apps/web/src/modules/account/deletion-api.ts:1-74](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-api.ts#L1-L74)

## Interfaces and Dependencies

- `AccountDeletionSection` calls `GET /api/v1/auth/account/deletion-preview` through a query keyed `account-deletion-preview`, enabled while the dialog is open. It calls `acceptAccountDeletion` in a mutation and then announces the erasure.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:138-158](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L138-L158)
- `acceptAccountDeletion` posts `{ current_password, confirmation: 'DELETE' }` to `/api/v1/auth/account/deletion`, and falls back to reading the status when the response is lost or fails with 5xx or 401.
  Sources: [apps/web/src/modules/account/deletion-api.ts:27-65](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-api.ts#L27-L65)
- `deletion-status.tsx` polls `readAccountDeletionStatus` every 3000 ms, and stops when the status is `succeeded` or the response is 404.
  Sources: [apps/web/src/modules/account/deletion-status.tsx:88-98](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-status.tsx#L88-L98); [apps/web/src/modules/account/deletion-api.ts:16-21](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-api.ts#L16-L21)
- `GoogleLink` reads `GET /api/v1/auth/google/status`. Linking posts to `/api/v1/auth/reauthenticate` and then to `/api/v1/auth/google/start` with `purpose: 'link'`, and then opens the returned authorization URL. Unlinking posts to `/api/v1/auth/google/unlink`.
  Sources: [apps/web/src/modules/account/google-link.tsx:100-143](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L100-L143)
- `ChangePasswordDialog` posts to `/api/v1/auth/password` and, on success, replaces the cached CSRF token in the session query.
  Sources: [apps/web/src/modules/account/change-password-dialog.tsx:37-48](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/change-password-dialog.tsx#L37-L48)
- `UserMenu` reads the cached preferences query `OWNER_PREFERENCES_KEY` with `enabled: false`, so it does not fetch on its own. It also uses the workspace context and the notification feed.
  Sources: [apps/web/src/modules/account/user-menu.tsx:55-58](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/user-menu.tsx#L55-L58)
- `PreferencesDialog` uses the display preference state (`setPreview`, `isCurrentGeneration`) and the accent helpers `applyAccent`, `previewAccent`, and `readAccent`.
  Sources: [apps/web/src/modules/account/preferences-dialog.tsx:312-330](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L312-L330); [apps/web/src/modules/account/preferences-dialog.tsx:420-426](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L420-L426)

## Data and State

- Preference draft: the dialog keeps a draft copy of the server values, the accent draft, and a baseline. The save body sends `expected_revision`, `theme`, `locale`, `timezone`, `display_name` (trimmed, or null), and `accent` (null for `ink`).
  Sources: [apps/web/src/modules/account/preferences-dialog.tsx:393-419](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L393-L419)
- Closing the dialog discards the draft and restores the committed preview.
  Sources: [apps/web/src/modules/account/preferences-dialog.tsx:695-720](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L695-L720)
- Reload after a conflict keeps the draft until the owner chooses "Discard draft and reload".
  Sources: [apps/web/src/modules/account/preferences-dialog.tsx:583-652](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L583-L652)
- The deletion password is cleared after the mutation settles, and is not stored in query keys.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:150-157](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L150-L157)

## Error Handling

- Preference save: a 409 shows the conflict message (`conflict`); any other error shows `saveFailed`.
  Sources: [apps/web/src/modules/account/preferences-dialog.tsx:294-298](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/preferences-dialog.tsx#L294-L298); [apps/web/locales/en-us/preferences.json:36](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/preferences.json#L36); [apps/web/locales/en-us/preferences.json:39](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/preferences.json#L39)
- Password change: a 429 shows `password.tooMany`; error code `password_incorrect` shows `password.incorrect`; other errors use the shared API failure key.
  Sources: [apps/web/src/modules/account/change-password-dialog.tsx:49-56](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/change-password-dialog.tsx#L49-L56); [apps/web/locales/en-us/account.json:30-31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/account.json#L30-L31)
- Account deletion: `password_incorrect` and HTTP 429 have their own messages; any other failure shows `failed`.
  Sources: [apps/web/src/modules/account/account-deletion.tsx:159-164](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/account-deletion.tsx#L159-L164); [apps/web/locales/en-us/accountDeletion.json:16-18](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/accountDeletion.json#L16-L18)
- Deletion status: unknown phase or failure codes map to `phase.unknown` or `failure.unknown`. Server values are never shown directly.
  Sources: [apps/web/src/modules/account/deletion-status.tsx:105-112](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/deletion-status.tsx#L105-L112); [apps/web/locales/en-us/accountDeletion.json:31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/accountDeletion.json#L31)
- Google link: `?google=error` in the page URL shows `linkFailed`.
  Sources: [apps/web/src/modules/account/google-link.tsx:105-109](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/account/google-link.tsx#L105-L109); [apps/web/locales/en-us/account.json:6](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/account.json#L6)

## Strings

- Menu labels are in `shell.json`: `userSettings` (line 28), `accountSettings` (line 29), `sign.out` (line 31). The account menu item `Change password` is in `account.json` (line 21), and the assistant memory link is `assistantMemory` (line 33).
  Sources: [apps/web/locales/en-us/shell.json:28-31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/shell.json#L28-L31); [apps/web/locales/en-us/account.json:21](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/account.json#L21); [apps/web/locales/en-us/account.json:33](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/account.json#L33)
- Account deletion copy is in `accountDeletion.json`: title, help, export label, and the step texts `phase.*` (lines 20-31), failure texts `failure.*` (lines 32-39), and status texts (lines 40-49).
  Sources: [apps/web/locales/en-us/accountDeletion.json:2-49](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/accountDeletion.json#L2-L49)
- Preference labels are in `preferences.json`, including the skin hints (`skin.defaultHint`, `skin.terminalHint`) and the accent names (`accent.ink` to `accent.plum`).
  Sources: [apps/web/locales/en-us/preferences.json:8-19](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/preferences.json#L8-L19)
- The pre-sign-in dialog title and help text are in `login.json` (lines 27-28).
  Sources: [apps/web/locales/en-us/login.json:27-28](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/login.json#L27-L28)
</content>