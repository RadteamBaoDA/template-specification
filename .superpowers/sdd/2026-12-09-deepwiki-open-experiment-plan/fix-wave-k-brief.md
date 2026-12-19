# Fix wave K — the call graph must cross files; pages must not assert absence

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. You may edit any file of that package **except
`extract.py`** (its prompt and `EXTRACT_PROMPT_VERSION` are frozen: a large extraction cache depends on them) and
`run.py`. New module allowed: `imports.py`. Tests: `tests/backend/understanding/test_und_fixwave_k.py` (new);
change an existing assertion only where this brief changes the behaviour it pins, and list each one in the report.
Python 3.11 in the image: no nested same-type quotes inside f-strings. No model call is added by this wave:
everything here is plain code.

## Evidence (audit of the generated pages against the source, done by a reviewer)

Functional pages of the real repository: 56 % of 299 statements correct, 21 % wrong, 23 % vague. The reviewer's
findings and my reading of the extraction data give these causes:

1. **The call graph stops at the route handler.** `modules/tasks/routes.py::create_task` calls
   `public.create_task` (`from modules.tasks import public`). `_resolve_call` (graph.py) finds no class named
   `public`, falls to "same file, same name", finds `routes.py::create_task` — the caller itself — and the edge is
   dropped. Run statistics: `calls_exact 0, calls_inferred 434, calls_ambiguous 33, calls_unknown 1297`. So the use
   case never reaches `modules/tasks/public.py`, which holds 28 `rule.guard` and 8 `data.effect` facts.
2. **Request-schema rules are never attached.** `modules/tasks/schemas.py` has 22 `rule.validation` facts
   (`TaskCreate.title` min 1 / max 500 …) with `fn: None`; the handler mentions `TaskCreate` only as a parameter
   type, which is not a call. Goals: 16 validation facts, and the Goals feature has no rules page at all.
3. **Absence is asserted.** Where the walk found nothing, pages say "No change to data or messages found in code",
   "No exception found in code", "No precondition found in code", "None found in code", "No change into or out of
   <state> is found in code". The code does all of these; the statements are wrong, not merely incomplete.
4. **A write is missing from the extraction.** `create_task_in_uow` does `session.add(Task(...))`; the cached
   record has only a `read` effect for that function, so even with the chain fixed the page cannot say that a task
   is created.
5. **Rules from other functions are shown on a use case.** The login use case lists "password must be 12–128
   characters", which is a rule of `core/auth/recovery.py`; login accepts 1–128 (`core/auth/schemas.py`).

## K1 — import tables (`imports.py`, new)

`parse_imports(path: str, text: str) -> dict[str, tuple[str, str | None]]`: local name -> (module specifier as
written, imported symbol or `None` when the local name is the module itself). Regex based, no AST library needed:

- Python (`.py`): `import a.b` (local `a` … keep the full dotted name as local key `a.b` too), `import a.b as c`,
  `from a.b import c`, `from a.b import c as d`, parenthesised multi-line lists, relative forms (`from . import x`,
  `from .y import z`). `from a.b import c`: record `c -> ("a.b", "c")`; whether `c` is a submodule or a symbol is
  decided at resolution time.
- TS/JS (`.ts .tsx .js .jsx .mjs .vue .svelte`): `import d from 'm'`, `import { a, b as c } from 'm'`,
  `import * as ns from 'm'`, `import d, { a } from 'm'`, `import type { T } from 'm'`; `export { a } from 'm'` and
  `export * from 'm'` are recorded under a reserved key so re-exports can be followed (see K2).

`resolve_module(spec: str, from_path: str, paths: set[str]) -> str | None`: the snapshot path a specifier names.
Python: dotted name -> `a/b.py` or `a/b/__init__.py`, matched as a path suffix on a directory boundary, unique
match only (prefer the exact root-relative path when it exists); relative forms against the importing file's
directory. TS/JS: relative specifiers against the importing file's directory, trying the specifier as is and with
`.ts .tsx .js .jsx .mjs`, then `/index.<ext>`; non-relative specifiers (aliases such as `@/modules/tasks/api`): drop
the first segment when it is `@`, `~` or starts with `@/`-style alias, then unique path-suffix match with the same
extensions; anything else (packages) -> `None`.

## K2 — call resolution with imports (`graph.py`, `understand.py`)

`resolve_calls(functions, imports=None, paths=None)`; `understand()` builds `imports = {path: parse_imports(path,
text)}` for every source file of the snapshot and passes it. A new rule runs **before** the existing rules, result
status `exact`:

- call `recv.method[…]` (take the first part as `recv`, the last as `method`) where `recv` is a local import name
  of the caller's file:
  - `recv` names a module (symbol `None`, or `from pkg import recv` where `pkg.recv` resolves to a file): target =
    the function named `method` in that file whose `qualified == name` (module level); if none, the only function
    named `method` in that file.
  - `recv` names a symbol imported from file F: target = method `method` of class `recv` (original name before
    `as`) in F.
- bare call `name` where `name` is a local import bound to symbol `s` of file F: the module-level function `s` in
  F. If F does not define it and F re-exports it (a recorded re-export, or F imports `s` itself), follow, at most
  3 hops.
- When `recv`/`name` is an import that resolves to a file of the snapshot but no function is found there, the call
  is `unknown`: the existing same-file and repo-wide rules must not run for it (this is what produced the self
  match).
- When the import does not resolve to a snapshot file (a package), the existing rules run as today.

Also in the existing rule 2: a qualified call (`recv.method`) whose receiver is not `this`/`self` must not match
the caller itself.

## K3 — types a function uses (`model.py`, `understand.py`, `fn_usecases.py`, `fn_rules.py`)

`Understanding.type_uses: dict[str, list[list[str]]] = {}`: function id -> list of `[path, ClassName]`.
For every function, scan its own source lines (`start..end`, the snapshot text) for identifiers that are (a) local
import names bound to a symbol of a snapshot file, or (b) class names defined in the same file — where "class name"
means: some fact in that file has `kind == "rule.validation"` or `"rule.guard"` and its `attrs["target"]` /
`key` starts with `ClassName.` or its `fn` is a method `ClassName.x`, or a `data.entity` fact is keyed
`ClassName`. Keep (path, ClassName) pairs only for classes that have such facts.

A fact **belongs to** `[path, ClassName]` when `fact.path == path` and (`attrs.target` or `key` starts with
`ClassName.`, or `fact.fn` ends with `::ClassName.<method>`).

- Use-case walk (`fn_usecases.py`): for each function on a use case's walk, the `rule.validation` and `rule.guard`
  facts belonging to its `type_uses` are part of the walk (steps of kind `check`, in the handler's position, before
  the handler's own facts), each fact once per use case.
- Rules to capability (`fn_rules.py`, `rule_capabilities`): read it first. A rule whose facts are on the walk of
  use cases of exactly one capability (by call reach or by K3 type use) belongs to that capability. Keep the
  existing criteria; add this one where the existing ones give no capability.

## K4 — a use case lists only what its own walk found (`fn_usecases.py`, `fn_pages.py`)

Read how a use case collects its rules, exceptions and postconditions. A rule/exception/effect appears in a use
case only when its fact is on that use case's walk (call reach from the entry, link edges, K3 type uses). If any
fallback attaches facts by "same file" or "same capability", remove that fallback for use-case bodies (the
capability's rules page keeps listing all rules of the capability). Report what you found and changed.

## K5 — no absence statements (`fn_pages.py`)

The five sentences quoted in Evidence 3 are removed. A subsection with no item is not printed at all
(Preconditions, Exceptions, Postconditions, Rules of a use case; a lifecycle state with no transition gets no
sentence). When the main flow of a use case has fewer than 2 steps, or the walk was truncated, the use-case body
ends with one line: `> Coverage: the analysed code path for this use case is incomplete.` (no citation needed; add
this sentence to whatever the leak/citation checks need to skip). No other "not found" wording is introduced.
Check `fn_phrase.py` and the test-scenario builder for the same kind of absence sentence and treat them the same
way; list every sentence removed.

## K6 — persistence writes the extraction missed (`parsers.py` or a small new function, called from `understand`)

Plain-code pass over source files, producing `data.effect` facts with `conf="inferred"` and
`attrs = {"entity": <Class>, "op": "create"|"update"|"delete", "via": <matched text>}`, `fn` = the function whose
line range contains the line, key `effect:<line>`:

| idiom | op | entity |
|---|---|---|
| `session.add(X(` / `db.add(X(` / `.add(X(` on a name ending in `session` or `db` | create | `X` |
| `session.add(var)` (same receivers) | create | class in the nearest earlier `var = X(` inside the same function; none -> no fact |
| `session.delete(var)` / `await session.delete(var)` | delete | class of `var` from `var = … select(X)` / `session.get(X,` in the same function; none -> no fact |
| `insert(X)`, `update(X)`, `delete(X)` where `X` starts with an upper-case letter and the line or the previous line contains `execute(` | create / update / delete | `X` |
| `X.objects.create(` | create | `X` |
| `prisma.<x>.create(` / `.update(` / `.delete(` | create / update / delete | `<x>` with first letter upper-cased |

A sniffed fact is dropped when the same function already has an extracted `data.effect` with the same `op` and
entity. Only for files of kind code. `# ponytail: idiom table, extend per ORM when a repository needs it`.

## Acceptance on the real repository (offline, no model)

The extraction cache of the real repository is on this machine. Run
`PYTHONPATH=. PYTHONIOENCODING=utf-8 .venv/Scripts/python "C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/offline_ui.py" "C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS" tasks,goals,auth,account,en-us`
to see how an Understanding is rebuilt from the cache with a stub model (read that script; write your own small
script next to your tests or in the scratchpad if you need other output — do not call any real model, do not run
docker, do not read `.env`). Then build the functional model the way `engine_functional.py` does up to the use
cases and rules (no phrasing calls; with the stub model answering `""` the phrasing falls back to templates) and
show in the report:

- call statistics before/after (`calls_exact` must be > 0; give the four numbers);
- an edge `modules/tasks/routes.py::create_task -> modules/tasks/public.py::create_task` exists, and
  `…::update_task`, `…::delete_task` likewise; `modules/goals/routes.py` handlers reach `modules/goals/public.py`;
- the use case for `POST /api/v1/tasks` (client call `createTask`): its steps include checks from
  `modules/tasks/schemas.py` (`TaskCreate.title`) and from `modules/tasks/public.py`, and a write of `Task`;
- the use case for `DELETE /api/v1/tasks/{}`: steps include the `soft_delete_task` update of `Task`;
- the Goals capability has rules (count), and at least one rule from `modules/goals/schemas.py`;
- the login use case (`POST /api/v1/auth/login`) no longer lists a fact located in `core/auth/recovery.py`
  unless the walk from `login` really reaches that function (say which);
- no page text contains "found in code" (build the pages with the stub if cheap; otherwise grep the templates).

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — all pass (323 before you
  start, plus yours). `order_app.golden.json`: K2/K3 may legitimately add edges or steps on the fixture. If a
  golden test fails, do not edit the golden blindly: list each difference in the report with the reason it is
  correct, then update the golden for exactly those differences.
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (79 passed).

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-k-report.md`:
status, test summary lines, per item K1–K6 what changed (file:line), the acceptance figures above, changed
assertions / golden differences, anything not verified. Final message to the controller: status, test summary
lines, the acceptance figures in a short table, concerns — under 30 lines.
