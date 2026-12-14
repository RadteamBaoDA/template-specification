# Web Tasks Feature

## Purpose and Scope

`apps/web/src/modules/tasks/` is the browser side of tasks. It holds the REST client for `/api/v1/tasks`, a task list with named views, a task detail view and a task form. Its public entry file exports the components.
Sources: [apps/web/src/modules/tasks/index.ts:1-5](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/index.ts#L1-L5)

## Responsibilities

- Builds the task query string from a fixed list of filter keys, in wire order. Empty values are left out.
  Sources: [apps/web/src/modules/tasks/api.ts:4-30](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L4-L30)
- Reads a list of explicit task IDs. It takes at most 100 unique IDs and fetches them four at a time. A 404 is reported as `missing`.
  Sources: [apps/web/src/modules/tasks/api.ts:37-56](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L37-L56)
- Creates, updates and deletes tasks. The update call sends a `TaskUpdate` body. The delete call sends `expected_revision` in the query string.
  Sources: [apps/web/src/modules/tasks/api.ts:58-91](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L58-L91)
- Offers six views: `inbox`, `today`, `upcoming`, `blocked`, `completed` and `all`.
  Sources: [apps/web/src/modules/tasks/task-list.tsx:18](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/task-list.tsx#L18); [apps/web/src/modules/tasks/types.ts:6](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/types.ts#L6)
- Applies the selected view on the client when the list is built from explicit IDs. The server cannot apply the view in that mode.
  Sources: [apps/web/src/modules/tasks/task-list.tsx:44-60](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/task-list.tsx#L44-L60)

## Key Files and Symbols

| File | Symbols | Role | Source |
|---|---|---|---|
| `api.ts` | `fetchTasks`, `getTask`, `fetchTasksByIds`, `createTask`, `updateTask`, `deleteTask` | Task REST client | [apps/web/src/modules/tasks/api.ts:1-91](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L1-L91) |
| `task-list.tsx` | `TaskList`, `TaskViewSelect` | Task list with a view selector | [apps/web/src/modules/tasks/task-list.tsx:83-120](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/task-list.tsx#L83-L120) |
| `index.ts` | exports | Public surface | [apps/web/src/modules/tasks/index.ts:2-4](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/index.ts#L2-L4) |

The index also exports `TaskDetail` and `TaskForm`.
Sources: [apps/web/src/modules/tasks/index.ts:3-4](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/index.ts#L3-L4)

## Interfaces and Dependencies

- Client routes: `GET /api/v1/tasks`, `GET /api/v1/tasks/{id}`, `POST /api/v1/tasks`, `PATCH /api/v1/tasks/{id}` and `DELETE /api/v1/tasks/{id}?expected_revision=...`.
  Sources: [apps/web/src/modules/tasks/api.ts:29](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L29); [apps/web/src/modules/tasks/api.ts:34](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L34); [apps/web/src/modules/tasks/api.ts:60](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L60); [apps/web/src/modules/tasks/api.ts:72](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L72); [apps/web/src/modules/tasks/api.ts:85](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L85)
- The list imports `useDisplayPreferences`, `useWorkspace`, `getDateTimeFormat` and `ownerFailureKey`, plus the task client functions `fetchTasks`, `fetchTasksByIds`, `getTask` and `updateTask`.
  Sources: [apps/web/src/modules/tasks/task-list.tsx:6-15](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/task-list.tsx#L6-L15)
- The list props accept a `csrfToken`, optional explicit `ids`, and keyword `filters`.
  Sources: [apps/web/src/modules/tasks/task-list.tsx:71-80](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/task-list.tsx#L71-L80)

## Data and State

- `calendarDay` converts an instant to a `YYYY-MM-DD` day in a given IANA time zone.
  Sources: [apps/web/src/modules/tasks/task-list.tsx:20-27](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/task-list.tsx#L20-L27)
- `matchesKeywords` filters by title and description, case-insensitively. A task must contain every include word and none of the exclude words.
  Sources: [apps/web/src/modules/tasks/task-list.tsx:62-69](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/task-list.tsx#L62-L69)

## Error Handling

- A 404 from a single-task read marks that ID as `missing`. Other errors are rethrown.
  Sources: [apps/web/src/modules/tasks/api.ts:44-51](https://github.com/RadteamBaoDA/Umwelt-OS/blob/31d120c/apps/web/src/modules/tasks/api.ts#L44-L51)
