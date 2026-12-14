# Tasks Server Module

## Purpose and Scope

`modules/tasks/` stores owner tasks with status, date-only or instant due values, an optional goal link, entity IDs, and a revision counter. A delete sets a tombstone, so accepted-plan task IDs stay replayable. The module docstring says writes are owner-scoped and revision-fenced.
Sources: [modules/tasks/public.py:1-8](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L1-L8); [modules/tasks/models.py:26-34](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L26-L34)

## Responsibilities

- Lists tasks with a named view, status, goal, entity, date and text filters, and a cursor. The default time zone is `Asia/Ho_Chi_Minh`.
  Sources: [modules/tasks/routes.py:63-115](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L63-L115); [modules/tasks/routes.py:78](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L78)
- Defines the views. `today` and `upcoming` exclude `done` and `cancelled` tasks. `completed` means status `done`.
  Sources: [modules/tasks/public.py:687-711](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L687-L711)
- Creates, reads, updates and soft-deletes tasks. Update and delete require the current revision.
  Sources: [modules/tasks/public.py:448-484](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L448-L484); [modules/tasks/public.py:569-665](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L569-L665); [modules/tasks/public.py:776-853](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L776-L853)
- Sets `completed_at` when a task becomes `done`, and clears it for any other status.
  Sources: [modules/tasks/public.py:515-522](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L515-L522)
- Reports linked-task completion to the goals module. A task counts as complete when its status is `done` and `completed_at` is set.
  Sources: [modules/tasks/public.py:902-928](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L902-L928)
- Lists tasks due within a window for the automations sweep: `list_due_within`.
  Sources: [modules/tasks/public.py:1075-1119](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L1075-L1119)

## Key Files and Symbols

| File | Symbols | Role | Source |
|---|---|---|---|
| `modules/tasks/routes.py` | `router`, `list_tasks`, `create_task`, `get_task`, `update_task`, `delete_task`, `_call` | HTTP routes and error mapping | [modules/tasks/routes.py:29-60](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L29-L60) |
| `modules/tasks/public.py` | `create_task_in_uow`, `create_task`, `update_task`, `get_task`, `list_tasks`, `delete_task`, `accepted_task_results` | Owner-facing task operations | [modules/tasks/public.py:390-484](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L390-L484); [modules/tasks/public.py:856-899](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L856-L899) |
| `modules/tasks/public.py` | `detach_goal_tasks`, `validate_linked_tasks`, `linked_task_completion` | Goal-link contracts used by the goals module | [modules/tasks/public.py:902-994](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L902-L994) |
| `modules/tasks/public.py` | `TaskConflict`, `TaskMissing` | Domain exceptions | [modules/tasks/public.py:265-276](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L265-L276) |
| `modules/tasks/models.py` | `Task` | SQLAlchemy model for the `tasks` table | [modules/tasks/models.py:26-106](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L26-L106) |

## Interfaces and Dependencies

- Every task route depends on `module_dependency("tasks")`, set on the router.
  Sources: [modules/tasks/routes.py:29-31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L29-L31)
- Task writes check the goal link through `goals.require_active_goal_link`, and lock goals first through `lock_owned_goal_links`.
  Sources: [modules/tasks/public.py:612-620](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L612-L620); [modules/tasks/public.py:368-387](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L368-L387)
- Goal reconciliation runs in the same transaction as the task write, through `goal_public.reconcile_task_milestone`.
  Sources: [modules/tasks/public.py:641-652](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L641-L652)
- Entity references are validated and locked through `modules.knowledge.entities.public`.
  Sources: [modules/tasks/public.py:340-365](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L340-L365)
- Writes use `commit_with_replay` from `core.realtime` and `admit_scope` from `core.workspaces.admission`.
  Sources: [modules/tasks/public.py:36-37](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L36-L37)

## Data and State

- The `tasks` table has check constraints for six statuses: `inbox`, `todo`, `in_progress`, `blocked`, `done` and `cancelled`. It also enforces that at most one of `due_date` and `due_at` is set, and that `completed_at` is set exactly when the status is `done`.
  Sources: [modules/tasks/models.py:37-49](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L37-L49)
- `goal_id` is a foreign key to `goals` with `ON DELETE SET NULL`. A composite foreign key on the workspace and goal keeps the link inside one workspace.
  Sources: [modules/tasks/models.py:70-78](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L70-L78); [modules/tasks/models.py:95-97](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L95-L97)
- Soft delete sets `deleted_at`. Status and `completed_at` are kept.
  Sources: [modules/tasks/public.py:829-832](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L829-L832)

## Error Handling

- Missing task: `TaskMissing` becomes 404 `task_not_found`.
  Sources: [modules/tasks/routes.py:43-47](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L43-L47)
- `TaskConflict` becomes 409, with `current_revision` in the body when present.
  Sources: [modules/tasks/routes.py:48-55](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L48-L55)
- A `ValueError` becomes 422 `invalid_task_request`. A list query with invalid filters also returns 422.
  Sources: [modules/tasks/routes.py:56-60](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L56-L60); [modules/tasks/routes.py:99-107](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L99-L107)
- A stale update returns `stale_revision`. An update whose goal link changed during the request also returns `stale_revision`.
  Sources: [modules/tasks/public.py:548-566](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L548-L566)
