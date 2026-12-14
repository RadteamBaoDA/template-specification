# Tasks Server Module

## Purpose and Scope

This page covers `modules/tasks/` on the server: owner tasks, due dates, statuses, optimistic revisions, and the public contracts that goals and agents use. The module descriptor describes it as managing actionable tasks, due dates, statuses, and optimistic revisions.
Sources: [modules/tasks/descriptor.py:12-15](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/descriptor.py#L12-L15)

## Responsibilities

- Task REST routes under `/api/v1/tasks`: list, create, get, update, and delete.
  Sources: [modules/tasks/routes.py:29-31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L29-L31); [modules/tasks/routes.py:63-195](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L63-L195)
- Named list views: `inbox`, `today`, `upcoming`, `blocked`, `completed`, and `all`.
  Sources: [modules/tasks/schemas.py:10](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/schemas.py#L10); [modules/tasks/public.py:687-711](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L687-L711)
- Agent tools: `tasks.list` reads; `tasks.create`, `tasks.update`, `tasks.complete`, and `tasks.delete` write, each through the approved-write lifecycle.
  Sources: [modules/tasks/tools.py:135-234](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/tools.py#L135-L234); [modules/tasks/tools.py:54-71](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/tools.py#L54-L71)
- Public contracts for goals and the agent layer: create inside a caller's unit of work, linked-completion lookup, accepted-task replay, export pages, and the due-window query.
  Sources: [modules/tasks/public.py:390-445](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L390-L445); [modules/tasks/public.py:902-928](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L902-L928); [modules/tasks/public.py:856-899](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L856-L899); [modules/tasks/public.py:142-208](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L142-L208); [modules/tasks/public.py:1075-1119](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L1075-L1119)
- Demo task seed rows and the erasure table registration.
  Sources: [modules/tasks/seed.py:39-150](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/seed.py#L39-L150); [modules/tasks/erasure.py:12-14](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/erasure.py#L12-L14)

## Key Files and Symbols

- `routes.py`: router with prefix `/api/v1/tasks` and five handlers. `_call` maps `TaskMissing` to 404 `task_not_found`, `TaskConflict` to 409 with the conflict code and `current_revision`, and `ValueError` to 422.
  Sources: [modules/tasks/routes.py:29-60](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L29-L60)
- `list` filters: `view`, `status`, `goal_id`, `entity_id`, date and instant ranges, `q`, `timezone` (default `Asia/Ho_Chi_Minh`), `limit` (1 to 100, default 50), and `cursor`.
  Sources: [modules/tasks/routes.py:63-81](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L63-L81)
- `public.py` exported functions: `list_tasks`, `get_task`, `create_task`, `create_task_in_uow`, `update_task`, `delete_task`, `accepted_task_results`, `linked_task_completion`, `validate_linked_tasks`, `detach_goal_tasks`, `validate_entity_references_for_write`, `list_due_within`, the `TaskService` class, and the exceptions `TaskConflict` and `TaskMissing`.
  Sources: [modules/tasks/public.py:265-276](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L265-L276); [modules/tasks/public.py:340-365](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L340-L365); [modules/tasks/public.py:390-484](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L390-L484); [modules/tasks/public.py:569-773](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L569-L773); [modules/tasks/public.py:776-1119](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L776-L1119)
- `models.py`: the `Task` table. Status check constraint lists the six statuses. Revision is between 1 and 9007199254740991. `due_date` and `due_at` cannot both be set. Completion timestamp must be present exactly when status is `done`. `entity_ids` is a JSONB array of at most 100 items. Foreign keys include `goal_id` to `goals`, deferred.
  Sources: [modules/tasks/models.py:26-81](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L26-L81); [modules/tasks/models.py:83-106](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L83-L106)
- `schemas.py`: `TaskCreate` (title 1 to 500 characters, description up to 10000, due fields, `goal_id`, up to 100 unique entity IDs), `TaskUpdate` (partial patch with required `expected_revision`), `TaskRead`, `TaskFilter`, `TaskPage`, and export DTOs.
  Sources: [modules/tasks/schemas.py:9-176](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/schemas.py#L9-L176)
- `tools.py`: tool definitions with descriptions and permissions `tasks.read` and `tasks.write`. Arguments are validated as models; write results are a small `accepted`, `status_code`, `result_reference` object.
  Sources: [modules/tasks/tools.py:15-40](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/tools.py#L15-L40); [modules/tasks/tools.py:138-166](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/tools.py#L138-L166)
- `seed.py`: `TASK_SEEDS` has seven fictional tasks. `ensure_demo_tasks` adds rows whose IDs are derived from the workspace and flushes without committing.
  Sources: [modules/tasks/seed.py:39-103](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/seed.py#L39-L103); [modules/tasks/seed.py:106-150](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/seed.py#L106-L150)
- `erasure.py`: table `tasks`. `descriptor.py`: erasure order 200, no required dependencies, optional `agents`, `goals`, and `knowledge.entities`.
  Sources: [modules/tasks/erasure.py:12-14](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/erasure.py#L12-L14); [modules/tasks/descriptor.py:12-38](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/descriptor.py#L12-L38)

## Interfaces and Dependencies

- Goal links are checked by the goals contract: the goal must be active and belong to the task's workspace.
  Sources: [modules/tasks/public.py:329-337](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L329-L337); [modules/goals/public.py:405-421](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L405-L421)
- Creating a task with a goal locks the goal first and then reconciles that goal's milestone state in the same transaction.
  Sources: [modules/tasks/public.py:459-474](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L459-L474)
- Entity references are resolved through the knowledge entities contract. Missing or unwriteable references raise `ValueError`.
  Sources: [modules/tasks/public.py:340-365](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L340-L365); [modules/tasks/public.py:284-310](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L284-L310)
- `list_due_within` is documented as the input of the automations due sweep. It returns task ID, status, due marker, hours until due, and goal ID.
  Sources: [modules/tasks/public.py:1075-1119](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L1075-L1119)

## Data and State

- Status values: `inbox`, `todo`, `in_progress`, `blocked`, `done`, `cancelled`.
  Sources: [modules/tasks/schemas.py:9](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/schemas.py#L9); [modules/tasks/models.py:38-41](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/models.py#L38-L41)
- Setting status to `done` stores `completed_at` (the explicit value when supplied, otherwise the existing value or now). Any other status clears it.
  Sources: [modules/tasks/public.py:515-522](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L515-L522)
- Deletion is soft: `deleted_at` is set, and status and `completed_at` are kept. Each write increments `revision`.
  Sources: [modules/tasks/public.py:829-832](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L829-L832); [modules/tasks/public.py:639](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L639)
- Default list ordering is `created_at` descending, then `id` descending. Pagination uses an encoded cursor of that pair.
  Sources: [modules/tasks/public.py:754-762](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L754-L762)
- The `today` view includes tasks due on the owner's local day, or with a due instant inside that day. The `upcoming` view includes later due dates. Both exclude `done` and `cancelled`.
  Sources: [modules/tasks/public.py:697-706](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L697-L706)
- Revision ceiling `MAX_REVISION` is 9007199254740991. Reaching it raises `revision_exhausted`.
  Sources: [modules/tasks/public.py:117](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L117); [modules/tasks/public.py:561-566](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L561-L566)

## Error Handling

- Stale revision: `TaskConflict("stale_revision")` with the current revision. A goal link changed during the update raises the same code.
  Sources: [modules/tasks/public.py:548-560](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L548-L560)
- Missing or foreign task: `TaskMissing`, which the route maps to 404.
  Sources: [modules/tasks/public.py:599-600](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L599-L600); [modules/tasks/routes.py:43-47](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/routes.py#L43-L47)
- Validation: both due fields in one patch, a title set to null, and `completed_at` on a task that is not `done` raise `ValueError`.
  Sources: [modules/tasks/public.py:613-629](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L613-L629); [modules/tasks/schemas.py:67-82](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/schemas.py#L67-L82)
</content>
