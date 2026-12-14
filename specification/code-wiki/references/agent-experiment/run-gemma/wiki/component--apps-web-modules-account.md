# Web Account Feature

## Purpose and Scope
The Web Account Feature provides the user interface for managing account settings, security, and authentication state within the web application.

## Responsibilities
- Providing interfaces for user login and logout.
- Managing user profile and security settings.
- Facilitating Google OAuth linking and unlinking.

## Key Files and Symbols
- `apps/web/src/modules/account/account-deletion.tsx`: UI for account deletion.
- `apps/web/src/modules/account/google-link.tsx`: UI for managing Google authentication.
- `apps/web/src/modules/account/change-password-dialog.tsx`: UI for password changes.

## Interfaces and Dependencies
- Communicates with `/api/v1/auth/` endpoints.
- Depends on the application's global authentication context.

## Data and State
- Manages the local representation of the authenticated user's session.
- Handles UI states for account deletion previews and password change dialogs.

## Error Handling
- Provides UI feedback for authentication errors and invalid credential entries.