# Goals Server Module

## Purpose and Scope

`modules/goals/` stores owner goals with a revision counter, milestone lists, linked entity IDs and an accepted-proposal history. It also accepts a plan proposal and creates the proposal's tasks through the tasks module. The module docstring says milestones keep their task IDs as history, and that completion follows the live task.
Sources: [modules/goals/public.py:1-6](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1-L6)

## Responsibilities

- Lists goals with an optional status filter, a text search, a limit of 1 to 100 (default 50), and a cursor.
  Sources: [modules/goals/routes.py:62-83](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L62-L83)
- Creates, reads, updates and deletes goals. Update and delete require the current revision; a mismatch returns a `stale_revision` conflict.
  Sources: [modules/goals/public.py:637-726](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L637-L726); [modules/goals/public.py:794-836](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L794-L836)
- Accepts a plan proposal once per `proposal_id`. A repeat with the same content replays the stored result. A repeat with different content returns `idempotency_key_reused`.
  Sources: [modules/goals/public.py:1036-1064](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1036-L1064); [modules/goals/public.py:851-891](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L851-L891)
- Computes progress from milestones unless `manual_progress` is set. Each completed milestone counts as an equal share, rounded to one decimal place.
  Sources: [modules/goals/public.py:296-302](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L296-L302)
- Recomputes milestone completion from linked tasks: `reconcile_task_milestone` updates each affected goal once.
  Sources: [modules/goals/public.py:486-537](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L486-L537)

## Key Files and Symbols

| File | Symbols | Role | Source |
|---|---|---|---|
| `modules/goals/routes.py` | `router`, `list_goals`, `create_goal`, `get_goal`, `update_goal`, `delete_goal`, `accept_plan`, `_call` | HTTP routes and domain-to-HTTP error mapping | [modules/goals/routes.py:28-59](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L28-L59) |
| `modules/goals/public.py` | `create_goal`, `update_goal`, `get_goal`, `list_goals`, `delete_goal`, `accept_plan`, `_check_plan_bounds`, `_require_plan_acceptable`, `_create_plan_tasks_and_milestones` | Owner-facing goal operations | [modules/goals/public.py:540-592](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L540-L592); [modules/goals/public.py:894-1033](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L894-L1033) |
| `modules/goals/public.py` | `GoalConflict`, `GoalMissing` | Domain exceptions | [modules/goals/public.py:282-293](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L282-L293) |
| `modules/goals/models.py` | `Goal` | SQLAlchemy model for the `goals` table | [modules/goals/models.py:30-112](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/models.py#L30-L112) |
| `modules/goals/public.py` | `export_page`, `validate_export_fences` | Owner export with per-record digests | [modules/goals/public.py:161-279](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L161-L279) |
| `modules/goals/public.py` | `list_deadlines_within` | Due-goal query for the automations sweep | [modules/goals/public.py:1221-1256](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1221-L1256) |

## Interfaces and Dependencies

- Every goal route depends on `module_dependency("goals")`, set on the router.
  Sources: [modules/goals/routes.py:28-30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L28-L30)
- Goal routes take the workspace context from `require_workspace_observer_read` for reads and `require_workspace_write` for writes.
  Sources: [modules/goals/routes.py:12-35](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L12-L35)
- Goal code imports the tasks module inside functions. Examples: task completion reads in `_task_rows_for_goal`, and task-link checks in `_resolve_milestone_update`.
  Sources: [modules/goals/public.py:460-470](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L460-L470); [modules/goals/public.py:609-623](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L609-L623)
- Deleting a goal calls `tasks.detach_goal_tasks` before the goal row is deleted.
  Sources: [modules/goals/public.py:821-829](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L821-L829)
- Entity references go through `modules.knowledge.entities.public`.
  Sources: [modules/goals/public.py:365-378](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L365-L378)
- Writes use `commit_with_replay` from `core.realtime` and the workspace admission helper `admit_scope`.
  Sources: [modules/goals/public.py:32-33](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L32-L33); [modules/goals/public.py:88-111](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L88-L111)

## Data and State

- The `goals` table stores title, description, desired outcome, deadline, progress, `manual_progress`, status, and three JSONB arrays: `milestones`, `entity_ids` and `accepted_proposals`.
  Sources: [modules/goals/models.py:40-112](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/models.py#L40-L112)
- Check constraints limit status to `active`, `completed`, `paused` and `cancelled`, and bound `milestones` and `entity_ids` to 100 items each. `accepted_proposals` is bounded to 1000 items.
  Sources: [modules/goals/models.py:42-68](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/models.py#L42-L68)
- Each accepted proposal stores a `proposal_id`, a SHA-256 `content_hash`, its `task_ids`, its `milestone_ids` and `accepted_goal_revision`.
  Sources: [modules/goals/public.py:1093-1101](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1093-L1101); [modules/goals/public.py:839-848](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L839-L848)
- Accepting a plan creates tasks through `create_task_in_uow` with deterministic IDs derived from the goal, the proposal and the task index.
  Sources: [modules/goals/public.py:942-1005](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L942-L1005); [modules/tasks/public.py:410-426](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L410-L426)

## Error Handling

- Missing goal: `GoalMissing` becomes 404 `goal_not_found`.
  Sources: [modules/goals/routes.py:42-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L42-L46)
- `GoalConflict` becomes 409. The body carries `current_revision` when the conflict has one.
  Sources: [modules/goals/routes.py:47-54](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L47-L54)
- A `ValueError` becomes 422 `invalid_goal_request`.
  Sources: [modules/goals/routes.py:55-59](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L55-L59)
- Plan acceptance returns `goal_inactive` for a goal that is not active, and `stale_revision` when `expected_revision` differs from the goal revision.
  Sources: [modules/goals/public.py:1016-1025](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1016-L1025)
- A revision at the safe integer limit returns `revision_exhausted`.
  Sources: [modules/goals/public.py:1026-1031](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1026-L1031)
