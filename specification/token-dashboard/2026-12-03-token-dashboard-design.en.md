# SRS — Token Usage Collection and Per-User Dashboard

| Field | Value |
|---|---|
| Document ID | SPEC-TOKDASH-001 |
| Version | 1.0 (draft) |
| Date | 2026-12-03 |
| Audience | Implementation agents and engineers |
| Language | English (Vietnamese: `2026-12-03-token-dashboard-design.vi.md`; this English file is normative on conflict) |
| Status | Owner decisions recorded (§13) |

---

## 0. Conventions

- Keywords **MUST**, **MUST NOT**, **SHOULD**, **MAY** follow RFC 2119.
- Requirement IDs: `FR-CAP-nn` capture, `FR-BUF-nn` buffering and flush, `FR-DB-nn` storage, `FR-COST-nn` cost, `FR-API-nn` read API, `UI-nn` user interface, `NFR-nn` non-functional, `AC-nn` acceptance test.
- Everything in this document is built inside the **existing RAG application** (Node.js, PostgreSQL, Redis). No new service is introduced.
- "LLM call" = one call made through the app's shared OpenAI SDK client (chat completion, embedding, rerank, or any other model call).
- "RAG request" = one unit of user-triggered work (one chat question, one document ingestion job) that may make many LLM calls.
- Every default value is a configurable setting unless marked *(fixed)*.
- `[ref: X]` points to a reference implementation in this repo. Use it to understand the behavior; do not copy code.
- Items marked **(author's call)** were decided by the spec author, not the owner. The owner may overrule them.

---

## 1. Purpose and scope

### 1.1 Why
The owner wants to see how many tokens each user and the whole system consume, by day, month and year, in order to:
1. report usage,
2. see who uses the system heavily and who uses it little,
3. monitor model cost.

The numbers are for reporting and monitoring. They are **not** used for billing or for blocking requests. This is what allows the design to prefer request-path speed over perfect durability.

### 1.2 Goals
- G1. Record token usage for every LLM call, attributed to a user and to a RAG request.
- G2. Recording adds no measurable latency to chat, retrieval or ingestion, at high concurrency.
- G3. A dashboard where every user sees their own usage and admins see system-wide usage and a per-user ranking.

### 1.3 Non-goals (v1)
- Budgets, quotas, rate limits, alerts, or blocking a user based on usage.
- Invoicing or chargeback-grade accounting.
- A UI for browsing individual raw usage events.
- A UI for editing model prices.
- Per-team or per-knowledge-base breakdowns.

### 1.4 Anti-requirements (MUST NOT happen)
- AR-1. A usage-recording failure (buffer full, database down, bug in the recorder) **MUST NOT** fail, delay or change the result of an LLM call.
- AR-2. The request path **MUST NOT** perform database or network I/O for usage recording.
- AR-3. Prompt text, completion text, document content and embeddings **MUST NOT** be stored in any usage table.
- AR-4. A non-admin user **MUST NOT** be able to read another user's usage through any endpoint.
- AR-5. Usage flushing **MUST NOT** take connections from the application's main PostgreSQL pool.

### 1.5 Sizing
"Today" is the owner's figure. "Design ceiling" is what the design is sized for **(author's call)**, so the system can grow without redesign.

| Quantity | Today (owner) | Design ceiling |
|---|---|---|
| Backend pods | 1 | 2 to 20 |
| Peak requests | about 200 per second | 500 per second |
| LLM calls per RAG request | not stated; 4 assumed | 4 on average |
| Peak usage events | about 800 per second | 2,000 per second, across all pods |
| Registered users | not stated | 5,000 to 50,000 |

The owner's 200 requests per second is treated as RAG requests, the worst case. At today's load one flush carries about 4,000 events every 5 s, under the 5,000 threshold, so flushes run on the timer. With one pod there is no cross-pod lock contention; the key ordering in FR-DB-31 is still required so that adding a second pod needs no change.

If real numbers are more than about 5 times higher, or there are more than a few dozen pods, switch the sink to approach B in §2.

---

## 2. Approaches considered

All three approaches share the capture point (the shared LLM client) and the storage (PostgreSQL). They differ in how events travel from the app to the database.

| | A. In-process buffer, each pod writes to PostgreSQL | B. Redis Stream and one writer worker | C. LiteLLM proxy as gateway |
|---|---|---|---|
| How | The client wrapper pushes to a bounded in-memory buffer. Each pod batch-writes every few seconds over a small dedicated pool. | The wrapper sends `XADD` without awaiting. One worker reads the stream in a consumer group and batch-writes. | The app points its base URL at a LiteLLM proxy, which records spend itself. |
| Request-path cost | An array push | One un-awaited Redis command | One extra network hop on every LLM call |
| Data lost when a pod dies | Up to one flush interval | Almost none | Same as LiteLLM |
| New moving parts | None | One worker process, stream monitoring | A whole service plus its database |
| Database contention | Several pods upsert the same rows; handled by key ordering and retry | Single writer, none | Not applicable |

**Chosen: A** (owner's decision). The purpose is reporting, so losing a few seconds of data when a pod crashes is acceptable, and A adds nothing to operate.

**C rejected:** it adds infrastructure and latency, the per-user dashboard still has to be built in the RAG app, and grouping several calls into one RAG request is harder from outside the app.

**Path to B:** §5 defines the buffer and the flusher behind one internal `flush(batch)` boundary. Moving to B means replacing what `flush` does (send to Redis instead of PostgreSQL) and moving the SQL into a worker. Do not build this now.

**What was taken from the references**
- LiteLLM: the request path never touches the database; usage goes to bounded in-memory queues, is pre-aggregated by a daily key, and is written in periodic batches with additive upserts; rows are sorted before upsert so concurrent pods lock in the same order; raw logs can be dropped under pressure while aggregates are kept; non-admins are forced to their own user ID. `[ref: litellm/litellm/litellm_core_utils/logging_worker.py, litellm/litellm/proxy/db/db_spend_update_writer.py, litellm/litellm/proxy/db/db_transaction_queue/daily_spend_update_queue.py, litellm/litellm/proxy/schema.prisma (LiteLLM_SpendLogs, LiteLLM_DailyUserSpend)]`
- OmniRoute: forcing `stream_options.include_usage` on streams; estimating usage when the provider returns none and labelling it as estimated; dashboard layout. `[ref: OmniRoute/open-sse/utils/usageTracking.ts, OmniRoute/open-sse/utils/finalizeStreamingUsage.ts, OmniRoute/src/shared/components/UsageAnalytics.tsx]`
- Deliberately **not** taken from OmniRoute: one synchronous database insert per request, and recomputing cost from current prices at read time.

---

## 3. Architecture

```
HTTP request / background job
   │  sets UsageContext { userId, ragRequestId }      (AsyncLocalStorage)
   ▼
application code ──► shared LLM client wrapper ──► provider (OpenAI SDK)
                          │ after each call: recorder.record(event)
                          ▼          synchronous, no I/O, never throws
                    UsageRecorder (per process, in memory)
                      ├─ rawEvents[]   bounded
                      └─ aggregates    Map keyed by (date, user, model, callType)
                          │ every 5 s, or when rawEvents reaches 5,000
                          ▼
                    Flusher ──► dedicated pg pool (2 connections)
                          one transaction per batch:
                            INSERT usage_event …            (raw, short retention)
                            INSERT usage_daily … ON CONFLICT DO UPDATE  (additive)

Dashboard UI ──► /api/usage/* ──► reads usage_daily only ──► PostgreSQL
```

Components:

| Component | Responsibility |
|---|---|
| UsageContext | Carries `userId` and `ragRequestId` through async code |
| LLM client wrapper | Extracts usage from every call and hands an event to the recorder |
| UsageRecorder | Holds events and aggregates in memory, bounded |
| Flusher | Periodically writes a batch to PostgreSQL, retries, handles shutdown |
| Price table | Model prices, held in memory, used to price each event when it is recorded |
| Maintenance job | Creates and drops partitions of the raw table |
| Usage API | Read endpoints for the dashboard, with authorization |
| Dashboard UI | "My usage" and "System usage" pages |

---

## 4. Capture

### 4.1 UsageContext
- **FR-CAP-01.** The app MUST provide a `UsageContext` implemented with Node's `AsyncLocalStorage`, holding `userId` (string or null), `ragRequestId` (UUID) and a mutable flag `requestCounted` (boolean, initially false).
- **FR-CAP-02.** The entry point that handles one user action MUST start a context, with `userId` from the authenticated session and a new `ragRequestId`. For plain HTTP and SSE this is the request middleware. If chat runs over a WebSocket, the context starts per incoming question message, not per connection.
- **FR-CAP-03.** Background job runners (document ingestion, re-indexing and similar) MUST start a context for every job. `userId` is the user who triggered the job, carried in the job payload. Jobs with no triggering user use `userId = null`. Each job gets a new `ragRequestId`.
- **FR-CAP-04.** `userId` MUST come only from the server-side session or job payload, never from a client-supplied header or body field.
- **FR-CAP-05.** If an LLM call happens with no context, the event MUST still be recorded with `userId = null` and `ragRequestId = null`, and the counter `usage_events_without_context_total` MUST be incremented.
- `userId = null` is stored as the reserved value `__system__` (see §6).

### 4.2 Wrapper behavior
- **FR-CAP-10.** Usage capture MUST live in the app's existing shared LLM client. Code that calls a chat or embedding model without going through the shared client is a defect to fix, not a second capture point.
- **FR-CAP-10a.** If some model calls cannot go through the OpenAI SDK client (rerank is the likely case, since the SDK has no rerank method), the HTTP client that makes them MUST build the same usage event and call the same `recorder.record`. There is one recorder, whatever the number of clients.
- **FR-CAP-10b.** The wrapper MUST preserve the SDK surface that existing callers use (for example `.stream()`, `finalChatCompletion()`, `tee()`, `toReadableStream()`, `controller.abort()`). The builder MUST list the SDK features used in the app before choosing how to wrap. If the app uses the Responses API, usage is read from `input_tokens`, `output_tokens`, `input_tokens_details.cached_tokens` and `output_tokens_details.reasoning_tokens`.
- **FR-CAP-11.** For every LLM call, successful or failed, the wrapper MUST build one usage event (§4.4) and call `recorder.record(event)` exactly once.
- **FR-CAP-12.** `record` MUST be called after the response (or the end of the stream) is available to the caller's code path, and MUST NOT be awaited.
- **FR-CAP-13.** The whole capture step MUST be wrapped so that any exception is caught, counted in `usage_capture_errors_total`, and not rethrown (AR-1).
- **FR-CAP-14.** Non-streaming calls: take token counts from `response.usage`.
- **FR-CAP-15.** Embedding calls: take `usage.prompt_tokens` as input tokens; output tokens are 0.
- **FR-CAP-16.** Rerank or other calls whose response has no token usage: record the event with all token counts 0 and `usageSource = 'none'`, so call counts stay correct.
- **FR-CAP-17.** Failed calls: record the event with `status = 'error'`, token counts 0, `usageSource = 'none'`.

### 4.3 Streaming
- **FR-CAP-20.** For streaming chat completions the wrapper MUST set `stream_options.include_usage = true` on the outgoing request, unless the backend is listed in `USAGE_STREAM_USAGE_DISABLED_BASE_URLS` (default empty). Backends that reject the option (some self-hosted OpenAI-compatible servers) go in that list and fall through to estimation (FR-CAP-23). The builder MUST check every backend the app is configured for before rollout.
- **FR-CAP-21.** If the caller did not itself ask for `include_usage`, the wrapper MUST NOT pass the usage-only chunk (the final chunk with an empty `choices` array) to the caller. Existing callers that read `choices[0]` must keep working unchanged.
- **FR-CAP-22.** The wrapper MUST read usage from any chunk that carries a non-null `usage` field (the last one wins) and record the event when the stream ends. Only chunks with an empty `choices` array are withheld under FR-CAP-21; a chunk that has both `choices` and `usage` is passed through.
- **FR-CAP-23.** If the stream ends without a usage chunk (client disconnect, abort, provider that does not support the option), the wrapper MUST record an estimated event:
  - `outputTokens = ceil(characters of text received / 4)`,
  - `inputTokens = ceil(characters of the request messages / 4)`,
  - `usageSource = 'estimated'`,
  - `status = 'aborted'` if the stream was cut short, otherwise `'ok'`.
- **FR-CAP-24.** The wrapper MUST record exactly one event per stream, on whichever of these happens first: normal end, error, the consumer calling the iterator's `return()` (a `break`), or the request's `AbortSignal` firing. A `finally` block alone is not enough, because it does not run when the consumer simply stops calling `next()`; the abort signal covers that case.
- **FR-CAP-24a.** Code that serves a streamed answer to a client MUST abort the LLM call when the client disconnects. A stream that is abandoned with no abort, no `return()` and no end is not recorded; this is accepted.
- **FR-CAP-25.** Per-chunk work added by the wrapper MUST be O(1): check for a `usage` field and add the delta text length to a counter. It MUST NOT keep all chunks in memory.

The division by 4 is a rough heuristic **(author's call)**. Estimated events are counted separately so the dashboard can show how much of a total is estimated.

### 4.4 Usage event

| Field | Type | Notes |
|---|---|---|
| `id` | UUID | Generated in the wrapper |
| `createdAt` | timestamp | When the call finished |
| `userId` | string or null | From context |
| `ragRequestId` | UUID or null | From context |
| `firstInRequest` | boolean | True for the first event recorded in a context; the wrapper sets `requestCounted = true` on the context when it emits it |
| `callType` | enum | `chat`, `embedding`, `rerank`, `other` |
| `model` | string | The model name sent to the provider |
| `inputTokens` | integer | `prompt_tokens`; includes cached tokens |
| `cachedInputTokens` | integer | `prompt_tokens_details.cached_tokens`, else 0 |
| `outputTokens` | integer | `completion_tokens`; includes reasoning tokens |
| `reasoningTokens` | integer | `completion_tokens_details.reasoning_tokens`, else 0 |
| `usageSource` | enum | `provider`, `estimated`, `none` |
| `status` | enum | `ok`, `error`, `aborted` |
| `streamed` | boolean | |
| `latencyMs` | integer | Wall time of the call |

`callType` is set by the wrapper method used (chat, embedding and so on). A finer label such as "query rewrite" is not required in v1.

---

## 5. Buffering and flush

### 5.1 Recorder
- **FR-BUF-01.** There is one `UsageRecorder` per Node.js process. It holds:
  - `rawEvents`: an array, capacity `USAGE_RAW_BUFFER_MAX` (default 50,000 events);
  - `aggregates`: a `Map` from the key `(usageDate, userId, model, callType)` to counters, capacity `USAGE_AGG_KEYS_MAX` (default 50,000 keys).
- **FR-BUF-02.** `record(event)` MUST be synchronous, perform no I/O and never throw. It does three things:
  1. compute the event's cost from the in-memory price table (§7);
  2. add the event's counters and cost to its aggregate entry (creating the entry if needed);
  3. push the event to `rawEvents` if there is room.
- **FR-BUF-02a.** When `rawEvents` crosses `USAGE_FLUSH_THRESHOLD`, `record` asks the flusher for an early flush. The request is idempotent and schedules at most one deferred callback per flush cycle; `record` itself never runs a flush.
- **FR-BUF-03.** If `rawEvents` is full, the raw event is dropped and `usage_raw_dropped_total` is incremented. The aggregate is still updated. Totals on the dashboard therefore stay correct when raw events are dropped.
- **FR-BUF-04.** If `aggregates` is at capacity and the event needs a new key, the event is dropped entirely and `usage_agg_dropped_total` is incremented. This only happens when the database has been unreachable for a long time.
- **FR-BUF-05.** `usageDate` is the calendar date of `createdAt` in the **reporting time zone**, which is the time zone the server process runs in (the OS or `TZ` setting of the app). No time zone name is hard-coded in code, SQL or migrations (owner's decision). The recorder MUST compute `usageDate` without constructing a formatter per event (cache the current date and the instant it rolls over).
- **FR-BUF-05a.** All app pods MUST run with the same time zone, otherwise the same instant lands in different daily buckets. At start, each process logs its time zone.
- **FR-BUF-05b.** Daily buckets are fixed at write time. Changing the server time zone later does not re-bucket history.
- **FR-BUF-06.** When `USAGE_RAW_ENABLED = false`, raw events are never buffered or written; only aggregates are.

### 5.2 Flusher
- **FR-BUF-10.** A flush starts every `USAGE_FLUSH_INTERVAL_MS` (default 5,000) plus a random 0 to 1,000 ms jitter, or as soon as `rawEvents` reaches `USAGE_FLUSH_THRESHOLD` (default 5,000), whichever comes first. The timer MUST be `unref`'d.
- **FR-BUF-11.** At most one flush runs at a time per process.
- **FR-BUF-12.** A flush takes the current `rawEvents` and `aggregates` and replaces them with empty structures in one synchronous step, so `record` is never blocked by a flush.
- **FR-BUF-13.** The flusher does not compute cost. Each event is priced once, in `record`, and aggregate entries carry the sum. An aggregate entry can therefore span a price change correctly.
- **FR-BUF-14.** The flusher uses its own `pg` pool with `max = USAGE_PG_POOL_MAX` (default 2) (AR-5). Each transaction starts with `SET LOCAL statement_timeout = '5s'`, which also works behind PgBouncer in transaction mode.
- **FR-BUF-15.** A batch is written in **one transaction**: the raw insert (§6.4) and the aggregate upsert (§6.5) commit together or not at all. A batch that fails before `COMMIT` is sent has changed nothing and is safe to retry.
- **FR-BUF-15a.** If the failure happens while waiting for the `COMMIT` reply (for example the connection drops), the outcome is unknown. The batch MUST NOT be retried or merged back; it is discarded and `usage_flush_ambiguous_total` is incremented. This can lose one batch in a rare case but can never double-count. Exactly-once delivery would need a batch ledger table and is not built in v1.
- **FR-BUF-15b.** If the raw insert fails because no partition exists for a row (SQLSTATE `23514`), the flusher retries the batch once with the raw rows removed, writes the aggregates only, and adds the removed rows to `usage_raw_dropped_total`.
- **FR-BUF-16.** Batches larger than 1,000 raw rows or 500 aggregate rows MUST be split into several statements inside the transaction. The flusher MUST yield to the event loop between statements (the `await` on each query is sufficient) and MUST NOT build one SQL string with thousands of placeholders; pass column arrays and use `unnest`.
- **FR-BUF-17.** On failure the flusher rolls back and retries up to 3 times with jittered exponential backoff (about 1 s, 2 s, 4 s). Deadlock (`40P01`) and serialization failure (`40001`) are retried the same way.
- **FR-BUF-18.** If all retries fail, the batch is merged back into the live structures: aggregate counters are added back into `aggregates` (subject to FR-BUF-04), and raw events are put back into `rawEvents` while there is room (the rest are dropped and counted). `usage_flush_failures_total` is incremented. The next scheduled flush tries again.
- **FR-BUF-19.** On `SIGTERM` or graceful shutdown the process MUST run one final flush with a 10 s deadline before exiting.
- **FR-BUF-20.** A hard crash loses at most the events recorded since the last successful flush. This is accepted (§1.1).

### 5.3 Data-loss cases
The owner reviewed this table and accepted it (approach A confirmed).

| Situation | Handling | What is lost |
|---|---|---|
| Database slow or briefly down | Retry, then merge back into memory (FR-BUF-17, FR-BUF-18) | Nothing, if the database recovers before memory fills |
| Raw buffer full | Drop the raw event, keep the aggregate (FR-BUF-03) | Per-call detail only; dashboard totals stay correct |
| Graceful pod stop | Final flush (FR-BUF-19) | Nothing |
| Pod killed abruptly | None possible | Up to one flush interval of that pod |
| Connection lost during `COMMIT` | Discard the batch, do not retry (FR-BUF-15a) | Possibly one batch of one pod; rare |
| Database down so long that the aggregate map is full | Drop new events (FR-BUF-04) | Everything until the database is back |

Every loss increments a counter (NFR-07). The counters give the number of events lost, not which user's tokens. There is no mechanism to recover lost data in v1, and no automatic alert.

### 5.4 Why two structures
The raw buffer is large per event and can grow fast; the aggregate map is small and bounded by the number of distinct (user, model, call type) combinations per day. Keeping them separate means memory pressure costs only audit detail, not totals. `[ref: LiteLLM reduces rows to accounting-only before dropping, litellm/litellm/proxy/utils.py enqueue_spend_logs]`

---

## 6. Storage

### 6.1 `usage_event` (raw, short retention)

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `created_at` | timestamptz | Partition key |
| `usage_date` | date | In the reporting time zone |
| `user_id` | text NOT NULL | `__system__` when there is no user |
| `rag_request_id` | uuid NULL | |
| `call_type` | text NOT NULL | |
| `model` | text NOT NULL | |
| `input_tokens`, `cached_input_tokens`, `output_tokens`, `reasoning_tokens` | integer NOT NULL | |
| `cost_usd` | numeric(18,8) NOT NULL | |
| `price_missing` | boolean NOT NULL | True when no price was found for the model |
| `usage_source` | text NOT NULL | |
| `status` | text NOT NULL | |
| `streamed` | boolean NOT NULL | |
| `latency_ms` | integer NOT NULL | |

- **FR-DB-01.** Primary key `(id, created_at)`. The table is range-partitioned by `created_at`, one partition per day (UTC boundaries).
- **FR-DB-02.** Indexes: `(user_id, created_at)` and `(rag_request_id)`.
- **FR-DB-03.** No column may hold prompt, completion or document content (AR-3).
- **FR-DB-04.** Instants are stored as `timestamptz` and are read back according to the database's configured time zone. `usage_date` is the only value bucketed by the app (FR-BUF-05).

### 6.2 `usage_daily` (aggregate, kept indefinitely)

| Column | Type | Notes |
|---|---|---|
| `usage_date` | date | In the reporting time zone |
| `user_id` | text | `__system__` when there is no user |
| `model` | text | |
| `call_type` | text | |
| `calls` | bigint | All calls |
| `error_calls` | bigint | `status = 'error'` |
| `estimated_calls` | bigint | `usage_source = 'estimated'` |
| `rag_requests` | bigint | Sum of `firstInRequest` |
| `input_tokens`, `cached_input_tokens`, `output_tokens`, `reasoning_tokens` | bigint | |
| `cost_usd` | numeric(18,8) | |
| `price_missing_calls` | bigint | Calls with no price found |

- **FR-DB-10.** Primary key `(usage_date, user_id, model, call_type)`. All four columns are NOT NULL.
- **FR-DB-11.** Additional index `(user_id, usage_date)`.
- **FR-DB-12.** The dashboard reads only this table.
- `rag_requests` summed over all rows of a user and day gives the number of RAG requests that made at least one LLM call, because exactly one event per request carries `firstInRequest`.

### 6.3 `model_price`

| Column | Type |
|---|---|
| `model` | text |
| `effective_from` | timestamptz |
| `input_per_mtok_usd` | numeric(12,6) |
| `cached_input_per_mtok_usd` | numeric(12,6) NULL (falls back to the input price) |
| `output_per_mtok_usd` | numeric(12,6) |

Primary key `(model, effective_from)`. Prices are per one million tokens.

### 6.4 Raw insert
- **FR-DB-20.** Multi-row `INSERT … SELECT * FROM unnest(…)` with `ON CONFLICT DO NOTHING`, so a retried batch cannot create duplicate rows.

### 6.5 Aggregate upsert
- **FR-DB-30.** `INSERT … SELECT * FROM unnest(…) ON CONFLICT (usage_date, user_id, model, call_type) DO UPDATE SET <counter> = usage_daily.<counter> + EXCLUDED.<counter>` for every counter column.
- **FR-DB-31.** The aggregate rows of a batch MUST be sorted by the primary key **once, across the whole batch**, and then split into statements in that order, so that concurrent pods take row locks in the same order throughout the transaction. `[ref: litellm/litellm/proxy/db/db_spend_update_writer.py _update_daily_spend]`

### 6.6 Retention and partitions
- **FR-DB-40.** A maintenance job runs at process start and then once per day. It creates `usage_event` partitions for today and the next 7 days and drops partitions older than `USAGE_RAW_RETENTION_DAYS` (default 30).
- **FR-DB-41.** Only one pod runs the job at a time, guarded by `pg_try_advisory_xact_lock` inside the job's transaction (transaction-scoped, so it works behind PgBouncer). The job is idempotent.
- **FR-DB-42.** There is no default partition. PostgreSQL refuses to create a partition while the default partition holds rows that belong to it, and rows in a default partition escape retention. A missing partition is handled by FR-BUF-15b instead.
- **FR-DB-43.** `usage_daily` is never pruned in v1.

Sizing note: at the design-ceiling peak sustained for 8 hours a day, `usage_event` receives about 58 million rows per day; at today's peak (§1.5), about 23 million. With 30 days of retention that is hundreds of millions of rows, so disk for `usage_event` must be planned from the real daily average, not the peak. Operators who do not need per-call audit detail should set `USAGE_RAW_ENABLED = false` or a short retention. `usage_daily` grows by at most (active users × models × call types) rows per day.

---

## 7. Cost

- **FR-COST-01.** Each process loads `model_price` into memory at start and reloads it every 5 minutes, off the request path. `record` only reads the in-memory copy.
- **FR-COST-01a.** `model_price.model` is matched against the exact model string the app sends to the provider. For Azure OpenAI this is the deployment name, so prices are seeded per deployment name.
- **FR-COST-02.** The price for an event is the row for its `model` with the latest `effective_from` not after the event's `createdAt`.
- **FR-COST-03.** Cost formula:
  `cost = ((inputTokens − cachedInputTokens) × input + cachedInputTokens × cachedInput + outputTokens × output) / 1,000,000`.
  Reasoning tokens are already inside `outputTokens` and are not charged again.
- **FR-COST-04.** If no price row matches, cost is 0, `price_missing` is true on the raw row, and `price_missing_calls` is incremented on the aggregate.
- **FR-COST-05.** Cost is stored at write time and is never recomputed when the dashboard is read. A later price change does not alter past reports.
- **FR-COST-06.** v1 ships a migration that seeds prices for the models the app uses today. Price changes are made by inserting rows in the database **(author's call; no price UI in v1)**.
- All cost shown in the UI is labelled as an estimate.
- **FR-COST-07.** Cost is visible to administrators only (owner's decision). See FR-API-08.

---

## 8. Read API

All endpoints are served by the RAG app and use its existing session authentication. All return JSON unless stated. Dates are `YYYY-MM-DD` in the reporting time zone, inclusive on both ends.

### 8.1 Endpoints

| Method and path | Who | Returns |
|---|---|---|
| `GET /api/usage/me/summary` | Any signed-in user | Summary for the caller |
| `GET /api/usage/admin/summary` | Admin | Summary for the whole system |
| `GET /api/usage/admin/users` | Admin | Per-user ranking, paginated |
| `GET /api/usage/admin/users/{userId}/summary` | Admin | Summary for one user |
| `GET /api/usage/admin/export.csv` | Admin | The ranking for the range as CSV |

Common query parameters for the summaries: `from`, `to` (required), `granularity` = `day` \| `month` \| `year` (default `day`), `model` (optional filter).

Summary response:

```json
{
  "range": { "from": "2026-11-04", "to": "2026-12-03", "granularity": "day" },
  "totals":   { "inputTokens": 0, "cachedInputTokens": 0, "outputTokens": 0, "totalTokens": 0,
                "calls": 0, "errorCalls": 0, "estimatedCalls": 0, "priceMissingCalls": 0,
                "ragRequests": 0, "costUsd": "0.00", "activeUsers": 0 },
  "previous": { "totalTokens": 0, "costUsd": "0.00", "ragRequests": 0 },
  "series":     [ { "bucket": "2026-11-04", "inputTokens": 0, "outputTokens": 0, "costUsd": "0.00" } ],
  "byModel":    [ { "model": "…", "calls": 0, "inputTokens": 0, "outputTokens": 0, "costUsd": "0.00" } ],
  "byCallType": [ { "callType": "chat", "totalTokens": 0, "costUsd": "0.00" } ]
}
```

- `totalTokens = inputTokens + outputTokens`.
- `previous` covers the period of the same length immediately before `from`.
- `activeUsers` is present only on the admin system summary: distinct users with at least one call in the range, excluding `__system__`.
- `bucket` is a date for `day`, `YYYY-MM` for `month`, `YYYY` for `year`.

Ranking parameters: `from`, `to`, `sort` = `tokens` \| `cost` \| `requests` (default `tokens`), `order` = `desc` \| `asc` (default `desc`), `search` (matches user name or email), `page` (default 1), `pageSize` (default 50, max 200).

Ranking response: `{ "items": [ { "userId", "displayName", "department", "totalTokens", "ragRequests", "costUsd" } ], "page", "pageSize", "total" }`. `department` is included only if the app's user directory has such a field; otherwise the field and the UI column are omitted.

### 8.2 Rules
- **FR-API-01.** `/api/usage/me/*` MUST take the user ID from the session only. It accepts no user ID parameter (AR-4).
- **FR-API-08.** `/api/usage/me/summary` MUST NOT return any cost: the `costUsd` fields and `priceMissingCalls` are omitted from `totals`, `previous`, `series`, `byModel` and `byCallType`. The server omits them; hiding them in the UI is not enough.
- **FR-API-02.** `/api/usage/admin/*` MUST require the app's existing administrator role and return 403 otherwise.
- **FR-API-03.** All endpoints read `usage_daily` only, plus the user directory for names in the ranking.
- **FR-API-03a.** If the user directory is a table in the same PostgreSQL database, the ranking joins to it. If it is external (identity provider, LDAP, another service), the ranking is ordered and paged on `usage_daily` alone and names are resolved for the returned page only; `search` first resolves matching user IDs from the directory (capped at 1,000) and filters by them. The builder MUST find out which case applies before planning the ranking.
- **FR-API-04.** `from`/`to` are validated: `from ≤ to`, and the range is at most 366 days for `day`, 5 years for `month` and `year`. Invalid input returns 400.
- **FR-API-05.** Admin summary and ranking responses MUST be cached in Redis for 60 s, keyed by the full parameter set. `me` responses are not cached.
- **FR-API-06.** The ranking of users with zero usage in the range is out of scope: ascending order lists the least-active users **among those with any usage**. **(author's call)**
- **FR-API-07.** CSV export contains the same columns as the ranking, all rows for the range, no pagination, capped at 100,000 rows.

`ponytail:` system-wide queries aggregate `usage_daily` on demand. If a one-year system query exceeds NFR-06 at real data volume, add a `usage_daily_system` rollup keyed by `(usage_date, model, call_type)`, upserted in the same flush transaction.

---

## 9. User interface

Two pages in the RAG app. The owner reviewed the layout below and accepted it without changes.

### 9.1 "My usage" (every signed-in user)

```
[Today][7 days][30 days][This month][This year][Custom…]      [Group by: Day ▾][Model: all ▾]

┌ Total tokens ┐ ┌ Input / Output ──┐ ┌ RAG requests ──┐
│ 1.84M  ▲12%  │ │ 1.52M / 0.32M    │ │ 612            │
│ vs previous  │ │ cached: 0.41M    │ │ ~3.0K tok/req  │
└──────────────┘ └──────────────────┘ └────────────────┘

┌ Tokens per bucket (stacked: input, output) ─────┐ ┌ By call type ───┐
│  bar chart                                      │ │ Chat       71%  │
│                                                 │ │ Embedding  18%  │
│                                                 │ │ Rerank      6%  │
└─────────────────────────────────────────────────┘ │ Other       5%  │
                                                    └─────────────────┘
┌ By model ───────────────────────────────────────────────────────────┐
│ Model | Calls | Input | Output                                      │
└─────────────────────────────────────────────────────────────────────┘
```

### 9.2 "System usage" (admin only)

```
[Today][7 days][30 days][This month][This year][Custom…]   [Group by ▾][Model ▾][Export CSV]

┌ Total tokens ┐ ┌ Estimated cost ┐ ┌ Active users ──┐ ┌ RAG requests ──┐
│ 412M   ▲7%   │ │ $1,286  ▲5%    │ │ 3,418          │ │ 148K           │
│              │ │                │ │                │ │ errors: 0.6%   │
└──────────────┘ └────────────────┘ └────────────────┘ └────────────────┘

┌ Tokens and cost per bucket ─────────────────────┐ ┌ Cost by model ──┐
│  bar chart                                      │ │ table           │
└─────────────────────────────────────────────────┘ └─────────────────┘

┌ User ranking  [search…]   sortable: tokens / requests / cost ─────────┐
│ # | User | Department | ▇▇▇▇▇▇ | Tokens | Requests | Cost             │
│ click a row → that user's "My usage" view (admin, read-only)          │
│ pagination                                                            │
└───────────────────────────────────────────────────────────────────────┘
```

### 9.3 Requirements
- **UI-01.** Range presets: Today, 7 days, 30 days (default), This month, This year, Custom. "Group by" offers Day, Month, Year; the default is Day for ranges up to 92 days and Month above that.
- **UI-02.** The selected range, grouping and model filter are kept in the URL query string so a view can be shared and reloaded.
- **UI-03.** KPI cards show the change against the previous period when `previous` is non-zero.
- **UI-04.** The "errors" figure is `errorCalls / calls`.
- **UI-05.** When `estimatedCalls > 0`, the token cards show a note "includes N estimated calls". When `priceMissingCalls > 0`, the cost card shows a warning "N calls had no price; cost is understated". The admin page lists the models affected.
- **UI-06.** Cost is labelled "Estimated cost" wherever it appears. Cost appears only on admin views: the System usage page and the admin's view of one user (UI-08), which adds the Estimated cost card and the Cost column to the §9.1 layout. The "My usage" page shows no cost.
- **UI-07.** The System usage page and its navigation entry are not rendered for non-admins. This is in addition to FR-API-02, not instead of it.
- **UI-08.** Clicking a ranking row opens the same layout as §9.1 for that user, fed by `/api/usage/admin/users/{userId}/summary`, with the user's name in the heading.
- **UI-09.** Empty, loading and error states are shown for every card, chart and table. Charts have text alternatives (the tables beneath them carry the same data), and all controls are keyboard-operable.
- **UI-10.** Numbers are abbreviated (K, M, B) with the exact value available on hover or focus.
- **UI-11.** The pages use the RAG app's existing UI framework, component library and chart library. If the app has no chart library, the builder picks one and states the choice.

Data on the dashboard is up to one flush interval behind, plus up to 60 s of cache on admin views. The UI does not need to say so.

---

## 10. Non-functional requirements

- **NFR-01.** `recorder.record()` p99 ≤ 50 µs, with no I/O and no `await`, measured in a micro-benchmark of 1 million calls.
- **NFR-02.** With usage capture enabled versus disabled, p95 latency of a chat request and time to first token of a streamed answer differ by less than 1 % or 2 ms, whichever is larger, under a load test at the peak in §1.5.
- **NFR-03.** Event-loop delay p99 attributable to a flush is ≤ 20 ms at 5,000 events per batch.
- **NFR-04.** Recorder memory is bounded: with default settings, at most about 100 MB per process in the worst case (full live buffers plus one in-flight batch during retries), and a few MB in normal operation.
- **NFR-05.** With PostgreSQL unavailable for 10 minutes, LLM calls continue normally, memory stays within NFR-04, and aggregate totals for that window are complete after recovery (unless FR-BUF-04 was hit, which is counted).
- **NFR-06.** Read API p95: ≤ 500 ms for `me` summaries; ≤ 2 s for admin summaries and ranking over ranges up to 92 days; ≤ 5 s over one year. Measured on a dataset matching §1.5.
- **NFR-07.** Metrics exported through the app's existing metrics mechanism: `usage_events_recorded_total`, `usage_raw_dropped_total`, `usage_agg_dropped_total`, `usage_events_without_context_total`, `usage_capture_errors_total`, `usage_flush_failures_total`, `usage_flush_ambiguous_total`, `usage_flush_duration_ms`, `usage_buffer_events` (gauge), `usage_agg_keys` (gauge).
- **NFR-08.** A master switch `USAGE_ENABLED` (default true). When false, `record` returns immediately and the flusher does not start.

---

## 11. Acceptance tests

- **AC-01.** A non-streaming chat call produces one `usage_event` row and adds the same token counts to the matching `usage_daily` row within 2 flush intervals.
- **AC-02.** A streaming chat call whose caller did not ask for usage: the caller sees no chunk with empty `choices`; one event with `usage_source = 'provider'` is recorded.
- **AC-03.** A streaming call aborted halfway through its `AbortSignal`, and another where the consumer `break`s out of the loop: in each case exactly one event with `status = 'aborted'`, `usage_source = 'estimated'`, non-zero output tokens.
- **AC-04.** A provider error: one event with `status = 'error'`; the original error reaches the caller unchanged.
- **AC-05.** One chat question that makes a rewrite call, an embedding call and an answer call: three events share one `rag_request_id`; `rag_requests` increases by exactly 1 for that user and day.
- **AC-06.** An ingestion job triggered by user U: its embedding events carry `user_id = U`.
- **AC-07.** `record` is made to throw internally (fault injection): the LLM call still returns normally; `usage_capture_errors_total` increases.
- **AC-08.** PostgreSQL is stopped for 2 minutes under load and restarted: no LLM call fails; after recovery, `usage_daily` totals equal the number of calls made.
- **AC-09.** Two processes flush the same `(date, user, model, call type)` keys concurrently for 60 s: no flush fails permanently, and the final counters equal the sum of both processes' events.
- **AC-10.** A flush is forced to fail after the statements run but before commit, then retried: counters in `usage_daily` are added once, and there are no duplicate `usage_event` rows.
- **AC-10a.** The connection is cut while `COMMIT` is in flight: the batch is not retried, `usage_flush_ambiguous_total` increases, and no counter is added twice.
- **AC-11.** `rawEvents` is filled to capacity: further events increment `usage_raw_dropped_total`, and their tokens still reach `usage_daily`.
- **AC-12.** `SIGTERM` with events in the buffer: they are in the database after the process exits.
- **AC-13.** A model with no price row: cost 0, `price_missing_calls` incremented, the UI warning appears.
- **AC-14.** A price row with a later `effective_from` is added: events before it keep the old cost; events after the next price reload use the new one, including when both fall into the same `usage_daily` row.
- **AC-15.** A non-admin calls any `/api/usage/admin/*` endpoint: 403. A non-admin cannot obtain another user's data from `/api/usage/me/summary` by any parameter. The `/api/usage/me/summary` response contains no cost field.
- **AC-16.** Month and year grouping return the sum of the corresponding days.
- **AC-17.** The maintenance job run twice in a row makes no changes the second time; partitions older than the retention are gone. With a partition deliberately missing, a flush still writes the aggregates and counts the raw rows as dropped.
- **AC-18.** NFR-01, NFR-02 and NFR-03 measurements are within their limits.
- **AC-19.** A search of the usage tables after a test run finds no prompt or completion text.

---

## 12. Left to the builder

To check in the RAG app's code before planning (the app is not in this repository):
- which backends and base URLs the shared client talks to, and how rerank is called (FR-CAP-10a, FR-CAP-20);
- which OpenAI SDK features callers use (FR-CAP-10b);
- how a chat question reaches the server and which job library runs background work (FR-CAP-02, FR-CAP-03), including whether that library preserves `AsyncLocalStorage` context or the context must be re-created in the worker from the job payload;
- where the user directory lives and the type of a user ID (FR-API-03a).

Free choices:

- File and module layout, naming, and how the wrapper hooks into the existing shared client.
- The migration tool and the scheduler for the maintenance job: use what the app already uses.
- How `callType` is derived for each method of the shared client.
- The exact SQL, provided it meets §6.4, §6.5 and FR-BUF-15/16.
- Chart types and visual styling, within §9 and the app's design system.
- Whether partitions are managed by hand-written SQL or by `pg_partman`, if it is already installed.

## 13. Owner decisions and open points

Decided by the owner on 2026-12-03:
1. Approach A (§2), with the data-loss behavior in §5.3.
2. Time zone: follow the server; store instants per the database configuration; nothing hard-coded (FR-BUF-05, FR-DB-04).
3. Raw events are kept for 30 days (FR-DB-40).
4. Ordinary users do not see cost; only administrators do (FR-COST-07, FR-API-08, UI-06).

5. Current load: 1 backend pod, about 200 requests per second (§1.5).

Still open: nothing that blocks implementation. The "not stated" rows in §1.5 use the author's assumptions.
