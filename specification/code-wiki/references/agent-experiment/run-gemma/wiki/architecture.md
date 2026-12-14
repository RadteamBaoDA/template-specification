# Architecture

## Purpose and Scope
This page describes the architectural structure of Umwelt-OS, detailing the interaction between backend modules and the web frontend.

## Components
- **Core Services**: Handles authentication, real-time messaging, and shared utilities.
- **Functional Modules**: Server-side logic for Goals, Tasks, and Connectors.
- **Web Client**: A React-based application providing the user interface.

## Dependencies
- The web client relies on the API endpoints provided by the core and module layers.

## Endpoints

### Authentication API
| Method | Path | Handler |
|---|---|---|
| POST | `/api/v1/auth/login` | `core/auth/routes.py` |
| GET | `/api/v1/auth/session` | `core/auth/routes.py` |
| POST | `/api/v1/auth/logout` | `core/auth/routes.py` |

### Goals API
| Method | Path | Handler |
|---|---|---|
| GET | `/api/v1/tasks` | `modules/tasks/routes.py` |

## Data and Persistence
Data is managed through a modular service layer, with persistence handled by backend services.

## Cross-cutting Concerns
- Authentication and authorization are enforced across API routes.
- Real-time updates are handled via dedicated service components.