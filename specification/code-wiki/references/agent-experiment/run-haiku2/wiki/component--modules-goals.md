# Goals Server Module

## Purpose and Scope

This page covers `modules/goals/` on the server: owner goals, milestones, progress, and the acceptance of plan proposals into tasks and milestones. The module descriptor declares it as tracking strategic goals, milestones, and approved plan execution.
Sources: [modules/goals/descriptor.py:12-15](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/descriptor.py#L12-L15)

## Responsibilities

- Goal CRUD under `/api/v1/goals`, with revision checks on update and delete.
  Sources: [modules/goals/routes.py:62-163](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L62-L163)
- Plan acceptance through `POST /api/v1/goals/{goal_id}/accept-plan`, which creates the proposal's tasks and milestones in one unit of work.
  Sources: [modules/goals/routes.py:166-185](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L166-L185)
- Progress: the goal recomputes progress from milestone completion unless `manual_progress` is set.
  Sources: [modules/goals/public.py:296-302](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L296-L302); [modules/goals/public.py:479-482](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L479-L482)
- Agent tools for list, get, create, update, and delete.
  Sources: [modules/goals/tools.py:189-241](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/tools.py#L189-L241)
- Export pages and fences, and a deadline lookup for the due sweep.
  Sources: [modules/goals/public.py:161-279](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L161-L279); [modules/goals/public.py:1221-1256](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1221-L1256)

## Key Files and Symbols

- `routes.py`: router prefix `/api/v1/goals`, dependency on `module_dependency("goals")`, six route handlers. `_call` maps `GoalMissing` to 404, `GoalConflict` to 409, and `ValueError` to 422.
  Sources: [modules/goals/routes.py:28-59](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L28-L59)
- `public.py` exported contract: `list_goals`, `get_goal`, `create_goal`, `update_goal`, `delete_goal`, `accept_plan`, `export_page`, `validate_export_fences`, `require_active_goal_link`, `lock_owned_goal_links`, `reconcile_task_milestone`, `list_deadlines_within`, `GoalService`, and the exceptions `GoalConflict` and `GoalMissing`.
  Sources: [modules/goals/public.py:282-293](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L282-L293); [modules/goals/public.py:383-450](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L383-L450); [modules/goals/public.py:486-537](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L486-L537); [modules/goals/public.py:540-1123](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L540-L1123); [modules/goals/public.py:1126-1256](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1126-L1256)
- `models.py`: `Goal` table. Status values are `active`, `completed`, `paused`, and `cancelled`. Progress is constrained to 0.0 through 100.0. Milestones, entity IDs, and accepted proposals are JSONB arrays with a 100-item bound on milestones and entity IDs and a 1000-item bound on accepted proposals.
  Sources: [modules/goals/models.py:30-84](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/models.py#L30-L84)
- `schemas.py`: `GoalCreate`, `GoalUpdate`, `GoalRead`, `GoalFilter`, `GoalPage`, `MilestoneSchema`, `TaskProposal`, `ProposalMilestone`, `PlanProposal`, `PlanAcceptanceResult`, and the export DTOs.
  Sources: [modules/goals/schemas.py:12-278](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/schemas.py#L12-L278)
- `tools.py`: the agent tool registry. Reads are `goals.list` and `goals.get`. Writes are `goals.create`, `goals.update`, and `goals.delete`, each wrapped by `run_approved_write`. Proposal acceptance is not a tool.
  Sources: [modules/goals/tools.py:1-4](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/tools.py#L1-L4); [modules/goals/tools.py:87-104](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/tools.py#L87-L104); [modules/goals/tools.py:156-253](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/tools.py#L156-L253)
- `seed.py`: `GOAL_SEEDS` holds two fictional goals, "Catalogue Orchard Lanterns" and "Village Paper Boat Workshop". `ensure_demo_goals` adds missing rows and flushes without committing.
  Sources: [modules/goals/seed.py:40-101](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/seed.py#L40-L101); [modules/goals/seed.py:104-158](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/seed.py#L104-L158)
- `erasure.py`: registers the table `goals`.
  Sources: [modules/goals/erasure.py:12-14](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/erasure.py#L12-L14)
- `descriptor.py`: dependency on `tasks`; optional dependencies `agents` and `knowledge.entities`; erasure order 60.
  Sources: [modules/goals/descriptor.py:12-42](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/descriptor.py#L12-L42)

## Interfaces and Dependencies

- The goals module calls the tasks public contract for entity validation, linked-task completion, and task creation inside the same unit of work.
  Sources: [modules/goals/public.py:462-470](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L462-L470); [modules/goals/public.py:552-562](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L552-L562); [modules/goals/public.py:956-980](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L956-L980)
- Writes go through the workspace admission helper. Entity references are checked through the tasks contract, which calls the knowledge entities public contract.
  Sources: [modules/goals/public.py:33-111](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L33-L111); [modules/goals/public.py:692-700](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L692-L700); [modules/tasks/public.py:340-365](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L340-L365)
- Commits go through the realtime helper `commit_with_replay`.
  Sources: [modules/goals/public.py:582-588](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L582-L588)

## Data and State

- Accepting a plan is idempotent per `proposal_id`. The goal stores a manifest with the SHA-256 content hash, the task IDs, the milestone IDs, and the revision after acceptance. A repeated ID with different content raises `idempotency_key_reused`.
  Sources: [modules/goals/public.py:839-848](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L839-L848); [modules/goals/public.py:851-891](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L851-L891); [modules/goals/public.py:1094-1102](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1094-L1102)
- Task IDs for accepted proposals are derived with `uuid5` from the goal ID, the proposal ID, and the task index.
  Sources: [modules/goals/public.py:942-981](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L942-L981); [modules/tasks/public.py:410-426](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L410-L426)
- Goal row lock is taken before task rows; lock order is goal first, then task.
  Sources: [modules/goals/public.py:383-402](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L383-L402); [modules/tasks/public.py:368-387](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/tasks/public.py#L368-L387)
- Deletion of a goal first detaches linked tasks through the tasks contract, then deletes the goal row.
  Sources: [modules/goals/public.py:821-836](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L821-L836)

## Error Handling

- Stale revision: `GoalConflict("stale_revision")` with the current revision. Exhausted revision counter: `revision_exhausted`.
  Sources: [modules/goals/public.py:656-667](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L656-L667); [modules/goals/public.py:1016-1031](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1016-L1031)
- Accepting a plan on an inactive goal: `goal_inactive`. Acceptance with a stale `expected_revision`: `stale_revision`.
  Sources: [modules/goals/public.py:1016-1025](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L1016-L1025)
- Repeated milestone ID in a proposal: `milestone_id_conflict`.
  Sources: [modules/goals/public.py:926-938](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/public.py#L926-L938)
- Route mapping: `GoalMissing` returns 404 with `goal_not_found`; `GoalConflict` returns 409 with its code; `ValueError` returns 422 with `invalid_goal_request`.
  Sources: [modules/goals/routes.py:38-59](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/modules/goals/routes.py#L38-L59)
</content>
