# Core Authentication and Session Layer

## Purpose and Scope
The Core Authentication and Session Layer handles user identity, session management, and account-related lifecycle events such as deletion and reauthentication.

## Responsibilities
- Managing user sessions and authentication state.
- Providing mechanisms for user login and logout.
- Handling account deletion requests and previews.
- Managing Google OAuth integration and linking/unlinking.
- Facilitating password changes and reauthentication.

## Key Files and Symbols
- `core/auth/routes.py`: Defines the API endpoints for authentication and session management.
- `core/auth/deletion_routes.py`: Handles the account deletion workflow, including previews and finalization.
- `core/auth/dependencies.py`: Provides core dependencies like `_current_session`.
- `core/auth/public.py`: Contains public-facing functions such as `lock_account_admission`.

## Interfaces and Dependencies
- Depends on session management utilities to validate incoming requests.
- Integrates with Google OAuth for external identity provider support.

## Data and State
- Maintains session state for authenticated users.
- Manages account deletion status and blockers.

## Error Handling
- Handles authentication failures and session expiration.
- Manages errors related to account deletion blockers.