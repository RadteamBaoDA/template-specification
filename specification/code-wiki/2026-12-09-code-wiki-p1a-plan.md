# Code Wiki P1a Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the deterministic half of the Code Wiki engine: settings, run admission, a PostgreSQL job queue with cpu workers, Source/Graph input adapters, graph import, preset detection, the skill-pack system with the six wave-1 language packs, core facts, components, and cross-repo linking. The pipeline runs S0–S4 end to end; LLM stages start in P1b.

**Architecture:** One Python package `codewiki` with three roles: `codewiki api` (FastAPI), `codewiki worker --class cpu`, `codewiki migrate`. All state lives in PostgreSQL schema `codewiki`. The queue is a `job` table claimed with `FOR UPDATE SKIP LOCKED`. Inputs come through two adapter protocols. Each has a directory-backed implementation (tests, fixtures) and a REST implementation that assumes the wire format until Q-8. Every file text passes through the redactor before any fact, node attribute or API response is built from it.

**Tech Stack:** Python ≥ 3.11, FastAPI + Uvicorn, psycopg 3 (+ `psycopg_pool`), pydantic v2, PyYAML, httpx, `tree-sitter` ≥ 0.25 + `tree-sitter-language-pack`, Jinja2 (`SandboxedEnvironment`), `regex` (timeouts for glossary patterns), python-multipart, pytest.

**Spec:** `specification/code-wiki/2026-12-09-code-wiki-design.en.md` (SPEC-CWIKI-001 v1.6; v1.4–v1.6 changed only §9 S5–S10, §13 and config, so P1a is affected only by `max_override`, the `repo.rollup` job kind and the `context_too_small` admission check) and companion `specification/code-wiki/2026-12-09-code-wiki-skill-packs.en.md` (SPEC-CWIKI-001-SP). Section numbers below (§n) refer to the main spec; "SP §n" refers to the companion.

**Repository:** new git repository `codewiki` (location chosen at execution). All paths below are relative to its root.

**P1a exit (spec §20):**
- AC-01, AC-02, AC-04, AC-50..AC-55, plus AC-10a (planner's call: redaction must exist before any fact is stored).
- AC-01 is proven up to S4 (facts and links). Its "produces a wiki" half closes in P1b.

## Global Constraints

- Python `>=3.11`; PostgreSQL schema name from config `postgres.schema` (default `codewiki`); psycopg 3, never psycopg2.
- Deployment config is the YAML of §16.5, loaded from `CODEWIKI_CONFIG` (path). Secrets come only from the env vars named by `*_env` keys.
- Workspace/repo defaults, verbatim from §16.5: `wiki.language: en`, `depth: comprehensive`, `merge: false`, `max_pages: 120`, `components {max_files: 150, min_files: 3}`, `summaries {scope: non_test, file_max_tokens: 6000}`, `writer.retries: 2`, `validate {mermaid: true, min_chars: 800}`, `flows.max_depth: 6`, `eval {l1: sample, l1_ratio: 0.3, l2: on, page_min: 0.8, repo_min_coverage: 0.9, repair_on_fail: false, judge_votes: 3, judge_models: [], judge_min_precision: 0.85}`.
- Limits, verbatim: `max_active_runs: 2`, `max_repos_per_run: 30`, `max_files_per_repo: 10000`, `max_loc_per_repo: 500000`, `max_loc_per_run: 2000000`, `max_tokens_per_run: {input: 60000000, output: 10000000}`, `max_run_hours: 24`, `max_override: {max_loc_per_repo: 2000000, max_loc_per_run: 4000000, max_tokens_per_run: {input: 150000000, output: 25000000}}`.
- Redaction config, verbatim: `redaction: {rules_version: builtin-1, data_files: schema_only, entropy_min: 4.0, max_findings_per_file: 50}`.
- Redaction placeholder: `«redacted:<kind>»`. Redaction keeps line count and is deterministic.
- The module stores no raw source (NFR-03). Raw bytes live only in the in-memory/disk LRU (FR-IN-01, default 2 GB).
- Never write to Source/Graph module data (AR-7).
- Never load executable code from uploaded packs (AR-10). `builtin:` names resolve only against the release's registry.
- Logs carry run/job/workspace ids only: no file content, keys, prompt bodies or PII (NFR-09).
- Determinism (NFR-12): S1–S4 output is sorted and keyed, so two runs on the same snapshot, graph and pack versions store identical rows.
- Every fact has ≥ 1 evidence `{path, start, end}` (1-based, inclusive).
- Tests that need PostgreSQL read `CODEWIKI_TEST_PG_DSN` and are skipped when it is unset. Run them against `postgres:16` in CI.

## Review Focus

1. **Hostile pack zip** (path traversal `../`, absolute paths, symlink entries, zip bomb). Expect a 422 with a reason, nothing written outside a temp dir, nothing stored. Tests: Task 8 (loader), Task 19 (upload endpoint).
2. **Inconsistent graph JSON**: duplicate node ids, edges to unknown ids, nodes whose `file` is not in the snapshot. Import completes, counts the dropped/uncitable items in `ImportStats.dropped`, and never crashes the run. Test: Task 7.
3. **Binary, oversized or odd-encoding files** (NUL bytes, 50 MB minified bundle that slipped the globs, Shift-JIS source). Binary and > `intake.max_file_bytes` (2 MB, planner's call) files are skipped and listed; Shift-JIS decodes via the fallback chain. Tests: Task 4.
4. **Two admins editing the same settings at once.** The second PUT with a stale `If-Match` gets 412, not a silent overwrite. Test: Task 18.
5. **`graph.ready` replayed, or arriving while a run is active.** A replay with the same event id is a no-op. An event during an active run is deferred (`auto_run_pending`) and runs after the active run finalizes, never as a second concurrent run. Tests: Task 19 (replay, deferral), Task 17 (finalize starts the deferred run).

## Planner's calls (not in the spec; change here if wrong)

- **Extra tables and columns:**
  - `g_version` (import marker and graph features);
  - `fanin` (generic fan-in counters, replaces `run_repo.pending_jobs`);
  - `event_seen` (webhook idempotency);
  - `repo.redaction_outdated`, `workspace.auto_run_pending`, `fact.unit`, `job.deadline`.
- **Assumed REST wire for Source/Graph until Q-8:** Task 4 and Task 5. `GraphAdapter.graph_version(snapshot_id)` is added so admission can pin `(snapshot_id, graph_version)` (FR-IN-21) without downloading the graph.
- **Pack `key` field:** a template string with `{expr}` placeholders. `attrs` values are bare expressions (SP §2.2 style). Grammar in Task 9.
- **Estimate formula:** coarse; Task 16. It is recalibrated from run stats in P1b.
- **P1a pipeline ends with `run.link` → `run.finalize`.** In P1b, `run.link` enqueues `repo.summarize` instead.
- **Deferred to P1b:**
  - SSE `/api/runs/{id}/events`, `/metrics`;
  - profile library endpoints, rollback, report;
  - LLM slots (FR-JOB-12); framework/platform pack component rules (e.g. `group_by_annotation`, parsed but not applied).
- **Deferred to P1c:** embedded variants (FR-PACK-20).
- **Job timeouts:** enforced by the reaper through `job.deadline`. A worker whose job was reaped loses its result (`LostLease`), so a stuck thread can never commit late.

## File Structure

```
pyproject.toml
config/codewiki.example.yaml          # §16.5 verbatim
src/codewiki/
  config.py  cli.py  db.py  migrate.py
  migrations/0001_p1a.sql
  redaction/__init__.py  redaction/rules/builtin-1.yaml
  inputs/source.py  inputs/graph.py  inputs/derive.py  inputs/queries/*.scm
  treesitter.py  graph_import.py
  facts/model.py  facts/manifests.py  facts/core.py  facts/components.py
  packs/model.py  packs/loader.py  packs/compose.py  packs/exprs.py  packs/graph_query.py
  packs/builtins.py  packs/extract.py  packs/validate.py  packs/library.py
  packs/library_builtin/{ts-js,java,go,c,cpp,csharp}/   # wave-1 language packs
  detect.py  link.py
  jobs/queue.py  jobs/admission.py  jobs/pipeline.py  jobs/worker.py
  settings/models.py  settings/store.py
  api/app.py  api/auth.py  api/routes_settings.py  api/routes_runs.py  api/routes_library.py  api/routes_events.py
tests/ (mirrors src; tests/conftest.py; tests/tools/mkgraph.py; tests/fixtures/…)
```

---

### Task 1: Package skeleton, deployment config, CLI

**Files:**
- Create: `pyproject.toml`, `config/codewiki.example.yaml`, `src/codewiki/__init__.py`, `src/codewiki/config.py`, `src/codewiki/cli.py`
- Test: `tests/test_config.py`

**Interfaces:**
- Produces:
  - `load_config(path: str | None = None, env: Mapping[str, str] = os.environ) -> Config` (pydantic; `path` defaults to `env["CODEWIKI_CONFIG"]`).
  - `Config.secret(env_name: str) -> str` raises `ConfigError("missing env var <NAME>")`.
  - `WORKSPACE_DEFAULTS: dict` (the defaults line of §16.5, nested: `{"wiki": {...}, "components": {...}, ...}`).
  - `Config.intake.max_file_bytes` (default 2_000_000) and `Config.intake.encodings` (default `["cp1252", "shift_jis", "gbk", "cp1258"]`).
  - Console script `codewiki` with sub-commands `migrate`, `api [--host --port]`, `worker --class cpu|llm`. `--class llm` exits with code 2 and the message `llm workers arrive in P1b`.

- [ ] **Step 1: Write failing tests**

```python
def test_example_config_loads():
    cfg = load_config("config/codewiki.example.yaml", env={})
    assert cfg.limits.max_files_per_repo == 10000
    assert cfg.limits.max_override == {"max_loc_per_repo": 2000000, "max_loc_per_run": 4000000, "max_tokens_per_run": {"input": 150000000, "output": 25000000}}
    assert cfg.llm.catalogue["gemma-4-12b"].locality == "local"
    assert cfg.llm.catalogue["public-large"].locality == "public"
    assert cfg.redaction.entropy_min == 4.0 and cfg.redaction.max_findings_per_file == 50
    assert cfg.intake.encodings == ["cp1252", "shift_jis", "gbk", "cp1258"]

def test_secret_names_missing_env():
    cfg = load_config("config/codewiki.example.yaml", env={})
    with pytest.raises(ConfigError, match="CODEWIKI_PG_DSN"):
        cfg.secret(cfg.postgres.dsn_env)

def test_workspace_defaults():
    assert WORKSPACE_DEFAULTS["flows"]["max_depth"] == 6
    assert WORKSPACE_DEFAULTS["eval"]["judge_min_precision"] == 0.85
```

- [ ] **Step 2:** Run `pytest tests/test_config.py -v`. Expected: FAIL (module not found).
- [ ] **Step 3:** Write `pyproject.toml` (src layout, deps from Tech Stack, `[project.scripts] codewiki = "codewiki.cli:main"`, pytest markers `pg`, `slow`). Copy the §16.5 YAML verbatim into `config/codewiki.example.yaml`, adding `intake: {max_file_bytes: 2000000, encodings: [cp1252, shift_jis, gbk, cp1258]}` and `limits.query_max_rows: 50000`. Implement `config.py` and `cli.py` (argparse).
- [ ] **Step 4:** Run `pytest tests/test_config.py -v`. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: package skeleton, deployment config, CLI"`

---

### Task 2: Database schema and migrations

**Files:**
- Create: `src/codewiki/db.py`, `src/codewiki/migrate.py`, `src/codewiki/migrations/0001_p1a.sql`, `tests/conftest.py`
- Test: `tests/test_migrate.py`

**Interfaces:**
- Produces:
  - `connect(dsn: str, schema: str) -> psycopg.Connection` (dict rows, `search_path` set to the schema);
  - `make_pool(cfg: Config) -> ConnectionPool`;
  - `migrate(conn, schema: str) -> list[str]`: creates the schema, applies `migrations/*.sql` in name order that are not yet in `schema_migrations(name PK, applied_at)`, and returns the names applied.
  - Test fixture `pg` (in `tests/conftest.py`):
    - yields `PgCtx(dsn, schema, connect: Callable[[], Connection])` on a fresh schema `cwt_<8 hex>`;
    - migrated, dropped after the test;
    - skipped when `CODEWIKI_TEST_PG_DSN` is unset;
    - every later DB test uses it.

- [ ] **Step 1: Write failing tests**

```python
@pytest.mark.pg
def test_migrate_is_idempotent(pg):
    with pg.connect() as c:
        assert migrate(c, pg.schema) == []          # fixture already applied 0001
        tables = {r["table_name"] for r in c.execute(
            "select table_name from information_schema.tables where table_schema=%s", [pg.schema])}
    assert {"workspace","settings_version","repo","pack","run","run_repo","job","fanin","g_version",
            "g_node","g_edge","g_community","detection","fact","link","component","redaction_rule",
            "audit","event_seen","schema_migrations"} <= tables

@pytest.mark.pg
def test_one_active_run_per_workspace(pg):
    with pg.connect() as c:
        c.execute("insert into workspace(name) values ('w1')")
        c.execute("insert into run(workspace, requested_by, status) values ('w1','u','RUNNING')")
        with pytest.raises(psycopg.errors.UniqueViolation):
            c.execute("insert into run(workspace, requested_by, status) values ('w1','u','PENDING')")
```

- [ ] **Step 2:** Run `pytest tests/test_migrate.py -v`. Expected: FAIL.
- [ ] **Step 3: Write `0001_p1a.sql`.** This is the P1a subset of §19 plus the planner's additions. Exact DDL decisions:

```sql
create table workspace(name text primary key, settings_version_id bigint, auto_run_pending boolean not null default false,
  created_at timestamptz not null default now());
create table settings_version(id bigserial primary key, scope text not null check (scope in ('workspace','repo','library')),
  scope_key text not null, body jsonb not null, author text not null, created_at timestamptz not null default now());
create index on settings_version(scope, scope_key, id desc);
create table repo(id text primary key, workspace text not null references workspace on delete cascade, source_repo_id text not null,
  name text not null, settings_version_id bigint, redaction_outdated boolean not null default false, unique(workspace, name));
create table pack(id text, version text, tier text not null, origin text not null check (origin in ('builtin','uploaded')),
  manifest jsonb not null, skill_md text not null, files jsonb not null, status text not null
  check (status in ('validated','invalid','enabled','disabled')), report jsonb, primary key(id, version));
create table run(id uuid primary key default gen_random_uuid(), workspace text not null references workspace,
  requested_by text not null, status text not null, settings_version_ids jsonb not null default '{}', pack_versions jsonb not null default '{}',
  profile text, limits jsonb not null default '{}', estimate jsonb not null default '{}', stats jsonb not null default '{}',
  created_at timestamptz not null default now(), started_at timestamptz, finished_at timestamptz, error text);
create unique index one_active_run on run(workspace) where status in ('PENDING','RUNNING','CANCELLING');
create table run_repo(run_id uuid references run on delete cascade, repo_id text references repo, snapshot_id text not null,
  graph_version text not null, units jsonb not null default '[]', status text not null default 'QUEUED', stage text not null default 'QUEUED',
  error text, primary key(run_id, repo_id));
create table job(id bigserial primary key, run_id uuid not null references run on delete cascade, repo_id text, kind text not null,
  payload jsonb not null default '{}', worker_class text not null, status text not null default 'queued'
  check (status in ('queued','running','done','failed','cancelled')), priority int not null default 100,
  attempts int not null default 0, max_attempts int not null default 4, not_before timestamptz not null default now(),
  lease_until timestamptz, deadline timestamptz, worker_id text, error text,
  created_at timestamptz not null default now(), started_at timestamptz, finished_at timestamptz);
create unique index job_once on job(run_id, coalesce(repo_id,''), kind, coalesce(payload->>'key',''));
create index job_claim on job(worker_class, status, priority, created_at) where status = 'queued';
create index job_run_status on job(run_id, status);
create table fanin(run_id uuid references run on delete cascade, key text, remaining int not null, next_kind text not null,
  next_repo_id text, next_payload jsonb not null default '{}', primary key(run_id, key));
create table g_version(graph_version text primary key, snapshot_id text not null, meta jsonb not null, features jsonb not null,
  derived jsonb not null default '[]', stats jsonb not null, imported_at timestamptz not null default now());
create table g_node(graph_version text, id text, kind text not null, name text not null, qualified_name text, file text,
  start_line int, end_line int, lang text, attrs jsonb not null default '{}', fan_in int not null default 0, fan_out int not null default 0,
  primary key(graph_version, id));
create index on g_node(graph_version, file);
create index on g_node using gin (attrs jsonb_path_ops);
create table g_edge(graph_version text, source text, target text, relation text, confidence text, attrs jsonb not null default '{}');
create index on g_edge(graph_version, source, relation);
create index on g_edge(graph_version, target, relation);
create table g_community(graph_version text, id text, label text, node_ids jsonb not null, primary key(graph_version, id));
create table detection(run_id uuid references run on delete cascade, repo_id text, scores jsonb not null, proposal jsonb not null,
  unknown_stack jsonb not null, primary key(run_id, repo_id));
create table fact(run_id uuid references run on delete cascade, repo_id text, unit text not null default 'main', kind text, key text,
  attrs jsonb not null, node_id text, evidence jsonb not null, pack text not null, confidence text not null,
  primary key(run_id, repo_id, kind, key));
create index on fact(run_id, kind);
create table link(run_id uuid references run on delete cascade, kind text not null check (kind in ('contract','fe_be','flow')),
  from_fact text not null, to_fact text, match text not null check (match in ('exact','config','pattern','unresolved')), path jsonb);
create table component(run_id uuid references run on delete cascade, repo_id text, key text, name text not null, kind text not null,
  node_ids jsonb not null, files jsonb not null, stats jsonb not null, primary key(run_id, repo_id, key));
create table redaction_rule(id bigserial primary key, scope text not null check (scope in ('global','workspace')), workspace text,
  kind text not null check (kind in ('term','regex','config_key','file_glob')), value text not null, label text not null,
  case_sensitive boolean not null default false, enabled boolean not null default true, settings_version_id bigint not null);
create table audit(id bigserial primary key, ts timestamptz not null default now(), actor text not null, action text not null,
  workspace text, target text, detail jsonb not null default '{}');
create table event_seen(id text primary key, received_at timestamptz not null default now());
```

- [ ] **Step 4:** Implement `db.py`, `migrate.py` and the `pg` fixture. Run `pytest tests/test_migrate.py -v`. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: P1a schema and migration runner"`

---

### Task 3: Redaction engine (NFR-01, NFR-01b, NFR-02, AC-10a part 1)

**Files:**
- Create: `src/codewiki/redaction/__init__.py`, `src/codewiki/redaction/rules/builtin-1.yaml`
- Test: `tests/redaction/test_redaction.py`, `tests/redaction/samples/`

**Interfaces:**
- Produces:

```python
@dataclass(frozen=True)
class GlossaryEntry: kind: Literal["term","regex","config_key","file_glob"]; value: str; label: str
                     case_sensitive: bool = False; enabled: bool = True
@dataclass
class RedactResult: text: str | None; counts: dict[str, int]; excluded: str | None   # 'credential_file'|'glossary_glob'|'too_many_findings'
class Redactor:
    def __init__(self, rules_version: str, glossary: Sequence[GlossaryEntry], glossary_version: str,
                 entropy_min: float = 4.0, max_findings_per_file: int = 50, data_files: str = "schema_only"): ...
    version: str                                   # f"{rules_version}+{glossary_version}" — part of cache keys (NFR-01a)
    def excluded_reason(self, path: str) -> str | None
    def redact_file(self, path: str, text: str) -> RedactResult
    def redact_value(self, s: str) -> str          # fact keys/attrs, node doc/signature
    def redact_config_value(self, key: str, value: str) -> str
def validate_glossary_regex(pattern: str) -> None  # ValueError: len > 500, compile error, or > 0.1 s on adversarial probe
```

- **Rule file `builtin-1.yaml`:** a list of `{id, kind, regex, secret_group?, keywords?}`.
  - Port the subset of gitleaks default rules that covers the NFR-01 list (MIT licence; keep the attribution header).
  - Kinds used as placeholder suffixes: `private_key`, `aws_key`, `azure_key`, `gcp_key`, `token`, `oauth_secret`, `password`, `connection_string`, `url_credential`, `high_entropy`, `email`, `phone`, `national_id`, `card`, `bank_account`, `tax_code`, `dob`, `ip`.
  - A glossary hit counts as `glossary:<label>`.
- Credential files (always excluded): `*.pem *.key *.p12 *.pfx *.jks *.keystore id_rsa* *.kdbx .env`. `.env.example` is kept.
- Algorithm rules:
  - Matched span → placeholder plus the same number of `\n` the span contained.
  - Overlapping matches: the earliest start wins, then the longest.
  - High entropy: Shannon ≥ `entropy_min` over ≥ 20 chars, only when assigned to a key-like name.
  - Card: Luhn-valid only.
  - CCCD/CMND, bank, DOB, tax code: only in labelled context.
- Data files (NFR-02), keeping line count:
  - `.sql`: lines not inside `CREATE|ALTER|DROP` statements become empty.
  - `.csv`/`.tsv` > 4 KB: the header stays, the other lines become empty.
  - `.json`/`.xml` > 4 KB: line 1 becomes `«schema-only: <comma-separated first-level keys or child tags>»`, the other lines become empty.

- [ ] **Step 1: Write failing tests** (sample files under `tests/redaction/samples/`)

```python
SECRETS = ["AKIAIOSFODNN7EXAMPLE", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "ghp_" + "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8",
           "P@ssw0rd!", "npm_" + "Zx81Qw7Lm2Nb5Vc9Xa3Sd6Fg0Hj4Kl8Pq1Wr", "q8W3e9R1t7Y5u2I6o0P4a8S2d6F1g3H9", "Contoso Bank",
           "012345678901", "an.nguyen@example.com"]

def test_ac10a_secrets_masked_and_counted():
    r = make_redactor(glossary=[GlossaryEntry("term", "Contoso Bank", "customer")])
    src = (SAMPLES / "mixed.cs").read_text(encoding="utf-8")
    out = r.redact_file("src/mixed.cs", src)
    assert all(s not in out.text for s in SECRETS)
    assert out.text.count("\n") == src.count("\n")
    for kind in ["aws_key", "token", "password", "connection_string", "high_entropy", "glossary:customer", "national_id", "email"]:
        assert out.counts.get(kind, 0) >= 1, kind
    assert r.redact_file("src/mixed.cs", src).text == out.text          # deterministic

def test_credential_files_excluded():
    r = make_redactor()
    assert r.excluded_reason("keys/id_rsa") == "credential_file"
    assert r.excluded_reason("certs/site.pfx") == "credential_file"
    assert r.excluded_reason(".env") == "credential_file"
    assert r.excluded_reason(".env.example") is None
    assert "changeme" not in r.redact_file(".env.example", "DB_PASSWORD=changeme\n").text

def test_npmrc_token():
    out = make_redactor().redact_file(".npmrc", "//registry.npmjs.org/:_authToken=npm_Zx81Qw7Lm2Nb5Vc9Xa3Sd6Fg0Hj4Kl8Pq1Wr\n")
    assert "npm_Zx81" not in out.text

def test_too_many_findings_excludes_file():
    text = "\n".join(f'password{i} = "Secr3t-{i}-xx"' for i in range(51))
    assert make_redactor().redact_file("a.properties", text).excluded == "too_many_findings"

def test_config_key_glossary_masks_value():
    r = make_redactor(glossary=[GlossaryEntry("config_key", "partner.endpoint", "partner")])
    assert r.redact_config_value("partner.endpoint", "https://acme.internal") == "«redacted:glossary:partner»"

def test_glossary_regex_validation():
    with pytest.raises(ValueError): validate_glossary_regex("(a+)+$")
    with pytest.raises(ValueError): validate_glossary_regex("x" * 501)
    validate_glossary_regex(r"PRJ-\d{4}")

def test_sql_keeps_ddl_only():
    out = make_redactor().redact_file("db/seed.sql", "CREATE TABLE t(a int);\nINSERT INTO t VALUES (1);\n")
    assert out.text == "CREATE TABLE t(a int);\n\n"
```

- [ ] **Step 2:** Run `pytest tests/redaction -v`. Expected: FAIL.
- [ ] **Step 3:** Implement `Redactor` and the rule file. `make_redactor` is a test helper in `tests/redaction/conftest.py` with the §16.5 redaction defaults.
- [ ] **Step 4:** Run `pytest tests/redaction -v`. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: redaction engine with credential, PII and glossary rules"`

---

### Task 4: Source input (FR-IN-01..03)

**Files:**
- Create: `src/codewiki/inputs/source.py`
- Test: `tests/inputs/test_source.py`

**Interfaces:**
- Consumes: `Redactor` (Task 3), `Config.intake` (Task 1).
- Produces:

```python
@dataclass(frozen=True) class SnapshotInfo: repo_id: str; snapshot_id: str; commit: str | None; created_at: str
    file_count: int; loc: int; default_branch: str | None = None; web_url_template: str | None = None
@dataclass(frozen=True) class FileEntry: path: str; size: int; sha256: str; lang: str | None
class SourceAdapter(Protocol):
    def get_snapshot(self, repo_id: str, snapshot_id: str) -> SnapshotInfo
    def list_files(self, snapshot_id: str) -> list[FileEntry]
    def read_file(self, snapshot_id: str, path: str) -> bytes
    def latest_snapshot(self, repo_id: str) -> str            # raises NotFound
class DirSourceAdapter:   # root/<repo_id>/<snapshot_id>/<files>; optional root/<repo_id>/<snapshot_id>.json holds SnapshotInfo fields
class RestSourceAdapter:  # assumed until Q-8: GET {base}/repos/{repo}/snapshots/{sid} · GET {base}/snapshots/{sid}/files
                          # · GET {base}/snapshots/{sid}/raw?path= · GET {base}/repos/{repo}/snapshots/latest -> {"snapshot_id"}; Bearer token
class NotFound(Exception)
DEFAULT_EXCLUDES: tuple[str, ...]
def included(path: str, include: Sequence[str], exclude: Sequence[str]) -> bool
def decode(data: bytes, fallbacks: Sequence[str]) -> tuple[str, str]       # (text, encoding)
def is_binary(data: bytes) -> bool                                        # NUL byte in first 8192 bytes
class SnapshotFiles:
    def __init__(self, adapter: SourceAdapter, snapshot_id: str, redactor: Redactor, include=(), exclude=(),
                 max_file_bytes: int = 2_000_000, encodings=("cp1252","shift_jis","gbk","cp1258"), cache_bytes: int = 2 * 1024**3)
    redactor: Redactor
    def paths(self) -> list[str]                      # filtered, sorted, minus excluded/binary/too-large (lazy check on first text())
    def text(self, path: str) -> str | None           # redacted text; None when skipped
    def line_count(self, path: str) -> int | None
    skipped: dict[str, str]                           # path -> 'binary'|'too_large'|'credential_file'|'glossary_glob'|'too_many_findings'
    redaction_counts: Counter[str]
```

- `DEFAULT_EXCLUDES`: deepwiki-open `repo.json` defaults, **minus** `docs/`, `*.cfg`, `*.ini`, `.env.*`, `*.env`, `tsconfig.json` (planner's call: config files feed config facts; credential files are the redactor's job), **plus** FR-IN-03:
  - dirs: `.venv/ venv/ env/ virtualenv/ node_modules/ bower_components/ jspm_packages/ .git/ .svn/ .hg/ .bzr/ vendor/ third_party/ __pycache__/ .pytest_cache/ .mypy_cache/ .ruff_cache/ .coverage/ dist/ build/ out/ target/ bin/ obj/ packages/ .vs/ _site/ .idea/ .vscode/ .eclipse/ .settings/ logs/ log/ tmp/ temp/ coverage/ htmlcov/ .nyc_output/ .tox/ .output/`
  - files: `yarn.lock pnpm-lock.yaml npm-shrinkwrap.json package-lock.json poetry.lock Pipfile.lock Cargo.lock composer.lock .DS_Store Thumbs.db desktop.ini *.lnk .gitignore .gitattributes .gitmodules *.min.js *.min.css *.bundle.js *.bundle.css *.map *.gz *.zip *.tar *.tgz *.rar *.7z *.iso *.dmg *.img *.msix *.appx *.msi *.exe *.dll *.so *.dylib *.o *.obj *.jar *.war *.ear *.class *.pyc *.pyd *.pyo *.a *.lib *.lo *.la *.pb.* moc_*.cpp *.g.cs`
- UI layout files are never excluded by default.
- Raw-bytes LRU is keyed `(snapshot_id, path)` and bounded by `cache_bytes`.

- [ ] **Step 1: Write failing tests**

```python
def test_decode_fallbacks():
    assert decode(b"caf\xe9", ["cp1252"]) == ("café", "cp1252")
    assert decode("﻿x".encode("utf-8"), ["cp1252"]) == ("x", "utf-8-sig")
    assert decode("テスト".encode("shift_jis"), ["cp1252", "shift_jis"])[0] == "テスト"   # review focus 3

def test_filters_keep_ui_layout_files():
    assert not included("web/node_modules/a.js", [], [])
    assert not included("Gen/Form1.g.cs", [], [])
    assert included("UI/Form1.Designer.cs", [], [])
    assert included("UI/Form1.resx", [], []) and included("res/app.rc", [], [])
    assert not included("src/a.java", [], ["src/**"]) and included("src/a.java", ["src/**"], [])

def test_snapshot_files_skips_binary_large_and_credentials(tmp_path):   # review focus 3
    ad = make_dir_adapter(tmp_path, {"a.bin": b"\x00\x01", "big.js": b"x" * 2_000_001, "id_rsa": b"k", "Main.java": b"class A{}"})
    sf = SnapshotFiles(ad, "s1", make_redactor())
    assert sf.text("a.bin") is None and sf.skipped["a.bin"] == "binary"
    assert sf.text("big.js") is None and sf.skipped["big.js"] == "too_large"
    assert "id_rsa" not in sf.paths() and sf.skipped["id_rsa"] == "credential_file"
    assert sf.text("Main.java") == "class A{}"

def test_lru_bounded(tmp_path):
    ad = CountingAdapter(make_dir_adapter(tmp_path, {"a": b"12345", "b": b"67890"}))
    sf = SnapshotFiles(ad, "s1", make_redactor(), cache_bytes=6)
    sf.text("a"); sf.text("b"); sf.text("a")
    assert ad.reads["a"] == 2
```

- [ ] **Step 2:** Run `pytest tests/inputs/test_source.py -v`. Expected: FAIL.
- [ ] **Step 3:** Implement. `RestSourceAdapter` uses `httpx.Client(timeout=30)` and maps 404 to `NotFound`. Test it with `httpx.MockTransport` for one route per method.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: source adapters, filters, decoding, redacted snapshot files"`

---

### Task 5: Graph input (FR-IN-10..14)

**Files:**
- Create: `src/codewiki/inputs/graph.py`
- Test: `tests/inputs/test_graph.py`, `tests/fixtures/graphs/canonical.json`, `tests/fixtures/graphs/nodelink.json`

**Interfaces:**
- Produces:

```python
@dataclass(frozen=True) class Node: id: str; kind: str; name: str; file: str | None; start_line: int | None
    end_line: int | None; lang: str | None; qualified_name: str | None = None; attrs: dict = field(default_factory=dict)
@dataclass(frozen=True) class Edge: source: str; target: str; relation: str; confidence: str; attrs: dict = field(default_factory=dict)
@dataclass(frozen=True) class Community: id: str; node_ids: tuple[str, ...]; label: str | None = None
@dataclass(frozen=True) class GraphMeta: graph_version: str; snapshot_id: str; tool: str; tool_version: str; created_at: str
    features: frozenset[str]
@dataclass class Graph: meta: GraphMeta; nodes: list[Node]; edges: list[Edge]; communities: list[Community]
CONFIDENCE_MAP = {"exact": "exact", "EXTRACTED": "exact", "inferred": "inferred", "INFERRED": "inferred",
                  "ambiguous": "ambiguous", "AMBIGUOUS": "ambiguous"}     # anything else -> "ambiguous"
def parse_graph(doc: dict) -> Graph     # canonical {metadata,nodes,edges,communities} or node-link {graph,nodes,links}
class GraphAdapter(Protocol):
    def graph_version(self, snapshot_id: str) -> str
    def get_graph(self, snapshot_id: str) -> Graph
class DirGraphAdapter: ...     # <root>/<snapshot_id>/graph.json
class RestGraphAdapter: ...    # assumed until Q-8: GET {base}/snapshots/{sid}/graph/meta -> metadata; GET {base}/snapshots/{sid}/graph
```

- Node fields not listed in FR-IN-10 (`annotations`, `modifiers`, `signature`, `doc`, …) go into `attrs`.
- `features` comes from `metadata.features` when present. Otherwise it is inferred: `annotations` if any node has `attrs.annotations`; `external_nodes` if any node has `kind == "external"`.
- The whole document is parsed at once. Mark it in code: `# ponytail: whole-document json parse; stream with ijson if graphs exceed worker RSS`.

- [ ] **Step 1: Write failing tests**

```python
def test_parse_canonical():
    g = parse_graph(load("canonical.json"))
    assert g.meta.graph_version == "gv-1" and len(g.nodes) == 6 and len(g.edges) == 5
    assert g.nodes[0].attrs.get("annotations") is not None
    assert "annotations" in g.meta.features

def test_parse_nodelink_maps_confidence():
    g = parse_graph(load("nodelink.json"))
    assert {e.confidence for e in g.edges} == {"exact", "inferred", "ambiguous"}
    assert g.meta.features == frozenset()

def test_node_without_start_line_kept():
    g = parse_graph({"metadata": META, "nodes": [{"id": "n", "kind": "function", "name": "f", "file": "a.c", "lang": "c"}], "edges": []})
    assert g.nodes[0].start_line is None
```

- [ ] **Step 2:** Run `pytest tests/inputs/test_graph.py -v`. Expected: FAIL.
- [ ] **Step 3:** Implement. Write the two fixture graphs by hand: a 6-node Java sample with class/method nodes, `contains`/`calls`/`imports` edges, one node lacking `end_line`.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: graph adapter and graphify-compatible parser"`

---

### Task 6: Tree-sitter runner with timeouts (FR-JOB-11, NFR-08)

**Files:**
- Create: `src/codewiki/treesitter.py`
- Test: `tests/test_treesitter.py`

**Interfaces:**
- Produces:

```python
LANG_BY_EXT: dict[str, str]   # .ts typescript · .tsx tsx · .js/.jsx/.mjs javascript · .java java · .go go · .c/.h c
                              # .cpp/.cc/.cxx/.hpp/.hh/.hxx cpp · .cs csharp · .xml/.xaml/.csproj/.vcxproj xml · .html/.htm html
def lang_for(path: str) -> str | None
@dataclass(frozen=True) class Capture: name: str; text: str; start_line: int; end_line: int      # 1-based inclusive
@dataclass(frozen=True) class Match: captures: tuple[Capture, ...]; start_line: int; end_line: int
class QueryError(ValueError)
class QueryTimeout(Exception)
def compile_query(lang: str, source: str) -> None                       # raises QueryError
def run_query(lang: str, source: str, text: str) -> list[Match]         # in-process; sorted by (start_line, first capture name)
class QueryPool:
    def __init__(self, workers: int = 2, timeout_s: float = 10.0, rss_mb: int = 1024)
    def run(self, lang: str, source: str, text: str) -> list[Match]     # raises QueryTimeout; restarts the pool after a timeout
    def close(self) -> None
```

- `Match.start_line`/`end_line` = capture `@match` when present, else the span of all captures.
- The RSS cap uses `resource.setrlimit(RLIMIT_AS)` in the pool initializer on POSIX. On Windows: `# ponytail: no RSS cap on Windows; deploy targets are Linux`.

- [ ] **Step 1: Write failing tests**

```python
JAVA = "class A {\n  void f() {}\n  void g() {}\n}\n"
def test_run_query_lines():
    ms = run_query("java", "(method_declaration name: (identifier) @name) @match", JAVA)
    assert [(m.captures[-1].text if m.captures[-1].name == "name" else m.captures[0].text, m.start_line) for m in ms] == [("f", 2), ("g", 3)]
def test_bad_query():
    with pytest.raises(QueryError): compile_query("java", "(no_such_node) @x")
def test_pool_timeout():
    pool = QueryPool(workers=1, timeout_s=0.000001)
    with pytest.raises(QueryTimeout):
        pool.run("java", "(method_declaration) @m", JAVA * 20000)
    pool.close()
```

- [ ] **Step 2:** Run the tests. Expected: FAIL.
- [ ] **Step 3:** Implement with `tree_sitter_language_pack.get_language/get_parser` and `tree_sitter.Query` + `QueryCursor`. The pool is `concurrent.futures.ProcessPoolExecutor` with `future.result(timeout=…)`.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: tree-sitter query runner with process pool timeouts"`

---

### Task 7: Graph import and derived features (FR-IN-10a, 11, 12, 13; AC-02 parts 1–2)

**Files:**
- Create: `src/codewiki/graph_import.py`, `src/codewiki/inputs/derive.py`, `src/codewiki/inputs/queries/{java,csharp,typescript}-annotations.scm`, `src/codewiki/inputs/queries/{java,csharp,typescript,javascript,go,c,cpp}-imports.scm`, `tests/tools/mkgraph.py`
- Test: `tests/test_graph_import.py`, `tests/fixtures/repos/java-orders/**` (with `graph.json`)

**Interfaces:**
- Consumes: `Graph` (Task 5), `SnapshotFiles` (Task 4), `run_query` (Task 6).
- Produces:

```python
@dataclass class ImportStats: graph_version: str; nodes: int; edges: int; communities: int; derived_end_lines: int
    uncitable_nodes: int; dropped: dict[str, int]; features: list[str]; skipped: bool
def import_graph(conn, graph: Graph, files: SnapshotFiles) -> ImportStats
def ensure_features(conn, graph_version: str, needed: set[str], files: SnapshotFiles) -> set[str]
# derive.py
def derive_end_line(lang: str, text: str, start_line: int) -> int | None
def derive_annotations(lang: str, text: str) -> list[tuple[int, int, str, dict[str, str]]]   # (decl_start, decl_end, name, args)
def derive_imports(lang: str, text: str) -> list[str]                                         # qualified names / module specifiers
# tests/tools/mkgraph.py
def mkgraph(repo_dir: Path, snapshot_id: str, graph_version: str, *, annotations: bool = True) -> dict   # canonical graph doc
```

- **Import** runs in one transaction. It skips when `g_version` already has the `graph_version` (`skipped=True`) and bulk-loads with `cursor.copy`.
- **Dropped and uncitable nodes** (review focus 2):
  - duplicate node ids: keep the first; `dropped["duplicate_nodes"]`;
  - edges with unknown endpoints: `dropped["dangling_edges"]`;
  - nodes whose `file` is not in `files.paths()`: kept, `start_line`/`end_line` set to NULL, `dropped["missing_file"]`;
  - nodes without `start_line`: counted in `uncitable_nodes`.
- **Missing `end_line`:** use `derive_end_line` on the file (tree-sitter declaration starting at that line). If that fails, use the next sibling in the same file at `start − 1`; the last node takes the file line count.
- **Redaction:** `attrs.doc` and `attrs.signature` pass through `files.redactor.redact_value`.
- **Fan counts:** `fan_in`/`fan_out` count `calls` edges.
- **Derived annotations:** `ensure_features(..., {"annotations"})` on a graph lacking them writes `attrs.annotations = [{"name", "args"}]` onto the `g_node` whose span contains the declaration (same file, smallest span). Positional first argument → `args["value"]`; `k=v` / `k: v` → `args[k]`. String quotes are stripped.
- **Derived external nodes:** `{"external_nodes"}` adds `kind="external"` nodes (`id = "ext:" + qualified_name`) and `imports` edges from the file node. File nodes are found by `kind == "file"` and `file`; one is created if absent.
- Both derivations are recorded in `g_version.derived`, and running them twice is a no-op.

- [ ] **Step 1: Write the fixture.**
  - `tests/fixtures/repos/java-orders/s1/` holds:
    - `pom.xml` (2 modules);
    - `orders/src/main/java/com/acme/orders/OrderController.java` (`@RestController`, `@GetMapping("/orders/{id}")`, Javadoc containing `an.nguyen@example.com`);
    - `Order.java` (`@Entity @Table(name="orders")`);
    - `OrderRepository.java` (`findById`, called from `OrderController.get`);
    - `Broken.java` (syntax error, for AC-01);
    - `orders/src/main/resources/application.yml` (`spring.datasource.password: s3cret`).
  - Generate `graph.json` with `mkgraph(..., annotations=True)` and `graph-noannot.json` with `annotations=False`. Commit both.
- [ ] **Step 2: Write failing tests**

```python
@pytest.mark.pg
def test_ac02_import_all_and_idempotent(pg, java_orders):
    g, files = java_orders.graph(), java_orders.files()
    with pg.connect() as c:
        s1 = import_graph(c, g, files)
        assert (s1.nodes, s1.edges, s1.skipped) == (len(g.nodes), len(g.edges), False)
        s2 = import_graph(c, g, files)
        assert s2.skipped and c.execute("select count(*) n from g_node where graph_version=%s", [g.meta.graph_version]).fetchone()["n"] == len(g.nodes)

@pytest.mark.pg
def test_ac02_end_line_derived(pg, java_orders):
    g = java_orders.graph(strip_end_line_of="OrderController.get")
    with pg.connect() as c:
        st = import_graph(c, g, java_orders.files())
        row = c.execute("select end_line from g_node where graph_version=%s and name='get'", [g.meta.graph_version]).fetchone()
    assert st.derived_end_lines == 1 and row["end_line"] == java_orders.method_end("OrderController.java", "get")

@pytest.mark.pg
def test_ac02_missing_features_reported_and_derived(pg, java_orders):
    g = java_orders.graph(name="graph-noannot.json")
    with pg.connect() as c:
        st = import_graph(c, g, java_orders.files())
        assert "annotations" not in st.features and "external_nodes" not in st.features
        have = ensure_features(c, g.meta.graph_version, {"annotations", "external_nodes"}, java_orders.files())
        ann = c.execute("select attrs->'annotations' a from g_node where graph_version=%s and name='get'", [g.meta.graph_version]).fetchone()["a"]
    assert have >= {"annotations", "external_nodes"}
    assert {"name": "GetMapping", "args": {"value": "/orders/{id}"}} in ann

@pytest.mark.pg
def test_inconsistent_graph_counted(pg, java_orders):     # review focus 2
    g = java_orders.graph(add_duplicate_node=True, add_dangling_edge=True, add_node_in_missing_file=True)
    with pg.connect() as c:
        st = import_graph(c, g, java_orders.files())
    assert st.dropped == {"duplicate_nodes": 1, "dangling_edges": 1, "missing_file": 1}

@pytest.mark.pg
def test_node_doc_redacted(pg, java_orders):
    with pg.connect() as c:
        import_graph(c, java_orders.graph(), java_orders.files())
        assert c.execute("select count(*) n from g_node where attrs::text like '%an.nguyen@%'").fetchone()["n"] == 0
```

- [ ] **Step 3:** Run `pytest tests/test_graph_import.py -v`. Expected: FAIL.
- [ ] **Step 4:** Implement `derive.py`, `graph_import.py`, `mkgraph.py`, and the `java_orders` fixture helper in `tests/conftest.py`.
- [ ] **Step 5:** Run the tests. Expected: PASS.
- [ ] **Step 6:** Commit: `git commit -m "feat: idempotent graph import with derived end lines, annotations, external nodes"`

---

### Task 8: Pack model, loader, composition (FR-PACK-01, 02, 03; SP §2)

**Files:**
- Create: `src/codewiki/packs/model.py`, `src/codewiki/packs/loader.py`, `src/codewiki/packs/compose.py`, `src/codewiki/packs/builtins.py`
- Test: `tests/packs/test_loader.py`, `tests/packs/test_compose.py`, `tests/packs/samples/spring/` (the SP §2.2 YAML verbatim + the SP §2.4 `SKILL.md` + `queries/scheduled.scm` + `templates/api-catalog.md`)

**Interfaces:**
- Produces:

```python
TIER_ORDER = ("language", "framework", "platform", "overlay")
class Signal(BaseModel): weight: float; files_any: list[str] | None = None; dependency_any: list[str] | None = None
    import_any: list[str] | None = None; annotation_any: list[str] | None = None; ext_any: list[str] | None = None; path_any: list[str] | None = None
class Detect(BaseModel): min_score: float = 0.6; signals: list[Signal] = []
class ExtractorSpec(BaseModel): id: str; kind: str; impl: str; lang: str | None = None; query: str | dict | None = None
    files: list[str] | None = None; key: str | None = None; attrs: dict[str, str] = {}; confidence: Literal["exact","inferred","ambiguous"] = "exact"
class PageSpec(BaseModel): id: str; doc_type: str; scope: str; title: dict[str, str] | None = None; template: str | None = None
    facts: list[str] = []; generated: list[str] = []; required: bool = False; required_if: dict | None = None
class CheckSpec(BaseModel): id: str; fact: str; rule: str; doc_types: list[str]
class ProbeSpec(BaseModel): fact: str; question: dict[str, str]; answer: str
class PackManifest(BaseModel):   # extra="forbid"; id ^[a-z0-9][a-z0-9-]{1,63}$; version semver
    id: str; version: str; tier: Literal["language","framework","platform","overlay"]; title: str | None = None
    requires: list[str] = []; requires_graph: list[Literal["annotations","external_nodes"]] = []; detect: Detect = Detect()
    fact_kinds: list[str] = []; extract: list[ExtractorSpec] = []; components: list[dict] = []; pages: list[PageSpec] = []
    checks: list[CheckSpec] = []; probes: list[ProbeSpec] = []; disable: list[str] = []; replace: list[str] = []
    glossary: list[dict] = []; naming: list[dict] = []; skill_append: str | None = None
@dataclass class Pack: manifest: PackManifest; skill_md: str; skill_front: dict; skill_sections: dict[str, str]
    templates: dict[str, str]; queries: dict[str, str]; fixtures: dict[str, bytes]; origin: Literal["builtin","uploaded"]
    @property ref -> str   # "id@version"
class PackError(ValueError)
ZIP_LIMITS = {"compressed": 5 * 1024**2, "uncompressed": 20 * 1024**2, "files": 500}
def load_pack(src: Path | bytes, origin: str) -> Pack       # dir or zip bytes
def parse_skill_md(text: str) -> tuple[dict, dict[str, str]] # sections keyed "Concepts", "Write/api_catalog", …
@dataclass class Composite: packs: list[str]; fact_kinds: set[str]; extractors: list[tuple[Pack, ExtractorSpec]]
    pages: dict[str, PageSpec]; checks: dict[str, CheckSpec]; probes: list[ProbeSpec]; guidance: dict[str, str]; requires_graph: set[str]
def compose(packs: list[Pack]) -> Composite
def resolve_active(selected: list[str], library: Mapping[str, Pack]) -> list[Pack]   # adds `requires` closure; PackError names a missing id
# builtins.py
ExtractFn = Callable[["ExtractCtx"], Iterable["Fact"]]
BUILTINS: dict[str, ExtractFn]
def builtin(name: str) -> Callable[[ExtractFn], ExtractFn]
```

- **Loader** (review focus 1): it rejects with `PackError`:
  - zip entries with absolute paths, `..` segments, or symlink mode bits (`external_attr >> 16` & `0o170000 == 0o120000`);
  - totals over `ZIP_LIMITS` (checked from headers before extracting, and enforced again while reading);
  - a missing `pack.yaml` or `SKILL.md`;
  - `SKILL.md` front matter without `name` or `description`, or with `name != manifest.id`.
- **Composition** follows FR-PACK-02 / SP §2.5:
  - Packs sort by `TIER_ORDER`, then `id`.
  - Pages with the same `id` merge field by field (later tier wins per non-default field).
  - Checks, probes and fact kinds are unions; `disable` removes ids from earlier tiers.
  - Guidance sections append in order. `replace: [section]` replaces that section's earlier text. `skill_append` is parsed as Markdown sections and appended last.

- [ ] **Step 1: Write failing tests**

```python
def test_load_sample_pack():
    p = load_pack(SAMPLES / "spring", origin="builtin")
    assert p.manifest.extract[0].impl == "builtin:spring_mappings"
    assert "Write/api_catalog" in p.skill_sections and p.queries["queries/scheduled.scm"]

def test_skill_front_matter_required(tmp_path):
    d = copy_sample(tmp_path, "spring"); (d / "SKILL.md").write_text("## Concepts\n")
    with pytest.raises(PackError, match="name"): load_pack(d, origin="uploaded")

@pytest.mark.parametrize("entry", ["../evil.txt", "/abs.txt"])
def test_zip_traversal_rejected(entry):                       # review focus 1
    with pytest.raises(PackError): load_pack(zip_of({"pack.yaml": Y, "SKILL.md": S, entry: b"x"}), origin="uploaded")

def test_zip_symlink_and_bomb_rejected():
    with pytest.raises(PackError): load_pack(zip_with_symlink(), origin="uploaded")
    with pytest.raises(PackError): load_pack(zip_of({"pack.yaml": Y, "SKILL.md": S, "big": b"0" * (20 * 1024**2 + 1)}), origin="uploaded")

def test_compose_order_and_merge():
    c = compose([pk("fw", tier="framework", pages=[{"id": "p", "doc_type": "x", "scope": "repo", "required": True}], guidance="## Write\nB\n"),
                 pk("lang", tier="language", pages=[{"id": "p", "doc_type": "x", "scope": "repo", "template": "t.md"}], guidance="## Write\nA\n"),
                 pk("ov", tier="overlay", guidance="## Write\nC\n")])
    assert c.packs == ["lang@1.0.0", "fw@1.0.0", "ov@1.0.0"]
    assert c.pages["p"].template == "t.md" and c.pages["p"].required is True
    assert c.guidance["Write"].split() == ["A", "B", "C"]

def test_compose_replace_and_disable():
    c = compose([pk("lang", tier="language", guidance="## Pitfalls\nold\n", checks=[{"id": "k", "fact": "f", "rule": "each_mentioned_in", "doc_types": ["x"]}]),
                 pk("fw", tier="framework", guidance="## Pitfalls\nnew\n", replace=["Pitfalls"], disable=["k"])])
    assert c.guidance["Pitfalls"].strip() == "new" and "k" not in c.checks

def test_requires_closure():
    lib = {"java": pk("java", tier="language"), "spring": pk("spring", tier="framework", requires=["java"])}
    assert [p.manifest.id for p in resolve_active(["spring"], lib)] == ["java", "spring"]
    with pytest.raises(PackError, match="kotlin"): resolve_active(["spring", "kotlin"], lib)
```

- [ ] **Step 2:** Run `pytest tests/packs/test_loader.py tests/packs/test_compose.py -v`. Expected: FAIL.
- [ ] **Step 3:** Implement. Test helpers `pk`, `zip_of`, `zip_with_symlink` live in `tests/packs/conftest.py`.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: pack model, safe loader, tier composition"`

---

### Task 9: Attribute expressions and graph-query DSL (SP §2.2, SP §6)

**Files:**
- Create: `src/codewiki/packs/exprs.py`, `src/codewiki/packs/graph_query.py`
- Test: `tests/packs/test_exprs.py`, `tests/packs/test_graph_query.py`

**Interfaces:**
- Produces:

```python
class ExprError(ValueError)
class Expr:
    def eval(self, env: Mapping[str, Any]) -> str | None
def compile_expr(src: str) -> Expr
def render_key(template: str, env: Mapping[str, Any]) -> str | None      # "{path}:{@key}" → None if any placeholder is None
class GraphQueryError(ValueError)
@dataclass(frozen=True) class NodeRow: id: str; kind: str; name: str; qualified_name: str | None; file: str | None
    start_line: int | None; end_line: int | None; lang: str | None; attrs: dict
def compile_graph_query(q: dict) -> tuple[str, list]                    # SQL predicate over alias n, params
def run_graph_query(conn, graph_version: str, run_id: str, repo_id: str, q: dict, limit: int = 50000) -> tuple[list[NodeRow], bool]   # (rows ordered by file,start_line,id; truncated)
```

- **Expression grammar** (`exprs.py`):

```
expr     := primary ('??' primary)*            # first non-None, non-empty value
primary  := STRING                             # '...' or "..."
          | '@' IDENT                          # ts-query capture text
          | IDENT '(' expr (',' expr)* ')' ('.' IDENT)?   # functions; annotation(X) returns args dict, .arg selects
          | IDENT ('.' IDENT)*                 # env fields: name qualified_name file kind lang path enclosing attrs.<k>
functions: annotation(NAME) · snake(e) · lower(e) · upper(e) · strip_quotes(e) · basename(e)
```

- **Graph-query operators** (SP §6):
  - `node_kind`, `name`, `name_regex`, `qualified_name_regex`, `annotation_any` (`n.attrs->'annotations' @> '[{"name": X}]'`, OR-ed), `path_glob`, `lang`;
  - `has_edge {relation, to|from: <query>}` (EXISTS on `g_edge` joined to `g_node` with the nested predicate);
  - `facts_any` (EXISTS on `fact` for the same `run_id`/`repo_id` with `node_id = n.id`);
  - `all` / `any` / `not` combinators.
  - Unknown operators raise `GraphQueryError`.
  - Regexes use PostgreSQL `~`.
  - Globs translate to anchored POSIX regex (`**` → `.*`, `*` → `[^/]*`, `?` → `[^/]`).
  - `select` is ignored (rows always return all `NodeRow` fields).

- [ ] **Step 1: Write failing tests**

```python
def test_expr_coalesce_and_annotation():
    e = compile_expr("annotation(Table).name ?? snake(name)")
    assert e.eval({"name": "OrderItem", "attrs": {"annotations": []}}) == "order_item"
    assert e.eval({"name": "OrderItem", "attrs": {"annotations": [{"name": "Table", "args": {"name": "orders"}}]}}) == "orders"
def test_expr_capture_and_key():
    assert compile_expr("@cron").eval({"@cron": "0 0 * * *"}) == "0 0 * * *"
    assert render_key("{path}:{@key}", {"path": "a.ts", "@key": "apiUrl"}) == "a.ts:apiUrl"
    assert render_key("{@missing}", {}) is None
def test_expr_syntax_error():
    with pytest.raises(ExprError): compile_expr("annotation(")
def test_graph_query_unknown_operator():
    with pytest.raises(GraphQueryError): compile_graph_query({"nod_kind": ["class"]})

@pytest.mark.pg
def test_graph_query_annotation_and_edge(pg, imported_java_orders):
    rows, trunc = run_graph_query(pg.conn(), imported_java_orders.gv, RUN, REPO,
                                  {"node_kind": ["class"], "annotation_any": ["Entity", "Table"]})
    assert [r.name for r in rows] == ["Order"] and not trunc
    rows, _ = run_graph_query(pg.conn(), imported_java_orders.gv, RUN, REPO,
                              {"node_kind": ["method"], "has_edge": {"relation": "calls", "to": {"name_regex": "^find"}}})
    assert {r.name for r in rows} == {"get"}

@pytest.mark.pg
def test_graph_query_limit_truncates(pg, imported_java_orders):
    rows, trunc = run_graph_query(pg.conn(), imported_java_orders.gv, RUN, REPO, {"node_kind": ["method"]}, limit=1)
    assert len(rows) == 1 and trunc
```

- [ ] **Step 2:** Run the tests. Expected: FAIL.
- [ ] **Step 3:** Implement. `snake("OrderItem") == "order_item"`, `snake("HTTPServer") == "http_server"`.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: pack attribute expressions and graph-query DSL"`

---

### Task 10: Fact model, extractor runner, core facts, components (FR-FACT-01..20; AC-02 part 3, AC-04 part 1)

**Files:**
- Create: `src/codewiki/facts/model.py`, `src/codewiki/facts/manifests.py`, `src/codewiki/facts/core.py`, `src/codewiki/facts/components.py`, `src/codewiki/packs/extract.py`
- Test: `tests/facts/test_manifests.py`, `tests/facts/test_core.py`, `tests/facts/test_extract.py`, `tests/facts/test_components.py`

**Interfaces:**
- Consumes: `Composite`, `BUILTINS` (Task 8), `compile_expr`/`render_key`/`run_graph_query` (Task 9), `QueryPool` (Task 6), `SnapshotFiles` (Task 4), `ensure_features` (Task 7).
- Produces:

```python
@dataclass(frozen=True, order=True) class Evidence: path: str; start: int; end: int
@dataclass(frozen=True) class Fact: kind: str; key: str; attrs: dict; evidence: tuple[Evidence, ...]; pack: str
    confidence: str = "exact"; node_id: str | None = None; unit: str = "main"
@dataclass class ExtractCtx: conn; run_id: str; repo_id: str; graph_version: str; unit: str; path_prefix: str
    files: SnapshotFiles; pool: QueryPool; pack: Pack; facts: list[Fact]
class ExtractError(ValueError)
CORE_PACK = "core@1"
def run_extractors(conn, run_id, repo_id, graph_version, unit: str, path_prefix: str, files: SnapshotFiles,
                   pool: QueryPool, composite: Composite) -> list[Fact]
def store_facts(conn, run_id: str, repo_id: str, facts: list[Fact], redactor: Redactor) -> int
# manifests.py
@dataclass class Manifest: path: str; kind: str; name: str; deps: set[str]; modules: list[str]
def parse_manifest(path: str, text: str) -> Manifest | None
# components.py
@dataclass class Component: key: str; name: str; kind: str; files: list[str]; node_ids: list[str]; stats: dict
def build_components(conn, run_id, repo_id, graph_version, files: SnapshotFiles, facts: list[Fact],
                     max_files: int = 150, min_files: int = 3) -> list[Component]
```

- **`run_extractors` order:**
  1. `ensure_features(composite.requires_graph)`;
  2. core builtins (`build_units`, `entry_points`, `config_keys`);
  3. pack extractors in composite order.
  - Each extractor sees the facts emitted before it (`ctx.facts`).
  - Facts with evidence outside `path_prefix` are dropped.
  - A fact without evidence raises `ExtractError(f"{pack}:{extractor.id} emitted fact without evidence")`.
  - Same `(kind, key)`: evidence is unioned and sorted, and `attrs`/`node_id` come from the fact with the smallest first evidence.
  - Output is sorted by `(kind, key)`.
- **`ts-query`:**
  - Runs over `files.paths()` matching `spec.files` (default: all files whose `lang_for == spec.lang`).
  - Env per match: `@<capture>`, `path`, `enclosing`. `enclosing` is the `qualified_name or name` of the smallest `g_node` in that file whose span contains the match.
  - Default key: `enclosing` node id, else `"{path}:{start}"`.
  - Evidence: the match span.
- **`graph-query`:**
  - Env = `NodeRow` fields.
  - Default key: `qualified_name or id`.
  - Evidence: the node span; rows without `start_line` are skipped.
  - `node_id` = row id.
- **`store_facts`:** upserts on the PK. It passes `key` and every string in `attrs` (recursively) through `redactor.redact_value`.
- **Core facts:**
  - **`build_units` (FR-FACT-10):** `parse_manifest` handles:
    - `pom.xml` (artifactId, modules, `groupId:artifactId` deps);
    - `build.gradle(.kts)` (`implementation|api|compile ['"]g:a`);
    - `package.json` (name, workspaces, dependencies + devDependencies keys);
    - `go.mod` (module, require paths);
    - `*.sln` (Project lines);
    - `*.csproj` (PackageReference Include, ProjectReference, TargetFramework/TargetFrameworkVersion);
    - `packages.config`, `*.vcxproj`, `*.dsp`/`*.dsw`;
    - `CMakeLists.txt` (`add_executable|add_library` names);
    - `Makefile` (target lines `^[A-Za-z0-9_.-]+:`).
    - One `build.unit` fact per manifest: key = manifest directory (`.` for root), attrs `{kind, name, deps: sorted}`, evidence = manifest line 1..min(lines, 40).
  - **`entry_points` (FR-FACT-11):** graph-query `name in {main, Main, WinMain, wWinMain, _tmain, wmain}` with `node_kind` function or method → `entry.point`, key = node id, attrs `{kind: "main"}`.
  - **`config_keys` (FR-FACT-13):**
    - files: `*.properties`, `*.yml`/`*.yaml` (incl. compose, k8s, Helm), `appsettings*.json`, `web.config`/`app.config` (`<add key value>`, `<connectionStrings><add name connectionString>`), `.env.example`, `Kconfig`/`*defconfig` (`CONFIG_X=`);
    - YAML is flattened to dotted keys with `[i]` for lists, evidence line from `yaml.compose` marks;
    - `config.key` key = `"<file>:<dotted.key>"`, attrs `{value: redactor.redact_config_value(key, value), env}`;
    - `env` comes from the file-name profile (`application-prod.yml` → `prod`, `appsettings.Development.json` → `Development`), else `null`.
- **Components (FR-FACT-20):**
  - Each file goes to the deepest `build.unit` directory containing it (else `.`).
  - A unit with > `max_files` files is split by majority graph community of its files' nodes, or by first directory level under the unit when there are no communities.
  - Groups with < `min_files` files merge into their parent directory's group (the unit root at most).
  - Key = unit dir or `unit dir#<community id>` / `unit dir/<subdir>`.
  - `stats = {files, loc, fan_in, fan_out}` (sum over nodes).
  - Results are stored in `component`.
  - Pack `components` rules are parsed but not applied in P1a.

- [ ] **Step 1: Write failing tests**

```python
def test_parse_pom_and_csproj():
    m = parse_manifest("pom.xml", POM_WITH_MODULES_AND_SPRING)
    assert m.modules == ["orders", "billing"] and "org.springframework.boot:spring-boot-starter-web" in m.deps
    m = parse_manifest("App/App.csproj", CSPROJ)
    assert "Newtonsoft.Json" in m.deps and m.kind == "csproj"

@pytest.mark.pg
def test_core_facts_on_java_orders(pg, imported_java_orders):
    facts = imported_java_orders.extract(packs=[])
    keys = {(f.kind, f.key) for f in facts}
    assert ("build.unit", ".") in keys and ("build.unit", "orders") in keys
    pw = next(f for f in facts if f.key == "orders/src/main/resources/application.yml:spring.datasource.password")
    assert pw.attrs["value"] == "«redacted:password»"
    assert any(f.kind == "entry.point" for f in facts)

@pytest.mark.pg
def test_ac02_derived_fallback_same_facts(pg, java_orders):
    pack = declarative_pack(extract=[{"id": "ents", "kind": "data.entity", "impl": "graph-query",
                                      "query": {"node_kind": ["class"], "annotation_any": ["Entity"]},
                                      "attrs": {"table": "annotation(Table).name ?? snake(name)"}}], requires_graph=["annotations"])
    full = java_orders.import_and_extract(pg, graph="graph.json", packs=[pack])
    derived = java_orders.import_and_extract(pg, graph="graph-noannot.json", packs=[pack])
    strip = lambda fs: [(f.kind, f.key, f.attrs, f.evidence) for f in fs if f.kind == "data.entity"]
    assert strip(full) == strip(derived) == [("data.entity", "com.acme.orders.Order", {"table": "orders"}, ANY_EVIDENCE)]

@pytest.mark.pg
def test_fact_without_evidence_rejected(pg, imported_java_orders):
    with pytest.raises(ExtractError, match="without evidence"):
        imported_java_orders.extract(packs=[pack_with_builtin("emit_no_evidence")])

@pytest.mark.pg
def test_extraction_deterministic(pg, imported_java_orders):
    assert imported_java_orders.extract(packs=[]) == imported_java_orders.extract(packs=[])

def test_components_split_and_merge(tmp_path):
    comps = build_components_from_layout({"svc/pom.xml": 1, "svc/a/": 160, "svc/b/": 2, "lib/pom.xml": 1, "lib/x/": 5})
    assert {c.key for c in comps} == {"svc/a", "svc", "lib"}     # svc split by dir (>150), svc/b (2 files) merged into svc
```

- [ ] **Step 2:** Run `pytest tests/facts -v`. Expected: FAIL.
- [ ] **Step 3:** Implement. Register the three core builtins with `@builtin("build_units")` etc. They always run; they are not declared in pack.yaml.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: fact model, extractor runner, core facts, components"`

---

### Task 11: Detection, presets, app units, unknown-stack report (FR-PACK-10, 11, 14, 15; SP §4)

**Files:**
- Create: `src/codewiki/detect.py`
- Test: `tests/test_detect.py`

**Interfaces:**
- Consumes: `Pack` (Task 8), `parse_manifest` (Task 10), `SnapshotFiles` (Task 4), imported graph tables (Task 7).
- Produces:

```python
PRESETS: dict[str, list[str | list[str]]]   # SP §4 verbatim; a nested list = "any one of"; wave-2 ids kept (unresolvable until shipped)
@dataclass class UnitProposal: unit: str; path_prefix: str; preset: str | None; extra_packs: list[str]; score: float
@dataclass class Detection: scores: dict[str, dict[str, float]]      # build-unit dir -> pack id -> score
    units: list[UnitProposal]; unknown_stack: list[dict]               # [{name, kind: 'dependency'|'import', count}]
def score_pack(pack: Pack, files: list[str], deps: set[str], imports: set[str], annotations: set[str]) -> float
def detect(conn, graph_version: str, files: SnapshotFiles, library: list[Pack], presets: Mapping = PRESETS) -> Detection
def store_detection(conn, run_id: str, repo_id: str, d: Detection) -> None
```

- **`score_pack`:** sum of weights of matched signals divided by the sum of all signal weights (0 when no signals).
  - `files_any`: glob on basenames or paths.
  - `dependency_any`: `fnmatch` against manifest deps of that build unit.
  - `import_any`: external node qualified names / derived imports of the unit's files.
  - `annotation_any`: annotation names of nodes in the unit.
  - `ext_any`: extensions present.
  - `path_any`: path globs.
- **Per build unit:**
  - Packs with score ≥ `min_score` are "proposed".
  - Preset = the preset whose every element resolves (a pack id proposed, or any of a nested list proposed) with the highest mean score; ties break on preset name.
  - `extra_packs` = proposed packs not in the preset, sorted.
- **Units:**
  - If every build unit yields the same preset (or None), there is one unit `main`, prefix `""`.
  - Otherwise there is one unit per build unit with a distinct preset: unit name = slug of the build unit dir (`[a-z0-9-]{1,32}`, deduplicated with `-2`), prefix = dir + `/`.
  - Order by prefix.
- **Unknown stack:** deps and external imports matched by no pack's `dependency_any`/`import_any` pattern, top 20 by count, then name.

- [ ] **Step 1: Write failing tests**

```python
LIB = [pk("lang-x", tier="language", detect={"min_score": 0.5, "signals": [{"ext_any": [".java"], "weight": 1}]}),
       pk("fw-y", tier="framework", requires=["lang-x"], detect={"min_score": 0.6, "signals": [
           {"dependency_any": ["org.springframework.boot:*"], "weight": 0.5}, {"annotation_any": ["SpringBootApplication"], "weight": 0.5}]}),
       pk("fe-z", tier="framework", detect={"min_score": 0.6, "signals": [{"dependency_any": ["@angular/core"], "weight": 1}]})]
TEST_PRESETS = {"be-y": ["lang-x", "fw-y"], "fe-z": ["fe-z"]}

def test_score_normalized():
    assert score_pack(LIB[1], ["A.java"], {"org.springframework.boot:spring-boot-starter-web"}, set(), set()) == 0.5

@pytest.mark.pg
def test_single_unit_repo(pg, imported_java_orders):
    d = detect(pg.conn(), imported_java_orders.gv, imported_java_orders.files(), LIB, presets=TEST_PRESETS)
    assert [(u.unit, u.path_prefix, u.preset) for u in d.units] == [("main", "", "be-y")]

@pytest.mark.pg
def test_monorepo_two_units(pg, imported_mono):      # fixture: backend/pom.xml (spring) + web/package.json (@angular/core, left-pad)
    d = detect(pg.conn(), imported_mono.gv, imported_mono.files(), LIB, presets=TEST_PRESETS)
    assert [(u.unit, u.path_prefix, u.preset) for u in d.units] == [("backend", "backend/", "be-y"), ("web", "web/", "fe-z")]
    assert {"name": "left-pad", "kind": "dependency", "count": 1} in d.unknown_stack
```

- [ ] **Step 2:** Run `pytest tests/test_detect.py -v`. Expected: FAIL.
- [ ] **Step 3:** Implement. Add fixture `tests/fixtures/repos/mono/` with a generated `graph.json`.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: preset detection with app units and unknown-stack report"`

---

### Task 12: Pack validation (FR-PACK-13; SP §2.6; AC-55 core)

**Files:**
- Create: `src/codewiki/packs/validate.py`
- Test: `tests/packs/test_validate.py`, `tests/packs/samples/decl-ok/` (declarative pack with `fixtures/`)

**Interfaces:**
- Consumes: Tasks 6–11.
- Produces:

```python
@dataclass class ValidationReport: ok: bool; errors: list[str]; fixture: dict | None = None   # fixture: {"facts_expected": n, "missing": [...], "preset": ...}
def validate_pack(pack: Pack, *, conn_factory: Callable[[], Connection], pool: QueryPool, library: Mapping[str, Pack]) -> ValidationReport
```

- **Checks, in order** (all errors collected, not just the first):
  1. Each `ts-query` file exists in `pack.queries` and `compile_query` passes for its `lang`.
  2. Each `graph-query` passes `compile_graph_query`.
  3. Each `builtin:<name>` exists in `BUILTINS`; else the error is `builtin extractor '<name>' is not in this release`.
  4. Every extractor `kind` is in `fact_kinds` or a core kind (SP §3).
  5. `key`/`attrs` expressions compile.
  6. Each template renders in `jinja2.sandbox.SandboxedEnvironment` with sample data `{repo: {name: "sample"}, page: {title: "T"}, facts: []}`; a `SecurityError` or exception is an error.
  7. Fixtures, when `fixtures/repo/` exists:
     - import `fixtures/graph.json` under graph version `fixture:<id>@<version>`;
     - run detection + extraction with `resolve_active([pack.id], library ∪ {pack})` in a scratch `run` row (status `VALIDATION`, workspace `__validation__`, created on demand, deleted afterwards);
     - every entry of `fixtures/expected_facts.json` (`[{kind, key, attrs?}]`, attrs compared as a subset) must be present;
     - `fixtures/expected_preset.json`, if present, is `{"min_score": {pack_id: x}}` and each score must be ≥ x.
- The scratch run never conflicts with a real workspace because `__validation__` is reserved: settings validation (Task 18) rejects that name.

- [ ] **Step 1: Write failing tests**

```python
@pytest.mark.pg
def test_ac55_absent_builtin_rejected(pg, pool):
    rep = validate_pack(pk_from_yaml(extract=[{"id": "x", "kind": "entry.point", "impl": "builtin:nope"}]), conn_factory=pg.connect, pool=pool, library={})
    assert not rep.ok and "builtin extractor 'nope' is not in this release" in rep.errors

@pytest.mark.pg
def test_ac55_declarative_pack_with_fixtures_validates(pg, pool):
    rep = validate_pack(load_pack(SAMPLES / "decl-ok", origin="uploaded"), conn_factory=pg.connect, pool=pool, library={})
    assert rep.ok, rep.errors
    assert rep.fixture["missing"] == []

@pytest.mark.pg
def test_fixture_mismatch_blocks(pg, pool):
    rep = validate_pack(with_expected(SAMPLES / "decl-ok", extra={"kind": "data.entity", "key": "Nope"}), conn_factory=pg.connect, pool=pool, library={})
    assert not rep.ok and rep.fixture["missing"] == [{"kind": "data.entity", "key": "Nope"}]

def test_template_sandbox(pool):
    rep = validate_pack(pk_with_template("{{ ''.__class__.__mro__[1].__subclasses__() }}"), conn_factory=None, pool=pool, library={})
    assert not rep.ok and any("template" in e for e in rep.errors)

def test_bad_query_rejected(pool):
    rep = validate_pack(pk_with_query("java", "(no_such_node) @x"), conn_factory=None, pool=pool, library={})
    assert not rep.ok
```

- [ ] **Step 2:** Run `pytest tests/packs/test_validate.py -v`. Expected: FAIL.
- [ ] **Step 3:** Implement.
  - `decl-ok` = a framework pack:
    - `graph-query` → `data.entity` (`annotation_any: [Entity]`);
    - `ts-query` → `job.scheduled` (java `@Scheduled` method, `attrs: {cron: "@cron"}`).
  - Its fixture repo is a 3-file Java project with a `mkgraph`-generated `graph.json`.
  - A step that does not need the DB (no fixtures) runs with `conn_factory=None`.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: pack validation with sandboxed templates and fixture runs"`

---

### Task 13: Wave-1 language packs (SP §5.1)

**Files:**
- Create: `src/codewiki/packs/library_builtin/{ts-js,java,go,c,cpp,csharp}/` each with `pack.yaml`, `SKILL.md`, `queries/*.scm` where listed, `fixtures/repo/**`, `fixtures/graph.json`, `fixtures/expected_facts.json`, `fixtures/expected_preset.json`
- Test: `tests/packs/test_language_packs.py`

**Interfaces:**
- Consumes: `validate_pack` (Task 12).
- Produces: six packs, tier `language`, version `1.0.0`, `origin=builtin`. Pack content:

| Pack | detect signals (weight) · `min_score` | Extractors (beyond core) | Fixture must yield (expected_facts.json) |
|---|---|---|---|
| `ts-js` | `ext_any [.ts,.tsx,.js,.jsx,.mjs]` 0.6, `files_any [package.json]` 0.4 · 0.6 | `env_config`: ts-query (typescript), files `**/environment*.ts`, object-literal `property_identifier @key` + value `@value` → `config.key`, key `{path}:{@key}`, attrs `{value: "@value", env: "basename(path)"}` | `build.unit .` (package.json); `config.key src/environments/environment.prod.ts:apiUrl`; `apiKey` value redacted |
| `java` | `ext_any [.java]` 0.5, `files_any [pom.xml, build.gradle, build.gradle.kts]` 0.5 · 0.5 | none | 2 Maven `build.unit`s; `entry.point` for `public static void main`; `config.key` with redacted password |
| `go` | `files_any [go.mod]` 0.5, `ext_any [.go]` 0.5 · 0.5 | `goroutines`: ts-query `(go_statement (call_expression function: (_) @callee)) @match` → `concurrency.goroutine`, key `{enclosing}#{@callee}`; `channels`: `make(chan T)` assignment → `concurrency.channel`, key `{enclosing}#{@name}` | `build.unit .` (go.mod); `entry.point main.main`; 1 goroutine, 1 channel |
| `c` | `ext_any [.c,.h]` 0.6, `files_any [Makefile, CMakeLists.txt]` 0.4 · 0.6 | `macros`: `(preproc_def name: (identifier) @name) @match` → `c.macro`, key `{@name}` | Makefile `build.unit`; `entry.point main`; `c.macro BOARD_V2` |
| `cpp` | `ext_any [.cpp,.cc,.cxx,.hpp,.hh]` 0.6, `files_any [CMakeLists.txt, *.vcxproj, *.dsp]` 0.4 · 0.6 | none | CMake `build.unit` with targets; `entry.point` for `WinMain` |
| `csharp` | `ext_any [.cs]` 0.5, `files_any [*.csproj, *.sln]` 0.5 · 0.5 | none | `.csproj` `build.unit` with `TargetFrameworkVersion v4.8`; `entry.point Main`; `config.key appsettings.json:ConnectionStrings.Main` redacted |

- The fact kinds `concurrency.goroutine`, `concurrency.channel` and `c.macro` are declared in each pack's `fact_kinds`.
- **`SKILL.md` requirements:**
  - front matter `name` = pack id;
  - `description` one sentence, "Use when …";
  - the six sections `Concepts`, `Where to look`, `Summarize`, `Write`, `Pitfalls`, `Glossary seeds`;
  - ≤ 150 lines;
  - legacy notes where relevant: VC6 `.dsp`, `.NET Framework` `packages.config`, K&R C.

- [ ] **Step 1: Write the failing test**

```python
@pytest.mark.pg
@pytest.mark.parametrize("pack_id", ["ts-js", "java", "go", "c", "cpp", "csharp"])
def test_builtin_language_pack_valid(pg, pool, builtin_library, pack_id):
    rep = validate_pack(builtin_library[pack_id], conn_factory=pg.connect, pool=pool, library=builtin_library)
    assert rep.ok, rep.errors
    assert rep.fixture["missing"] == []
```

- [ ] **Step 2:** Run `pytest tests/packs/test_language_packs.py -v`. Expected: FAIL (packs absent).
- [ ] **Step 3:** Write the six pack folders and fixtures. Generate each `graph.json` with `tests/tools/mkgraph.py`. Hand-write `expected_facts.json` from the "Fixture must yield" column; do not dump generated output.
- [ ] **Step 4:** Run the test. Expected: PASS for all six.
- [ ] **Step 5:** Commit: `git commit -m "feat: wave-1 language packs with fixtures"`

---

### Task 14: Linker: contracts, FE→BE, flows (FR-FACT-40..42)

**Files:**
- Create: `src/codewiki/link.py`
- Test: `tests/test_link.py`

**Interfaces:**
- Consumes: `fact`, `g_edge`, `run_repo.units` rows.
- Produces:

```python
def normalize_http(method: str, path: str) -> str      # "GET /orders/{}"
def normalize_topic(name: str, config: Mapping[str, str]) -> tuple[str | None, bool]   # (topic, resolved_via_config)
@dataclass class LinkStats: contracts: int; matched: dict[str, int]; unresolved: int; fe_be: int; flows: int
def link(conn, run_id: str, max_depth: int = 6) -> LinkStats
```

- **`normalize_http`:**
  - The method is upper-cased.
  - Scheme/host and query string are dropped; `//` collapses; the trailing `/` is dropped (root stays `/`).
  - Path params `{x}`, `:x`, `<x>`, `${…}` → `{}`.
  - A segment that is a non-literal expression → `*`.
  - A path with no literal segment at all → key `METHOD *`, which means unresolved.
- **Contract matching** runs per protocol:
  - HTTP: `contract.http.provides` ↔ `.consumes`, after the consumer path has had its resolved base URL (attr `base_url`) stripped.
  - gRPC and SOAP: by key.
  - Messaging: `messaging.producer` ↔ `.consumer` by `broker:topic`, after resolving `${key}` placeholders from `config.key` facts of the same repo.
- **Match labels:**
  - `exact` for equal normalized keys;
  - `config` when either side was resolved through config;
  - `pattern` when a consumer `*` segment matches any one provider segment;
  - otherwise one `link` row with `to_fact NULL`, `match 'unresolved'`.
- `from_fact`/`to_fact` text = `"<repo_id>|<kind>|<key>"`.
- A link is `kind='fe_be'` when the consumer's repo unit preset starts with `fe-`; otherwise `contract`.
- **Flows (FR-FACT-42):**
  - For every `ui.action` fact with `attrs.handler` naming a node id, run BFS over `g_edge` `calls` with confidence in (`exact`, `inferred`).
  - Neighbours are visited sorted by id, with a visited set; depth ≤ `max_depth`.
  - Terminals = nodes referenced by `contract.*.consumes`, `messaging.producer`, `data.entity` or `data.query` facts.
  - Each start yields one `flow` fact: key = start fact key, attrs `{path: [node ids of the shortest path to each terminal, first 20 terminals by id], ends: [fact keys]}`, evidence = start fact evidence. A `link` row with `kind='flow'` is written per terminal.
  - Only the run's repos are linked in P1a; current publications of other repos join in P1b (FR-FACT-40).
  - `link()` deletes the run's previous `link` and `flow` rows first, so it is idempotent.

- [ ] **Step 1: Write failing tests** (synthetic facts inserted directly; framework packs arrive in P1c)

```python
def test_normalize_http():
    assert normalize_http("get", "https://x/api/orders/${id}?q=1") == "GET /api/orders/{}"
    assert normalize_http("GET", "/orders/{id}/") == "GET /orders/{}"
    assert normalize_http("POST", "${url}") == "POST *"

@pytest.mark.pg
def test_ac05_shape_exact_fe_be(pg, two_repo_run):
    two_repo_run.fact("be", "contract.http.provides", "GET /orders/{}", {"handler": "OrderController.get"})
    two_repo_run.fact("fe", "contract.http.consumes", "GET https://shop/api/orders/{}", {"base_url": "https://shop/api"})
    two_repo_run.fact("fe", "contract.http.consumes", "POST *", {})
    two_repo_run.units(fe="fe-angular", be="be-java-spring")
    st = link(pg.conn(), two_repo_run.id)
    assert st.fe_be == 1 and st.unresolved == 1
    assert two_repo_run.links("fe_be") == [("fe|contract.http.consumes|GET https://shop/api/orders/{}", "be|contract.http.provides|GET /orders/{}", "exact")]

@pytest.mark.pg
def test_ac06_shape_topic_via_config(pg, two_repo_run):
    two_repo_run.fact("node", "messaging.producer", "kafka:${topics.orders}", {})
    two_repo_run.fact("node", "config.key", "config/default.yml:topics.orders", {"value": "orders.v1"})
    two_repo_run.fact("java", "messaging.consumer", "kafka:orders.v1", {"handler": "OrderListener.on"})
    link(pg.conn(), two_repo_run.id)
    assert two_repo_run.links("contract")[0][2] == "config"

@pytest.mark.pg
def test_flow_bfs_depth_and_cycles(pg, flow_graph):     # action → h → s → r (data.query on r), plus cycle s → h
    st = link(pg.conn(), flow_graph.run_id, max_depth=6)
    f = flow_graph.fact("flow", "Form1#btnSave")
    assert st.flows == 1 and f.attrs["path"] == ["h", "s", "r"] and f.attrs["ends"] == ["r"]
    assert link(pg.conn(), flow_graph.run_id, max_depth=1).flows == 0
```

- [ ] **Step 2:** Run `pytest tests/test_link.py -v`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: contract, FE-BE and flow linking"`

---

### Task 15: Job queue (FR-JOB-01, 03..07, 11; AC-50)

**Files:**
- Create: `src/codewiki/jobs/queue.py`
- Test: `tests/jobs/test_queue.py`

**Interfaces:**
- Produces:

```python
@dataclass class Job: id: int; run_id: str; repo_id: str | None; kind: str; payload: dict; worker_class: str
    attempts: int; max_attempts: int
WORKER_CLASS = {"run.admit": "cpu", "repo.import": "cpu", "repo.detect": "cpu", "repo.facts": "cpu", "run.link": "cpu",
                "run.finalize": "cpu", "repo.summarize": "llm", "repo.rollup": "llm", "repo.plan": "llm", "page.write": "llm", "repo.publish": "cpu", "repo.evaluate": "cpu"}
TIMEOUT_MIN = {"run.admit": 5, "repo.import": 30, "repo.detect": 10, "repo.facts": 60, "run.link": 60, "run.finalize": 5,
               "repo.summarize": 20, "repo.rollup": 30, "repo.plan": 15, "page.write": 10, "repo.publish": 30, "repo.evaluate": 60}
LLM_KINDS = {k for k, v in WORKER_CLASS.items() if v == "llm"}
class LostLease(Exception)
def enqueue(cur, run_id: str, kind: str, payload: dict | None = None, repo_id: str | None = None,
            priority: int = 100, not_before: datetime | None = None) -> int | None          # None on duplicate (job_once)
def claim_job(conn, worker_class: str, worker_id: str, lease_s: int = 90) -> Job | None
def heartbeat(conn, job: Job, worker_id: str, lease_s: int = 90) -> bool
def complete_job(cur, job: Job, worker_id: str) -> None       # raises LostLease if not (running, worker_id)
def fail_job(conn, job: Job, worker_id: str, error: str, transient: bool, rng=random.random) -> Literal["retry", "failed"]
def fanin_init(cur, run_id: str, key: str, count: int, next_kind: str, next_repo_id: str | None = None, next_payload: dict | None = None) -> None
def fanin_done(cur, run_id: str, key: str) -> int             # remaining after decrement; at 0 enqueues next_* once
def reap(conn, max_run_hours: int = 24) -> dict[str, int]      # {"requeued", "failed", "timed_out", "runs_cancelled"}
def cancel_run(conn, run_id: str) -> str                       # resulting run status
```

- **Claim SQL** (FR-JOB-01, `fair_rank` = running jobs of the same run):

```sql
UPDATE job SET status='running', worker_id=%(w)s, attempts=attempts+1, started_at=now(),
       lease_until=now()+make_interval(secs=>%(lease)s), deadline=now()+make_interval(mins=>%(timeout)s)
WHERE id = (SELECT j.id FROM job j JOIN run r ON r.id=j.run_id
            WHERE j.status='queued' AND j.worker_class=%(cls)s AND j.not_before<=now() AND r.status='RUNNING'
            ORDER BY j.priority, (SELECT count(*) FROM job x WHERE x.run_id=j.run_id AND x.status='running'), j.created_at, j.id
            FOR UPDATE OF j SKIP LOCKED LIMIT 1)
RETURNING *;
```

  - `timeout` is looked up per kind (pass a `CASE` or claim first and then set `deadline` in the same statement via a CTE).
  - `run.admit` jobs may claim while the run is `PENDING`: the predicate is `r.status='RUNNING' OR j.kind='run.admit'`.
  - Mark it: `# ponytail: correlated count per candidate; keep a running counter on run if p95 > 50 ms`.
- **Backoff:** `delay = min(30 * 2**(attempts-1), 900)` seconds × uniform(0.8, 1.2). Permanent errors, or `attempts >= max_attempts`, give `failed`.
- **Reaper:**
  - `running` with `lease_until < now()` → back to `queued` if `attempts < max_attempts`, else `failed` (`error='lease expired'`).
  - `running` with `deadline < now()` → `failed` (`error='timeout'`).
  - Runs `RUNNING` with `started_at < now() - max_run_hours` → `cancel_run` with `run.error='max_run_hours'`.
- **`cancel_run`:**
  - The run goes to `CANCELLING` and queued jobs to `cancelled`.
  - It becomes `CANCELLED` (with `finished_at`) when no `running` job remains, checked here and inside `complete_job`/`fail_job`.
  - Runs already terminal return their status unchanged.

- [ ] **Step 1: Write failing tests**

```python
@pytest.mark.pg
@pytest.mark.timeout(120)
def test_ac50_no_double_claim(pg):
    run = make_run(pg, status="RUNNING")
    with pg.connect() as c:
        for i in range(1000): enqueue(c.cursor(), run, "repo.facts", {"key": str(i)}, repo_id="r")
    seen, lock = [], threading.Lock()
    def worker(n):
        with pg.connect() as c:
            while (j := claim_job(c, "cpu", f"w{n}")):
                with c.transaction(): complete_job(c.cursor(), j, f"w{n}")
                with lock: seen.append(j.id)
    threads = [threading.Thread(target=worker, args=(n,)) for n in range(8)]
    [t.start() for t in threads]; [t.join() for t in threads]
    assert len(seen) == 1000 == len(set(seen))

@pytest.mark.pg
def test_fair_rank_prefers_idle_run(pg):
    a, b = make_run(pg, status="RUNNING", ws="a"), make_run(pg, status="RUNNING", ws="b")
    with pg.connect() as c:
        for i in range(4): enqueue(c.cursor(), a, "repo.facts", {"key": str(i)}, repo_id="r")
        for _ in range(3): claim_job(c, "cpu", "w")                 # a now has 3 running
        enqueue(c.cursor(), b, "repo.facts", {"key": "0"}, repo_id="r")
        assert claim_job(c, "cpu", "w").run_id == b

@pytest.mark.pg
def test_unique_enqueue_and_fanin_once(pg):
    run = make_run(pg, status="RUNNING")
    with pg.connect() as c:
        assert enqueue(c.cursor(), run, "run.link") and enqueue(c.cursor(), run, "run.link") is None
        fanin_init(c.cursor(), run, "facts", 2, "run.finalize")
    def done():
        with pg.connect() as c, c.transaction(): fanin_done(c.cursor(), run, "facts")
    t = [threading.Thread(target=done) for _ in range(2)]; [x.start() for x in t]; [x.join() for x in t]
    assert count_jobs(pg, run, "run.finalize") == 1

@pytest.mark.pg
def test_lease_expiry_requeues_and_lost_lease(pg):
    run = make_run(pg, status="RUNNING")
    with pg.connect() as c:
        enqueue(c.cursor(), run, "repo.facts", {"key": "x"}, repo_id="r")
        j = claim_job(c, "cpu", "w1", lease_s=0)
        assert reap(c)["requeued"] == 1
        j2 = claim_job(c, "cpu", "w2")
        assert j2.id == j.id and j2.attempts == 2
        with pytest.raises(LostLease): complete_job(c.cursor(), j, "w1")

@pytest.mark.pg
def test_transient_backoff_and_max_attempts(pg):
    run = make_run(pg, status="RUNNING")
    with pg.connect() as c:
        enqueue(c.cursor(), run, "repo.facts", {"key": "x"}, repo_id="r")
        j = claim_job(c, "cpu", "w")
        assert fail_job(c, j, "w", "429", transient=True, rng=lambda: 0.5) == "retry"
        delay = c.execute("select extract(epoch from not_before-now()) d from job where id=%s", [j.id]).fetchone()["d"]
        assert 24 <= delay <= 36
        c.execute("update job set attempts=max_attempts, not_before=now() where id=%s", [j.id])
        j = claim_job(c, "cpu", "w")
        assert fail_job(c, j, "w", "boom", transient=True) == "failed"

@pytest.mark.pg
def test_cancel_run(pg):
    run = make_run(pg, status="RUNNING")
    with pg.connect() as c:
        enqueue(c.cursor(), run, "repo.facts", {"key": "1"}, repo_id="r"); enqueue(c.cursor(), run, "repo.facts", {"key": "2"}, repo_id="r")
        j = claim_job(c, "cpu", "w")
        assert cancel_run(c, run) == "CANCELLING"
        with c.transaction(): complete_job(c.cursor(), j, "w")
        assert run_status(c, run) == "CANCELLED" and count_jobs(pg, run, "repo.facts", status="cancelled") == 1

@pytest.mark.pg
@pytest.mark.slow
def test_claim_complete_p95_under_50ms(pg):
    ...  # 10_000 queued; time 200 claim+complete cycles; assert sorted(times)[189] < 0.050
```

- [ ] **Step 2:** Run `pytest tests/jobs/test_queue.py -v -m "not slow"`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `pytest tests/jobs/test_queue.py -v`, including `slow`. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: postgres job queue with leases, fan-in, retries, cancel"`

---

### Task 16: Admission, estimate, classification gate, runtime budget (FR-JOB-07, 10, 11, 13; FR-LLM-05; AC-51..54 core)

**Files:**
- Create: `src/codewiki/jobs/admission.py`
- Test: `tests/jobs/test_admission.py`

**Interfaces:**
- Consumes: `Config` (Task 1), `SourceAdapter`/`GraphAdapter` (Tasks 4–5), `enqueue`/`fanin_init` (Task 15), settings models (Task 18: use plain dicts here; Task 18 supplies the typed models later via `WorkspaceSettings.model_dump()`).
- Produces:

```python
@dataclass class User: name: str; groups: list[str]; roles: list[str]
@dataclass class Estimate: repos: int; files: int; loc: int; pages: int; tokens_in: int; tokens_out: int; per_repo: list[dict]
class AdmissionError(Exception):
    def __init__(self, status: int, code: str, detail: dict): ...
def check_gate(cfg: Config, ws: dict) -> None             # 422 'model_not_allowed' {role, model, classification}
def effective_limits(cfg: Config, overrides: dict | None, user: User) -> dict
def estimate(cfg: Config, ws: dict, repos: list[dict]) -> Estimate   # repos: [{name, files: list[FileEntry]}] after filters
def submit_run(conn, cfg: Config, workspace: str, user: User, repo_names: list[str] | None, overrides: dict | None,
               source: SourceAdapter, graph: GraphAdapter) -> str      # run id; raises AdmissionError
def record_tokens(cur, run_id: str, tokens_in: int, tokens_out: int) -> None
def budget_allows_llm(cur, run_id: str, cfg: Config) -> bool
def enqueue_llm(cur, cfg: Config, run_id: str, kind: str, **kw) -> int | None   # None + stats.budget_stopped=true when over budget
```

- **Gate (FR-LLM-05):**
  - For `classification` in (`confidential`, `restricted`), every model in `llm.models.*` and `eval.judge_models` (falling back to `cfg.llm.defaults`) must have `locality == "local"`.
  - For `internal`, public models need `llm.allow_public: true`.
  - Every model used by a role must have `context_window ≥ 16384` in `cfg.llm.catalogue`, else 422 `context_too_small` `{role, model}` (FR-LLM-03).
- **Overrides:**
  - Non-global-admin with overrides → 403 `override_forbidden`.
  - A key absent from `cfg.limits.max_override`, or a value above it → 422 `override_exceeds_max`.
  - Dict-valued limits (`max_tokens_per_run`) compare per field (`input`, `output`); an override may set one field, the other keeps its default.
  - The global admin role name is `cfg.auth.global_admin_role`.
- **`submit_run` order:**
  1. Load workspace settings.
  2. Gate.
  3. Repo list (all, or the named subset; unknown name → 422 `unknown_repo`).
  4. `len ≤ max_repos_per_run`.
  5. Per repo:
     - `snapshot_id = source.latest_snapshot`, `info = source.get_snapshot`, `graph_version = graph.graph_version(snapshot_id)`;
     - `files` filtered with `included()` + repo include/exclude;
     - `len(files) ≤ max_files_per_repo` and `info.loc ≤ max_loc_per_repo`.
  6. Σloc ≤ `max_loc_per_run`.
  7. Estimate ≤ `max_tokens_per_run`.
  8. Insert `run` (`PENDING`, `limits`, `estimate`, `settings_version_ids`) + `run_repo` rows (pinned ids). An `one_active_run` violation → 409 `active_run` `{run_id}`.
  9. Enqueue `run.admit`, then write the `audit` row `run.start`.
  - Each 422 carries `{limit, value, max}`.
- **Estimate** (planner's call; mark `# ponytail: coarse, ignores cache hits; recalibrate from run stats in P1b`):
  - `files_n` = files that are not tests (path contains `/test/`, `/tests/`, `__tests__`, `*Test.*`, `*_test.*`, `*.spec.*`).
  - `file_tokens = Σ min(ceil(size/4), 6000)`.
  - `pages = clamp(2·ceil(files_n/50), 15, 60)` (comprehensive) or `clamp(ceil(files_n/50), 6, 12)` (concise), capped at `wiki.max_pages`.
  - `judged = pages × {all: 1, sample: l1_ratio, off: 0}`.
  - `tokens_in = file_tokens + 600·files_n + 40000 + 24000·pages + 16000·judged·judge_votes`.
  - `tokens_out = 400·files_n + 8000 + 4000·pages + 500·judged·judge_votes`.
- **Budget (FR-JOB-11):** `budget_allows_llm` is false when `stats.tokens.in > 1.2 × estimate.tokens_in`, `stats.tokens.out > 1.2 × estimate.tokens_out`, or either exceeds `max_tokens_per_run`.

- [ ] **Step 1: Write failing tests**

```python
def test_ac54_gate_rejects_public_writer(cfg):
    ws = {"classification": "confidential", "llm": {"models": {"writer": "public-large"}}}
    with pytest.raises(AdmissionError) as e: check_gate(cfg, ws)
    assert (e.value.status, e.value.code, e.value.detail["role"]) == (422, "model_not_allowed", "writer")

def test_gate_rejects_small_context(cfg):
    cfg.llm.catalogue["tiny-local"] = cfg.llm.catalogue["gemma-4-12b"].model_copy(update={"context_window": 8192})
    with pytest.raises(AdmissionError) as e: check_gate(cfg, {"classification": "confidential", "llm": {"models": {"writer": "tiny-local"}}})
    assert (e.value.status, e.value.code, e.value.detail["role"]) == (422, "context_too_small", "writer")

def test_internal_needs_allow_public(cfg):
    with pytest.raises(AdmissionError): check_gate(cfg, {"classification": "internal", "llm": {"models": {"writer": "public-large"}}})
    check_gate(cfg, {"classification": "internal", "llm": {"allow_public": True, "models": {"writer": "public-large"}}})

def test_override_rules(cfg):
    admin, user = User("a", [], ["codewiki-admin"]), User("u", [], [])
    assert effective_limits(cfg, {"max_loc_per_repo": 1_500_000}, admin)["max_loc_per_repo"] == 1_500_000
    with pytest.raises(AdmissionError) as e: effective_limits(cfg, {"max_loc_per_repo": 3_000_000}, admin)
    assert e.value.code == "override_exceeds_max"
    assert effective_limits(cfg, {"max_tokens_per_run": {"input": 100_000_000}}, admin)["max_tokens_per_run"] == {"input": 100_000_000, "output": 10_000_000}
    with pytest.raises(AdmissionError): effective_limits(cfg, {"max_tokens_per_run": {"output": 30_000_000}}, admin)
    with pytest.raises(AdmissionError) as e: effective_limits(cfg, {"max_loc_per_repo": 1}, user)
    assert e.value.status == 403

@pytest.mark.pg
def test_ac51_over_limit_then_override(pg, cfg, ws_with_repo):        # fake source reports loc=600_000
    with pytest.raises(AdmissionError) as e: submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, ws_with_repo.source, ws_with_repo.graph)
    assert (e.value.status, e.value.detail["limit"]) == (422, "max_loc_per_repo")
    assert submit_run(pg.conn(), cfg, "w1", ADMIN, None, {"max_loc_per_repo": 700_000}, ws_with_repo.source, ws_with_repo.graph)

@pytest.mark.pg
def test_ac52_second_run_409(pg, cfg, small_ws):
    rid = submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, small_ws.source, small_ws.graph)
    with pytest.raises(AdmissionError) as e: submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, small_ws.source, small_ws.graph)
    assert (e.value.status, e.value.detail["run_id"]) == (409, rid)

@pytest.mark.pg
def test_ac54_no_run_created_when_gated(pg, cfg, small_ws):
    small_ws.set(classification="confidential", llm={"models": {"writer": "public-large"}})
    with pytest.raises(AdmissionError): submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, small_ws.source, small_ws.graph)
    assert pg.conn().execute("select count(*) n from run").fetchone()["n"] == 0

@pytest.mark.pg
def test_ac53_budget_stops_llm_enqueue(pg, cfg):
    run = make_run(pg, status="RUNNING", estimate={"tokens_in": 1000, "tokens_out": 100})
    with pg.connect() as c:
        record_tokens(c.cursor(), run, 1201, 0)
        assert not budget_allows_llm(c.cursor(), run, cfg)
        assert enqueue_llm(c.cursor(), cfg, run, "repo.summarize", repo_id="r", payload={"key": "b0"}) is None
        assert c.execute("select stats->>'budget_stopped' s from run where id=%s", [run]).fetchone()["s"] == "true"

def test_estimate_formula(cfg):
    e = estimate(cfg, {"wiki": {"depth": "comprehensive", "max_pages": 120}, "eval": {"l1": "sample", "l1_ratio": 0.3, "judge_votes": 3}},
                 [{"name": "r", "files": [FileEntry(f"src/F{i}.java", 4000, "x", "java") for i in range(100)]}])
    assert e.pages == 15 and e.tokens_in == 100_000 + 60_000 + 40_000 + 360_000 + 240_000   # judged = ceil(15 * 0.3) = 5
```

- [ ] **Step 2:** Run `pytest tests/jobs/test_admission.py -v`. Expected: FAIL.
- [ ] **Step 3:** Implement. Workspace settings are read from the latest `settings_version` (scope `workspace`), merged over `WORKSPACE_DEFAULTS`. `judged = ceil(pages × ratio)`.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: run admission with limits, gate, estimate and token budget"`

---

### Task 17: Pipeline handlers, cpu worker, end-to-end S0–S4 (FR-JOB-02, 05, 13; FR-IN-21; AC-01, AC-04)

**Files:**
- Create: `src/codewiki/jobs/pipeline.py`, `src/codewiki/jobs/worker.py`, `src/codewiki/packs/library.py`
- Test: `tests/e2e/test_p1a_pipeline.py`

**Interfaces:**
- Consumes: everything above.
- Produces:

```python
@dataclass class Deps: cfg: Config; source: SourceAdapter; graph: GraphAdapter; library: "PackLibrary"; pool: QueryPool
class PermanentError(Exception)
def is_transient(exc: BaseException) -> bool       # httpx.TimeoutException/ConnectError, HTTP 429/5xx, psycopg.OperationalError
HANDLERS: dict[str, Callable[[Connection, Job, Deps], None]]   # run.admit repo.import repo.detect repo.facts run.link run.finalize
class Worker:
    def __init__(self, deps: Deps, worker_class: str, worker_id: str | None = None)
    def run_once(self) -> bool                       # claimed and handled one job
    def run_forever(self, idle_sleep_s: float = 1.0) -> None   # heartbeat thread every 30 s; reaper every 60 s under pg_try_advisory_lock(0x0C0DE11C1)
class PackLibrary:
    def sync_builtins(self, conn, root: Path) -> None          # load + validate (no fixtures at startup) + upsert as enabled
    def get(self, conn, pack_id: str, version: str | None = None) -> Pack   # None = latest enabled
    def enabled(self, conn) -> dict[str, Pack]                 # id -> latest enabled (or pinned)
    def store_upload(self, conn, pack: Pack, report: ValidationReport, user: str) -> None
    def enable(self, conn, pack_id: str, version: str, user: str) -> None   # only status 'validated' → 'enabled'
```

- **Handlers.** Each one runs inside one transaction with `complete_job`. Outputs are upserts keyed by `run_id`, so they are idempotent.

| Kind | Does | Next |
|---|---|---|
| `run.admit` | if `RUNNING` runs ≥ `max_active_runs` → re-enqueue itself with `not_before = now()+30 s` (via a new payload key `attempt-n`) and return. Else run `RUNNING`, `started_at`; `fanin_init(run, "facts", n_repos, "run.link")` | `repo.import` per repo |
| `repo.import` | stage `IMPORTING`; `import_graph(graph.get_graph(snapshot_id), SnapshotFiles(...))`; graph's `meta.graph_version` must equal the pinned one, else `PermanentError("graph version changed")` | `repo.detect` |
| `repo.detect` | stage `DETECTING`; `detect(...)` over `library.enabled()`; `store_detection`; resolve units: confirmed repo setting `units` if all `confirmed`, else the proposal with `run.stats.preset_auto[repo]=true`; write `run_repo.units = [{unit, path_prefix, preset, packs}]` (packs = `resolve_active(PRESETS[preset] ∪ extra_packs)`, or `extra_packs` alone when preset is None; unresolvable preset ids are skipped and listed in `stats.missing_packs`) | `repo.facts` |
| `repo.facts` | stage `EXTRACTING`; per unit: `compose` → `run_extractors` → `store_facts`; `build_components`; add `files.redaction_counts` and `files.skipped` to `run.stats.redaction[repo]` (counts and paths only); `fanin_done(run, "facts")` | (fan-in) |
| `run.link` | repos stage `LINKING`; `link(conn, run, ws.flows.max_depth)`; stats | `run.finalize` |
| `run.finalize` | status `COMPLETED` if no repo failed and not `budget_stopped`; `COMPLETED_WITH_ERRORS` if some failed or budget stopped; `FAILED` if all failed. Sets `finished_at`. Clears `redaction_outdated` for repos not failed. If `workspace.auto_run_pending`: clear it and `submit_run(... user=system:events)`, logging and ignoring an `AdmissionError` | – |

- **Failure handling** (FR-JOB-05): in the worker, a permanent failure (or a final transient one) of a `repo.*` job sets `run_repo.status='FAILED'`, `error` and calls `fanin_done(run, "facts")` in one transaction, so the run continues. A failed `run.*` job sets the run `FAILED`.
- **Cancellation check:** before executing, if the run is `CANCELLING`/`CANCELLED`, mark the job `cancelled` and return.
- **Stages** after P1a: repos stay at `LINKING`, with `status='COMPLETED'` (`FAILED` otherwise).

- [ ] **Step 1: Write failing tests** (uses `DirSourceAdapter`/`DirGraphAdapter` over `tests/fixtures/repos`, real Postgres, the builtin library)

```python
def drain(w): 
    while w.run_once(): pass

@pytest.mark.pg
def test_ac01_non_compiling_repo_reaches_s4(pg, cfg, deps, ws_java_orders):      # contains Broken.java
    rid = submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, deps.source, deps.graph); drain(Worker(deps, "cpu"))
    assert run_status(pg, rid) == "COMPLETED"
    kinds = facts_by_kind(pg, rid)
    assert kinds["build.unit"] >= 2 and kinds["entry.point"] >= 1 and kinds["config.key"] >= 1
    assert repo_row(pg, rid, "orders")["units"][0]["packs"][0] == "java@1.0.0"

@pytest.mark.pg
def test_ac04_facts_identical_across_runs(pg, cfg, deps, ws_java_orders):
    r1 = submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, deps.source, deps.graph); drain(Worker(deps, "cpu"))
    r2 = submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, deps.source, deps.graph); drain(Worker(deps, "cpu"))
    q = "select repo_id, unit, kind, key, attrs, node_id, evidence, pack, confidence from fact where run_id=%s order by kind, key"
    assert pg.rows(q, [r1]) == pg.rows(q, [r2])

@pytest.mark.pg
def test_failed_repo_does_not_block_run(pg, cfg, deps, ws_two_repos):      # source raises NotFound for repo b's files
    deps.source.fail_files_for("b")
    rid = submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, deps.source, deps.graph); drain(Worker(deps, "cpu"))
    assert run_status(pg, rid) == "COMPLETED_WITH_ERRORS"
    assert repo_row(pg, rid, "b")["status"] == "FAILED" and facts_by_kind(pg, rid, repo="a")

@pytest.mark.pg
def test_max_active_runs_fifo(pg, cfg, deps, three_workspaces):              # cfg.limits.max_active_runs = 2
    ids = [submit_run(pg.conn(), cfg, ws, ADMIN, None, None, deps.source, deps.graph) for ws in ("w1", "w2", "w3")]
    w = Worker(deps, "cpu")
    for _ in range(3): w.run_once()                                          # three run.admit jobs
    assert [run_status(pg, i) for i in ids] == ["RUNNING", "RUNNING", "PENDING"]
    drain_until(w, lambda: run_status(pg, ids[2]) == "COMPLETED", past_not_before=True)

@pytest.mark.pg
def test_finalize_starts_deferred_auto_run(pg, cfg, deps, ws_java_orders):    # review focus 5 (second half)
    rid = submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, deps.source, deps.graph)
    pg.exec("update workspace set auto_run_pending=true where name='w1'")
    drain(Worker(deps, "cpu"))
    assert run_status(pg, rid) == "COMPLETED" and pg.scalar("select count(*) from run where workspace='w1'") == 2
    assert not pg.scalar("select auto_run_pending from workspace where name='w1'")

@pytest.mark.pg
def test_cancel_stops_pipeline(pg, cfg, deps, ws_java_orders):
    rid = submit_run(pg.conn(), cfg, "w1", ADMIN, None, None, deps.source, deps.graph)
    w = Worker(deps, "cpu"); w.run_once()                                    # run.admit
    cancel_run(pg.conn(), rid); drain(w)
    assert run_status(pg, rid) == "CANCELLED" and facts_by_kind(pg, rid) == {}
```

- [ ] **Step 2:** Run `pytest tests/e2e -v`. Expected: FAIL.
- [ ] **Step 3:** Implement `library.py` (`sync_builtins` reads `packs/library_builtin/*`), `pipeline.py` and `worker.py`. Wire `codewiki worker --class cpu` in `cli.py`: build `Deps` from config with `RestSourceAdapter`/`RestGraphAdapter`, `PackLibrary.sync_builtins` at start, `run_forever`.
- [ ] **Step 4:** Run `pytest tests/e2e -v`. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: P1a pipeline handlers and cpu worker (S0-S4)"`

---

### Task 18: Settings models and versioned store (FR-SET-01..04, §16.2)

**Files:**
- Create: `src/codewiki/settings/models.py`, `src/codewiki/settings/store.py`
- Modify: `src/codewiki/jobs/admission.py` (read settings through `get_settings` instead of raw rows)
- Test: `tests/settings/test_store.py`

**Interfaces:**
- Consumes: `WORKSPACE_DEFAULTS` (Task 1), `validate_glossary_regex` (Task 3), `SourceAdapter` (Task 4), `check_gate` (Task 16).
- Produces:

```python
class WorkspaceSettings(BaseModel)   # every workspace property of §16.2 with its type, default and validation; nested: wiki.*, llm.*, eval.*, packs.*, limits.*, redaction.*
class RepoSettings(BaseModel)        # every repo property of §16.2 (include/exclude, units, variant, guidance.*, golden_facts)
class GlobalSettings(BaseModel)      # redaction.glossary
def settings_schema() -> dict        # {"workspace": WorkspaceSettings.model_json_schema(), "repo": …, "library": GlobalSettings…}
class Conflict(Exception)            # stale If-Match
def get_settings(conn, scope: str, key: str) -> tuple[BaseModel, int | None]          # (model with defaults, version id)
def put_settings(conn, cfg: Config, scope: str, key: str, body: dict, user: User, if_match: int | None,
                 source: SourceAdapter | None = None) -> int                          # new version id
def list_versions(conn, scope: str, key: str) -> list[dict]                            # [{id, author, created_at, diff}] newest first
def diff(old: dict, new: dict) -> list[dict]                                           # [{path: "wiki.depth", old, new}] sorted by path
def is_workspace_admin(conn, ws: str, user: User, cfg: Config) -> bool
```

- **Scope keys:** workspace → `ws`; repo → `ws/repo`; library → `global`.
- **Validation** (pydantic validators plus `put_settings`):
  - `name` matches `[a-z0-9-]{3,64}`, is immutable, and is not `__validation__`.
  - `repos` ≤ `limits.max_repos_per_run`; each `source_repo_id` resolves via `source.latest_snapshot`.
  - `wiki.max_pages` 10–300; `eval.l1_ratio` 0.05–1.0; `eval.judge_votes` odd 1–7.
  - The model gate runs via `check_gate`.
  - Glossary ≤ 2,000 entries, each `regex` passing `validate_glossary_regex`.
  - Units: `[a-z0-9-]{1,32}`, unique, non-overlapping prefixes.
  - `guidance.notes` ≤ 8,000 chars; `guidance.glossary` ≤ 500; `required_pages` ≤ 20.
  - `golden_facts` proofs lie within the line count of the file in the latest snapshot.
- **Roles:**
  - Workspace admin = a group in `admin_groups`, or the global admin role. Global admin is required for: lowering `classification`, setting `llm.allow_public`, changing `limits.overrides`, and all library scope.
  - The first PUT of a new workspace requires global admin (it creates the `workspace` row).
  - Violations raise `PermissionError`.
- **Side effects, in the same transaction:**
  - a `settings_version` row;
  - `workspace.settings_version_id` / `repo.settings_version_id` updated (repo rows are created from `repos` entries, id `"<ws>/<name>"`);
  - an `audit` row `settings.change` with the diff;
  - `redaction_rule` rows replaced for the scope.
  - A glossary diff sets `repo.redaction_outdated=true` for the workspace's repos (global: all repos).

- [ ] **Step 1: Write failing tests**

```python
def test_schema_has_defaults():
    s = settings_schema()["workspace"]
    assert s["properties"]["classification"]["default"] == "confidential"
    assert jsonpath(s, "wiki.language.default") == "en" and jsonpath(s, "eval.judge_votes.default") == 3

@pytest.mark.pg
def test_roles(pg, cfg, ws):
    with pytest.raises(PermissionError): put_settings(pg.conn(), cfg, "workspace", "w1", {"wiki": {"depth": "concise"}}, NOBODY, None)
    with pytest.raises(PermissionError): put_settings(pg.conn(), cfg, "workspace", "w1", {"classification": "internal"}, WS_ADMIN, None)
    put_settings(pg.conn(), cfg, "workspace", "w1", {"wiki": {"depth": "concise"}}, WS_ADMIN, None)

@pytest.mark.pg
def test_if_match_conflict(pg, cfg, ws):            # review focus 4
    _, v = get_settings(pg.conn(), "workspace", "w1")
    put_settings(pg.conn(), cfg, "workspace", "w1", {"wiki": {"depth": "concise"}}, WS_ADMIN, v)
    with pytest.raises(Conflict): put_settings(pg.conn(), cfg, "workspace", "w1", {"wiki": {"merge": True}}, WS_ADMIN, v)

@pytest.mark.pg
def test_glossary_validation_and_outdated(pg, cfg, ws_with_repo):
    with pytest.raises(ValueError): put_settings(pg.conn(), cfg, "workspace", "w1", {"redaction": {"glossary": [{"kind": "regex", "value": "(a+)+$", "label": "x"}]}}, WS_ADMIN, None)
    put_settings(pg.conn(), cfg, "workspace", "w1", {"redaction": {"glossary": [{"kind": "term", "value": "Contoso", "label": "customer"}]}}, WS_ADMIN, None)
    assert pg.scalar("select bool_and(redaction_outdated) from repo where workspace='w1'") is True

@pytest.mark.pg
def test_versions_diff(pg, cfg, ws):
    put_settings(pg.conn(), cfg, "workspace", "w1", {"wiki": {"depth": "concise"}}, WS_ADMIN, None)
    assert list_versions(pg.conn(), "workspace", "w1")[0]["diff"] == [{"path": "wiki.depth", "old": "comprehensive", "new": "concise"}]

@pytest.mark.pg
def test_units_overlap_rejected(pg, cfg, ws_with_repo):
    with pytest.raises(ValueError): put_settings(pg.conn(), cfg, "repo", "w1/orders",
        {"units": [{"unit": "a", "path_prefix": "x/", "preset": "be-java-spring"}, {"unit": "b", "path_prefix": "x/y/", "preset": "fe-angular"}]}, WS_ADMIN, None)
```

- [ ] **Step 2:** Run `pytest tests/settings -v`. Expected: FAIL.
- [ ] **Step 3:** Implement. Update `admission.py` to use `get_settings`, then re-run `pytest tests/jobs tests/e2e`.
- [ ] **Step 4:** Run `pytest tests/settings tests/jobs tests/e2e -v`. Expected: PASS.
- [ ] **Step 5:** Commit: `git commit -m "feat: versioned settings with roles, validation and redaction glossary"`

---

### Task 19: HTTP API (§16.3 P1a subset; AC-51, 52, 54, 55 over HTTP)

**Files:**
- Create: `src/codewiki/api/app.py`, `api/auth.py`, `api/routes_settings.py`, `api/routes_runs.py`, `api/routes_library.py`, `api/routes_events.py`
- Modify: `src/codewiki/cli.py` (`api` sub-command runs Uvicorn on `create_app(load_config())`)
- Test: `tests/api/test_api.py`

**Interfaces:**
- Consumes: Tasks 15–18 (`submit_run`, `cancel_run`, `estimate`, settings store, `PackLibrary`, `load_pack`, `validate_pack`).
- Produces: `create_app(cfg: Config, deps: Deps | None = None) -> FastAPI` and these routes:

| Method · Path | Success | Errors |
|---|---|---|
| GET `/healthz` | 200 `{"ok": true}` (DB ping) | 503 |
| GET `/api/settings/schema` | 200 `settings_schema()` | |
| GET/PUT `/api/workspaces/{ws}/settings` | 200 `{settings, version}` / 200 `{version}`; PUT reads `If-Match` | 403, 404, 412 (`Conflict`), 422 (validation, with pydantic error list) |
| GET `/api/workspaces/{ws}/settings/versions` | 200 list | |
| GET/PUT `/api/workspaces/{ws}/repos/{repo}/settings` | as above | as above |
| GET `/api/workspaces/{ws}/repos/{repo}/detection` | 200 latest `detection` row of the newest run containing the repo | 404 |
| GET `/api/workspaces/{ws}/estimate` | 200 `Estimate` | 422 limits |
| POST `/api/workspaces/{ws}/runs` `{repos?, overrides?}` | 202 `{run_id}` | 409 `{code, run_id}`, 422 `{code, detail}`, 403 |
| GET `/api/runs/{id}` | 200 `{status, repos: [{name, status, stage, error}], stats, estimate}` | 404 |
| POST `/api/runs/{id}/cancel` | 200 `{status}` (workspace admin) | 403, 404 |
| GET `/api/library/packs` | 200 `[{id, version, tier, origin, status, report}]` | |
| POST `/api/library/packs` (multipart `file`, zip) | 201 `{id, version, report}` when valid | 422 `{report}` (loader or validation errors); 403 if not global admin |
| POST `/api/library/packs/{id}/{version}/enable` | 200 | 403, 404, 409 if not `validated` |
| POST `/events` | 202 `{status: "started"|"deferred"|"ignored"|"duplicate", run_ids?}` | 401 |

- **Auth** (`auth.py`):
  - `Authorization: Bearer <token>` compared with `hmac.compare_digest` against `cfg.secret(cfg.auth.service_token_env)` → 401.
  - Headers `X-User` (required, 400 if absent), `X-User-Groups` and `X-User-Roles` (comma-separated) → `User`.
  - Every mutating call and every run start/cancel writes `audit` (D-16).
- **`/events`** (signed, not service-token):
  - Headers: `X-Codewiki-Timestamp` (unix seconds), `X-Codewiki-Event-Id`, `X-Codewiki-Signature: sha256=<hex(HMAC-SHA256(secret, timestamp + "." + raw_body))>`.
  - A timestamp older than 300 s, or a bad signature → 401.
  - An `event_seen` insert conflict → 202 `duplicate`.
  - Body: `{"type": "graph.ready", "source_repo_id", "snapshot_id", "graph_version"}`. Other types → 202 `ignored`.
  - For each workspace with `auto_run: true` listing that `source_repo_id`: `submit_run(repos=[name], user=User("system:events", [], [global_admin_role]))`.
  - A 409 sets `workspace.auto_run_pending=true` → `deferred`.
- Upload size is checked before parsing: request body > `ZIP_LIMITS["compressed"]` → 413.

- [ ] **Step 1: Write failing tests** (FastAPI `TestClient`, real Postgres, fake adapters)

```python
def test_auth_required(client):
    assert client.get("/api/settings/schema").status_code == 401
    assert client.get("/api/settings/schema", headers=H(user="u")).status_code == 200

@pytest.mark.pg
def test_ac51_ac52_over_http(client, small_ws_big_repo):
    r = client.post("/api/workspaces/w1/runs", json={}, headers=H(user="a", roles="codewiki-admin"))
    assert r.status_code == 422 and r.json()["detail"]["limit"] == "max_loc_per_repo"
    r = client.post("/api/workspaces/w1/runs", json={"overrides": {"max_loc_per_repo": 700000}}, headers=H(user="a", roles="codewiki-admin"))
    assert r.status_code == 202
    r2 = client.post("/api/workspaces/w1/runs", json={"overrides": {"max_loc_per_repo": 700000}}, headers=H(user="a", roles="codewiki-admin"))
    assert r2.status_code == 409 and r2.json()["run_id"] == r.json()["run_id"]

@pytest.mark.pg
def test_ac54_over_http(client, confidential_ws_with_public_writer):
    r = client.post("/api/workspaces/w1/runs", json={}, headers=H(user="a", roles="codewiki-admin"))
    assert r.status_code == 422 and r.json()["code"] == "model_not_allowed"

@pytest.mark.pg
def test_ac55_upload(client):
    bad = zip_dir(SAMPLES / "decl-ok", patch_yaml={"extract": [{"id": "x", "kind": "entry.point", "impl": "builtin:nope"}]})
    r = client.post("/api/library/packs", files={"file": ("p.zip", bad)}, headers=H(user="g", roles="codewiki-admin"))
    assert r.status_code == 422 and "builtin extractor 'nope' is not in this release" in r.json()["report"]["errors"]
    ok = client.post("/api/library/packs", files={"file": ("p.zip", zip_dir(SAMPLES / "decl-ok"))}, headers=H(user="g", roles="codewiki-admin"))
    assert ok.status_code == 201
    assert client.post(f"/api/library/packs/{ok.json()['id']}/{ok.json()['version']}/enable", headers=H(user="g", roles="codewiki-admin")).status_code == 200

@pytest.mark.pg
def test_upload_requires_global_admin_and_rejects_traversal(client):        # review focus 1
    assert client.post("/api/library/packs", files={"file": ("p.zip", zip_dir(SAMPLES / "decl-ok"))}, headers=H(user="u")).status_code == 403
    r = client.post("/api/library/packs", files={"file": ("p.zip", zip_of({"pack.yaml": Y, "SKILL.md": S, "../x": b""}))}, headers=H(user="g", roles="codewiki-admin"))
    assert r.status_code == 422

@pytest.mark.pg
def test_settings_if_match_412(client, ws):                                  # review focus 4
    v = client.get("/api/workspaces/w1/settings", headers=H(user="a", roles="codewiki-admin")).json()["version"]
    hdr = H(user="a", roles="codewiki-admin") | {"If-Match": str(v)}
    assert client.put("/api/workspaces/w1/settings", json={"wiki": {"depth": "concise"}}, headers=hdr).status_code == 200
    assert client.put("/api/workspaces/w1/settings", json={"wiki": {"merge": True}}, headers=hdr).status_code == 412

@pytest.mark.pg
def test_events_signed_replay_and_deferral(client, pg, auto_run_ws):              # review focus 5
    body, hdr = signed_event({"type": "graph.ready", "source_repo_id": "src-1", "snapshot_id": "s1", "graph_version": "gv-1"}, event_id="e1")
    assert client.post("/events", content=body, headers=hdr).json()["status"] == "started"
    assert client.post("/events", content=body, headers=hdr).json()["status"] == "duplicate"
    body2, hdr2 = signed_event({"type": "graph.ready", "source_repo_id": "src-1", "snapshot_id": "s2", "graph_version": "gv-2"}, event_id="e2")
    assert client.post("/events", content=body2, headers=hdr2).json()["status"] == "deferred"
    assert pg.scalar("select auto_run_pending from workspace where name='w1'") is True
    assert client.post("/events", content=body, headers=hdr | {"X-Codewiki-Signature": "sha256=00"}).status_code == 401
    old_body, old_hdr = signed_event({"type": "graph.ready"}, event_id="e3", ts_offset=-301)
    assert client.post("/events", content=old_body, headers=old_hdr).status_code == 401
```

- [ ] **Step 2:** Run `pytest tests/api -v`. Expected: FAIL.
- [ ] **Step 3:** Implement routes as thin adapters over the store, admission and library functions. Map `AdmissionError` → `JSONResponse(status, {"code", "detail", **detail})`, `Conflict` → 412, `PermissionError` → 403, `ValueError`/`ValidationError` → 422.
- [ ] **Step 4:** Run the full suite `pytest -v`. Expected: all PASS, with `pg` tests running when `CODEWIKI_TEST_PG_DSN` is set.
- [ ] **Step 5:** Commit: `git commit -m "feat: settings, runs, library and events HTTP API"`

---

## Spec coverage (P1a)

| Spec item | Task |
|---|---|
| §4.3 roles and tech | 1, 17, 19 |
| §5.1 FR-IN-01..03 | 4 (FR-IN-01 `cw_code` copy is P1b) |
| §5.2 FR-IN-10..14 | 5, 7 |
| §5.3 FR-IN-20, 21 | 16 (pinning), 19 (`/events`) |
| §6.1–6.3 FR-FACT-01..20 | 10 |
| §6.4 UI facts | P1c (packs) |
| §6.5 FR-FACT-40..42 | 14 |
| §7 FR-PACK-01..03, 10..15 | 8, 9, 11, 12, 13, 17 (FR-PACK-20 is P1c) |
| §12 FR-JOB-01..07, 10, 11, 13 | 15, 16, 17 (FR-JOB-12 slots, FR-JOB-14 metrics: P1b) |
| §13 FR-LLM-05 | 16 |
| §16 FR-SET-01..04, §16.2, §16.3 subset, §16.5 | 1, 18, 19 |
| §18 NFR-01, 01a, 01b, 02, 03, 05, 08, 09, 12 | 3, 4, 7, 10, 12, 17, 18, 19 |
| §19 data model (P1a tables) | 2 |
| AC-01, 02, 04, 10a, 50..55 | 17, 7+10, 10+17, 3+18, 15, 16+19, 16+19, 16, 16+19, 12+19 |
