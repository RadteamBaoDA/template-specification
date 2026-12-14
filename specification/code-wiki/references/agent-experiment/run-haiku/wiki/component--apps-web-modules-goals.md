# Web Goals Feature

## Purpose and Scope

`apps/web/src/modules/goals/` is the browser side of goals. It holds the REST client for `/api/v1/goals`, a goal list, a goal form, a goal detail view and a plan-proposal review view. Its public entry file exports the components.
Sources: [apps/web/src/modules/goals/index.ts:1-6](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/index.ts#L1-L6)

## Responsibilities

- Lists goals with optional status, search, limit and cursor parameters. Each request builds its query string from the filter.
  Sources: [apps/web/src/modules/goals/api.ts:4-14](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L4-L14)
- Reads a list of explicit goal IDs. It takes at most 100 unique IDs and fetches them four at a time. A 404 is reported as `missing`, not as an error.
  Sources: [apps/web/src/modules/goals/api.ts:21-40](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L21-L40)
- Creates, updates, deletes and accepts plans for goals through the client functions `createGoal`, `updateGoal`, `deleteGoal` and `acceptPlan`.
  Sources: [apps/web/src/modules/goals/api.ts:42-87](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L42-L87)
- Renders each goal as a card with the title, the localized status, a summary line, and a progress bar.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:13-50](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L13-L50)

## Key Files and Symbols

| File | Symbols | Role | Source |
|---|---|---|---|
| `api.ts` | `fetchGoals`, `getGoal`, `fetchGoalsByIds`, `createGoal`, `updateGoal`, `deleteGoal`, `acceptPlan` | Goal REST client | [apps/web/src/modules/goals/api.ts:1-87](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L1-L87) |
| `goal-list.tsx` | `GoalCard`, `GoalList` | List of goal cards with pagination and explicit-ID mode | [apps/web/src/modules/goals/goal-list.tsx:13-150](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L13-L150) |
| `index.ts` | exports | Public surface | [apps/web/src/modules/goals/index.ts:2-5](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/index.ts#L2-L5) |

The same index file also exports `GoalDetail`, `GoalForm` and `ProposalReview`.
Sources: [apps/web/src/modules/goals/index.ts:3-5](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/index.ts#L3-L5)

## Interfaces and Dependencies

- Client routes: `GET /api/v1/goals`, `GET /api/v1/goals/{id}`, `POST /api/v1/goals`, `PATCH /api/v1/goals/{id}`, `DELETE /api/v1/goals/{id}?expected_revision=...`, and `POST /api/v1/goals/{id}/accept-plan`.
  Sources: [apps/web/src/modules/goals/api.ts:13](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L13); [apps/web/src/modules/goals/api.ts:18](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L18); [apps/web/src/modules/goals/api.ts:44](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L44); [apps/web/src/modules/goals/api.ts:56](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L56); [apps/web/src/modules/goals/api.ts:69](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L69); [apps/web/src/modules/goals/api.ts:79](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L79)
- Writes pass the CSRF token through `csrfHeaders` from `@/core/api`.
  Sources: [apps/web/src/modules/goals/api.ts:1](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L1); [apps/web/src/modules/goals/api.ts:46-49](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L46-L49)
- The list uses the `taskGoal` translation namespace.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:15](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L15)
- The list imports the goal CSS file `goal-skin.css`.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:11](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L11)

## Data and State

- `GoalCard` shows `goal.milestones.length` in its summary and clamps the progress bar width to 0 through 100.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:37-41](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L37-L41)
- The list is built with `useInfiniteQuery`, which pages through owner goal pages.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:3](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L3); [apps/web/src/modules/goals/goal-list.tsx:146-150](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L146-L150)

## Error Handling

- A failed list load shows `goal.loadFailed` and a retry button.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:77-84](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L77-L84)
- Missing goal IDs are listed in a status line with `missing.goalIds`. IDs beyond the limit of 100 are reported with `selectedIdsTruncated`.
  Sources: [apps/web/src/modules/goals/goal-list.tsx:85-94](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/goal-list.tsx#L85-L94); [apps/web/src/modules/goals/api.ts:23](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L23)
- Any error other than 404 while reading IDs is rethrown.
  Sources: [apps/web/src/modules/goals/api.ts:31-34](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/goals/api.ts#L31-L34)
