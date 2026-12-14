# Web Goals Feature

## Purpose and Scope

This page covers `apps/web/src/modules/goals/`: the goal list, goal detail and edit form, the proposal review screen, and the browser API client for `/api/v1/goals`. The module index re-exports the public API types and four components.
Sources: [apps/web/src/modules/goals/index.ts:1-6](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/index.ts#L1-L6)

## Responsibilities

- List owner goals, one cursor page at a time, or the goals named by explicit IDs.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:146-243](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L146-L243)
- Show one goal with its summary, milestones, and progress. Toggle unlinked milestones, edit the goal, and delete it after confirmation.
  Sources: [apps/web/src/modules/goals/goal-detail.tsx:506-577](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L506-L577)
- Create or edit a goal, including manual progress and milestones.
  Sources: [apps/web/src/modules/goals/goal-form.tsx:333-435](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-form.tsx#L333-L435)
- Review a plan proposal and accept it after a confirmation step.
  Sources: [apps/web/src/modules/goals/proposal-review.tsx:339-436](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L339-L436)

## Key Files and Symbols

- `api.ts`: `fetchGoals`, `getGoal`, `fetchGoalsByIds` (four requests at a time, at most 100 IDs), `createGoal`, `updateGoal`, `deleteGoal`, and `acceptPlan`.
  Sources: [apps/web/src/modules/goals/api.ts:1-87](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L1-L87)
- `goal-list.tsx`: `GoalList` and the internal `GoalCard`, `GoalListNotices`, and `GoalPager`. A card shows the title, status label, a summary line, a progress bar, and an ASCII bar for the terminal skin.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:14-50](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L14-L50); [apps/web/src/modules/goals/goal-list.tsx:56-142](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L56-L142)
- `goal-detail.tsx`: `GoalDetail` with `MilestoneList`, `DeleteGoalDialog`, `GoalDetailHeader`, `GoalSummary`, `GoalActions`, `GoalReadView`, and `GoalDeleteError`.
  Sources: [apps/web/src/modules/goals/goal-detail.tsx:29-232](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L29-L232); [apps/web/src/modules/goals/goal-detail.tsx:485-577](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L485-L577)
- `goal-form.tsx`: `GoalForm` with `GoalFields` (title, description, desired outcome, deadline, entity IDs, status, manual progress and value), `MilestoneEditor`, and `GoalSaveError`.
  Sources: [apps/web/src/modules/goals/goal-form.tsx:24-231](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-form.tsx#L24-L231)
- `proposal-review.tsx`: `ProposalReview` with `ProposalMilestones`, `ProposalTasks`, `AcceptanceReceipt`, `AcceptError`, and `ConfirmAcceptDialog`.
  Sources: [apps/web/src/modules/goals/proposal-review.tsx:22-96](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L22-L96); [apps/web/src/modules/goals/proposal-review.tsx:98-222](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L98-L222)
- `goal-current-review.tsx`: `CurrentGoalReview` shows the server's current goal and a button that adopts its revision.
  Sources: [apps/web/src/modules/goals/goal-current-review.tsx:8-31](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-current-review.tsx#L8-L31)
- `goal-progress-bar.ts`: `asciiProgressBar`, a 10-cell text bar with a clamped percentage.
  Sources: [apps/web/src/modules/goals/goal-progress-bar.ts:1-14](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-progress-bar.ts#L1-L14)
- `goal-skin.css`: hides the graphic progress bar and shows the ASCII bar when `html[data-skin='terminal']`.
  Sources: [apps/web/src/modules/goals/goal-skin.css:6-20](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-skin.css#L6-L20)
- `types.ts`: `Goal`, `Milestone`, `GoalCreate`, `GoalUpdate`, `TaskProposal`, `ProposalMilestone`, `PlanProposal`, `PlanAcceptanceResult`, `GoalFilter`, and `GoalPage`.
  Sources: [apps/web/src/modules/goals/types.ts:1-116](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/types.ts#L1-L116)
- `public-api.ts`: re-exports the `Goal`, `GoalStatus`, `Milestone`, and `PlanProposal` types.
  Sources: [apps/web/src/modules/goals/public-api.ts:3](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/public-api.ts#L3)

## Interfaces and Dependencies

- `api.ts` calls: `GET /api/v1/goals` with optional `status`, `q`, `limit`, `cursor`; `GET /api/v1/goals/{id}`; `POST /api/v1/goals`; `PATCH /api/v1/goals/{id}`; `DELETE /api/v1/goals/{id}?expected_revision=`; `POST /api/v1/goals/{id}/accept-plan`.
  Sources: [apps/web/src/modules/goals/api.ts:5-87](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L5-L87)
- Query keys: `['goals', ...]` for lists, `['goal', id]` for a single goal. `GoalList` uses an infinite query over `fetchGoals` or `fetchGoalsByIds`.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:168-187](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L168-L187)
- `GoalDetail` reads `getGoal` with the passed goal as initial data. Its milestone toggles call `updateGoal` with the current revision.
  Sources: [apps/web/src/modules/goals/goal-detail.tsx:326-329](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L326-L329); [apps/web/src/modules/goals/goal-detail.tsx:431-445](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L431-L445)
- `GoalDetail` reads the current workspace role through `useWorkspace` and disables edit and delete for administrator viewers.
  Sources: [apps/web/src/modules/goals/goal-detail.tsx:518](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L518); [apps/web/src/modules/goals/goal-detail.tsx:466-478](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L466-L478)
- Deleting a goal invalidates the `goals`, `tasks`, and `task` query keys.
  Sources: [apps/web/src/modules/goals/goal-detail.tsx:288-298](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L288-L298)
- `GoalForm` sends `expected_revision` on update and calls `createGoal` when there is no goal. A save invalidates the `goals` query key and sets the `goal` query data.
  Sources: [apps/web/src/modules/goals/goal-form.tsx:276-296](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-form.tsx#L276-L296)
- `ProposalReview` reads the live goal, and accepts the proposal through `acceptPlan`. Success invalidates the `goals` and `tasks` query keys and sets the `goal` data from the result.
  Sources: [apps/web/src/modules/goals/proposal-review.tsx:357-361](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L357-L361); [apps/web/src/modules/goals/proposal-review.tsx:262-273](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L262-L273)
- `goal-list.tsx` and `goal-detail.tsx` import shared helpers from `@/modules/shared` and `@/core/...`, which are outside this feature.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:3-11](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L3-L11); [apps/web/src/modules/goals/goal-detail.tsx:4-23](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L4-L23)

## Data and State

- Goal types match the server: `progress` is a number, `manual_progress` is a boolean, and each milestone carries an optional `task_id`.
  Sources: [apps/web/src/modules/goals/types.ts:19-34](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/types.ts#L19-L34)
- Milestones with a `task_id` are shown read-only, with an "open task" button. Their completion follows the task.
  Sources: [apps/web/src/modules/goals/goal-detail.tsx:50-59](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L50-L59); [apps/web/src/modules/goals/goal-form.tsx:43-46](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-form.tsx#L43-L46)
- New draft milestones get a client-generated `uuid7` ID.
  Sources: [apps/web/src/modules/goals/goal-form.tsx:326-329](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-form.tsx#L326-L329)
- The delete dialog is bound to a stored `{ id, revision, title }`. Confirmation stays disabled unless that intent still matches the live goal.
  Sources: [apps/web/src/modules/goals/goal-detail.tsx:90-151](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-detail.tsx#L90-L151)
- Proposal acceptance is enabled only when the proposal's `expected_revision` equals the live goal revision and the live goal was read successfully. The confirmation dialog repeats that check.
  Sources: [apps/web/src/modules/goals/proposal-review.tsx:146-154](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L146-L154); [apps/web/src/modules/goals/proposal-review.tsx:409-418](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L409-L418)
- A proposal task with both a date-only and an instant deadline, or an instant without an offset, blocks acceptance.
  Sources: [apps/web/src/modules/goals/proposal-review.tsx:303-309](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L303-L309)

## Error Handling

- Goal save conflict (409): the draft is kept, and the user can load the current goal and adopt its revision.
  Sources: [apps/web/src/modules/goals/goal-form.tsx:96-132](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-form.tsx#L96-L132); [apps/web/src/modules/goals/goal-form.tsx:417-431](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-form.tsx#L417-L431)
- Plan acceptance conflict (409): the proposal and draft stay visible, and the current goal can be loaded for review.
  Sources: [apps/web/src/modules/goals/proposal-review.tsx:99-144](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/proposal-review.tsx#L99-L144); [apps/web/locales/en-us/taskGoal.json:52](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/taskGoal.json#L52)
- A goal that the owner read reports as missing (404) shows `goal.ownerMissing`.
  Sources: [apps/web/src/modules/goals/api.ts:21-40](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L21-L40); [apps/web/locales/en-us/taskGoal.json:40](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/taskGoal.json#L40)
- Lists show `goal.loadFailed` with a retry button. Unknown IDs are listed as unavailable.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:77-88](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L77-L88); [apps/web/locales/en-us/taskGoal.json:28](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/taskGoal.json#L28)

## Strings

- Goal copy is in `taskGoal.json`: status labels (lines 29-32), summary (line 33), milestone copy (lines 123-137), and plan acceptance copy (lines 144-160).
  Sources: [apps/web/locales/en-us/taskGoal.json:29-33](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/taskGoal.json#L29-L33); [apps/web/locales/en-us/taskGoal.json:144-160](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/locales/en-us/taskGoal.json#L144-L160)
</content>