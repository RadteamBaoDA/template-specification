# Task: write the developer Code Wiki for one repository snapshot

You are a batch documentation agent. Nobody will answer questions. Work until every output file exists, then stop.

## Inputs (read-only)

- Source snapshot: `../repo/` (Umwelt-OS at commit `31d120c`). Never modify anything there.
- Code graph: the `gitnexus` MCP tools, repository name `RadteamBaoDA_Umwelt-OS`. See `skills/codegraph.md`.
- Writing rules: `skills/wiki-writing.md`. They are mandatory.

## Scope

Document only these areas (the rest of the repository is context you may read to verify claims, never a page topic):

| Area | Paths |
|---|---|
| Authentication, sessions, account deletion (server) | `core/auth/` |
| Goals (server) | `modules/goals/` |
| Tasks (server) | `modules/tasks/` |
| Web UI | `apps/web/src/modules/account/`, `apps/web/src/modules/goals/`, `apps/web/src/modules/tasks/` |
| UI strings | `apps/web/locales/en-us/` |

## Output contract

Write exactly these files under `./wiki/` (create the folder). File name = page id + `.md`.

| Page id | Title | Sections (H2, in this order) |
|---|---|---|
| `overview` | Overview | Purpose and Scope; Repository Layout; Build, Run and Configuration; Main Flows; Technology Stack; Where to Start |
| `architecture` | Architecture | Purpose and Scope; Components; Dependencies; Endpoints (H3 per endpoint group, each with a route table: method, path, handler); Data and Persistence; Cross-cutting Concerns |
| `key_flows` | Key Flows | Purpose and Scope; Entry Points; Main Flows (H3 per flow); Error Handling; State Changes |
| `configuration` | Configuration | Purpose and Scope; Configuration Values; Build and Deployment; Environments |
| `component--core-auth` | Core Authentication and Session Layer | component sections (below) |
| `component--modules-goals` | Goals Server Module | component sections |
| `component--modules-tasks` | Tasks Server Module | component sections |
| `component--apps-web-modules-account` | Web Account Feature | component sections |
| `component--apps-web-modules-goals` | Web Goals Feature | component sections |
| `component--apps-web-modules-tasks` | Web Tasks Feature | component sections |

Component sections: Purpose and Scope; Responsibilities; Key Files and Symbols; Interfaces and Dependencies; Data and State; Error Handling.

Each page starts with `# <Title>`. Mermaid diagrams are allowed (at most two per page), only with edges you verified in source.

Finally write `./wiki/manifest.json`:

```json
{"repo": "RadteamBaoDA/Umwelt-OS", "commit": "31d120c", "profile": "developer",
 "pages": [{"id": "overview", "title": "Overview", "file": "overview.md"}]}
```

## Method

1. Map the scope with the code graph and file listing. Plan what each page covers so pages do not repeat each other.
2. Write the component pages first, then architecture, key_flows, configuration, overview.
3. Before finishing, run the verification pass in `skills/wiki-writing.md` on every page and fix or delete every statement that fails.

## Coverage checklist (mandatory)

A new developer must be able to find every public part of the scope in this wiki.

1. List every source file in each scope folder (glob). Read every non-test file before writing its page. Do not describe a file you have not read.
2. Each component page covers, with citations: every HTTP route; every agent tool registration; every public function of `public.py` (or the module's exported API); every schema/model class with its key fields and limits; every guard/dependency used by its routes; seeding and erasure hooks; for web pages, every screen/component file exported from the module, what it renders and which API/query hooks it calls.
3. Before finishing, compare your file lists with the pages: any file in scope that no page cites is a gap. Read it and add it, or state in one cited sentence what it contains.
