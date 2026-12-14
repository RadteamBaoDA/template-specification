# SRS — Data model and retention

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-AG-DM |
| Version | 1.0 (draft) |
| Date | 2026-12-14 |
| Audience | Implementation agents, product and platform engineers |
| Language | English is normative. VI follows owner approval |
| Status | Proposed companion to SPEC-CWIKI-001-AG v1.2 |
| Change note | 1.0 (2026-12-14). Define data model and retention for the Pi port |

## 0. Conventions

Inherit RFC 2119 terms, authority, reference pins and limits from the [parent](2026-12-14-code-wiki-agentic-pipeline.en.md). IDs are local. Proposed details are **(author's call)**. The parent wins on conflict.

## 1. Ownership

```mermaid
erDiagram
    SANDBOX_HOST ||--o{ BATCH_ALLOCATION : hosts
    BATCH_ALLOCATION ||--o{ BATCH_ATTEMPT : serves
    JOB ||--o{ BATCH_ATTEMPT : retries
    BATCH_ATTEMPT ||--o{ BATCH_RECEIPT : deduplicates
    RUN ||--o{ JOB : owns
    RUN ||--o{ ARTIFACT : retains
    RUN ||--o{ RUN_EVENT : orders
```

- FR-DM-01. Add these tables to the worker database. The DDL uses text IDs for opaque external identifiers. Adapt foreign key types to the target host and job registry before migration. Verify the host, job and run links under the placement transaction. This is a design excerpt, not an executed migration.

```sql
CREATE TABLE batch_allocation (
  id text PRIMARY KEY, scope_key text NOT NULL, generation bigint NOT NULL CHECK (generation > 0),
  host_id text NOT NULL, sandbox_id text, state text NOT NULL
    CHECK (state IN ('reserved','starting','busy','resetting','idle','deleting','released')),
  reserved_cpu_m integer NOT NULL CHECK (reserved_cpu_m > 0),
  reserved_ram_b bigint NOT NULL CHECK (reserved_ram_b > 0),
  reserved_disk_b bigint NOT NULL CHECK (reserved_disk_b > 0),
  reserved_pids integer NOT NULL CHECK (reserved_pids > 0),
  last_heartbeat timestamptz, idle_until timestamptz, expires_at timestamptz NOT NULL,
  fenced_at timestamptz, UNIQUE(scope_key,generation), UNIQUE(host_id,sandbox_id)
);
CREATE UNIQUE INDEX live_scope ON batch_allocation(scope_key)
  WHERE fenced_at IS NULL AND state <> 'released';
CREATE INDEX host_usage ON batch_allocation(host_id) WHERE state <> 'released';
CREATE TABLE batch_attempt (
  job_id text NOT NULL, epoch bigint NOT NULL CHECK (epoch > 0),
  allocation_id text NOT NULL REFERENCES batch_allocation(id),
  state text NOT NULL CHECK (state IN ('open','settled','failed','fenced')),
  deadline timestamptz NOT NULL, last_seq bigint NOT NULL DEFAULT 0,
  result_hash text, failure_code text, PRIMARY KEY(job_id,epoch)
);
CREATE UNIQUE INDEX open_unit ON batch_attempt(allocation_id) WHERE state = 'open';
CREATE UNIQUE INDEX open_job ON batch_attempt(job_id) WHERE state = 'open';
CREATE TABLE batch_receipt (
  job_id text NOT NULL, epoch bigint NOT NULL, sender text NOT NULL,
  request_id text NOT NULL, seq bigint NOT NULL CHECK(seq > 0),
  digest text NOT NULL, result_ref text,
  PRIMARY KEY(job_id,epoch,sender,request_id), UNIQUE(job_id,epoch,sender,seq),
  FOREIGN KEY(job_id,epoch) REFERENCES batch_attempt(job_id,epoch)
);
```

- FR-DM-02. Reuse the BE usage ledger with unique logical call ID independent of transport epoch. Record pending before dispatch, then settled or uncertain. Store immutable events at (run_id,seq), exports at (tenant_id,run_id,artifact_id,version). Lock the run sequence counter in the state transaction. Redis key cw:events:{runId} is a bounded cache. Always authorize before replay.
- FR-DM-03. Use private S3 keys cw/{tenant}/{run}/{job}/{epoch}/{digest} with server-issued opaque IDs. Use separate staging and approved prefixes. No raw source, credentials or user paths in keys. Reconcile missing objects against the manifest, deny access on mismatch and expire all versions under parent §4.
- FR-DM-04. Deploy additive schema before writers, verify uniqueness with concurrent claims and enable one workspace. To roll back, stop admission, drain, revoke and retain receipts until retry windows end. Do not drop audit data during binary rollback.

## 2. Reuse, delivery and acceptance

Reuse the parent §9 contracts. Change the integration points above and deliver the new checks with [G2](2026-12-14-rust-lightweight-agent-plan.md). Retain evidence in the [ledger](2026-12-14-rust-lightweight-agent-status.md).

| ID | Given | When | Then |
|---|---|---|---|
| AC-01 | Two concurrent claims | Both target one live scope | Only one open binding succeeds |

## 3. Risks, decisions and open points

D-1. Apply parent §11 and block rollout if AC-01 fails. Q-1. Product integration and live measurements are **(unverified)**.

### Left to the builder

Choose internal names and test harness layout within the pinned contracts.

### Reference map

Parent §§3–8 and §12. See [S] for the deployment baseline and [R] for existing service boundaries.
