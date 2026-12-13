# Product integration and visibility

| Field | Value |
|---|---|
| Document ID | SPEC-DWIKI-001-INT |
| Version | 1.0 (draft) |
| Date | 2026-12-13 |
| Audience | Product, engineering, QA and implementation agents |
| Language | English, normative |
| Status | Proposed companion to [SPEC-DWIKI-001 v1.7](2026-12-08-docs-wiki-design.en.md) |
| Change note | Initial portable contract and acceptance criteria. |

## 0. Conventions

RFC 2119 and the parent §0 apply. Requirement and AC identifiers share the parent namespace. New defaults are **(author's call)**. Reference implementations are informative.

## 1. Target mapping and ownership

**FR-INT-01.** Before enabling a capability, record its host revision, actual entry point, input and output fields, authorization decision, failure behavior, owner, REUSE / CHANGE / NEW classification and passing test. Mark unknowns unverified. A missing security control blocks the affected path. Reuse existing components where equivalent.

| Boundary | Required exchange | Failure outcome |
|---|---|---|
| Ingestion → generation | Tenant, KB, document, source revision, ordered chunks, locators, parser identity, policy epoch, event id | Defer incomplete snapshot, reject cross-scope input |
| Generation → model | Authorized partition, model revision, schema, budgets, opaque handles | Record retryable failure or terminal denial, no partial cache success |
| Generation → publication | Base revision, fence, dependencies, body, claims, bindings, issues and receipt | Conflict discards stale output |
| Publication → sync | Page id, epoch, published revision or withdrawal, event id, projection model | Durable retry with lag visible |
| Retrieval → reader | Caller, tenant, KB, page, revision, epoch, source evidence | Deny on missing proof, suppress restricted metadata |

**FR-INT-02.** Accept completed imports, replacements, reparses, deletes, scope moves, permission changes and configuration changes. At consumption load the authoritative snapshot. Ignore obsolete events only after proving that the newer state covers all withdrawals. Denials take effect independently of queue order. Derived wiki content MUST never enter source ingestion.

**FR-INT-03.** Deduplicate by tenant, KB, operation, subject and desired revision or epoch. Atomically store effects and receipt. Recover unacknowledged work after restart. On lease loss reject the stale fence. On conflict recompute from current inputs. Exhausted attempts remain visible with stage, reason and retry action. Cancellation stops new work and prevents late commits without canceling withdrawals.

## 2. Access and publication

**FR-AUTH-21.** The compilation principal MUST be authorized to read each input. Partition planning, extraction, grouping, shared prompts and caches by compatible access policy. Default to separate groups for unequal permissions. When an authorized workflow combines scopes, limit the whole derivative to the intersection of all contributing source permissions, including summaries, context, links and uncited material influencing prose. An empty intersection cannot publish. A service credential grants no reader access.

**FR-AUTH-22.** At request time verify tenant, KB, operation and current access to every dependency before emitting content, title, snippet, counts, graph edges, citation URLs, exports, agent context or replayed messages. Recheck before tool use and stream delivery. Scope caches to rights and epoch. On policy service failure deny derived output. Role grants and page approval never override source restrictions. An inaccessible record responds as absent. Historical revisions and reviewer previews require source rights too.

**FR-INT-04.** Keep immutable revision snapshots and three independent pointers. Latest is the last accepted working revision. Published is the current reader revision. Indexed is the last fully acknowledged searchable revision. All may be absent. Proposals have their own identity and base and advance none of these. Retain referenced versions despite ordinary history pruning.

| Event | Atomic effect | Reader result |
|---|---|---|
| Save draft 6 over published 5 | Advance latest only | Reader and search retain 5 if eligible |
| Accept proposal | Revalidate base, rights and edited blocks, then create revision | Apply policy as for a new draft |
| Publish 6 | Select 6, increment epoch, persist sync intent | Direct read 6, no derived search hit until acknowledgment |
| Acknowledge 6 | Advance indexed only for matching epoch and live revision | Search may return 6 |
| Withdraw | Clear published and indexed, advance epoch, persist deletion | Immediately absent even during outage |
| Disable search projection only | Clear indexed, advance epoch, persist deletion | Direct authorized read remains available |

**FR-INT-05.** Publication MUST compare expected latest revision, lock, review decision, current source versions, policy epoch and validation outcome in one conditional transition. Approval binds the exact body, evidence and base. Reject stale approvals with conflict. Approvers need edit and source access. Reverts create a fresh revision. Changing a setting never bulk-approves outstanding drafts.

**FR-INT-06.** Before acknowledging source deletion or invalidation, install an authoritative denial and record affected derivative identities, including cache and graph dependencies. If fan-out is delayed, the dependency check itself denies access. Permission-only changes immediately restrict affected readers. Delete or invalidate derived copies and cached extracts per host retention. Locked content stays byte-identical in restricted storage subject to mandatory erasure. Mark stale and require authorized repair. Propose mode creates a private proposal. Revalidate surviving evidence before restoring visibility. A lock cannot preserve a public copy. An expired coordination key cannot revive a withdrawn source.

## 3. Projection and recovery

**FR-INT-07.** Commit publication and durable sync intent in one authoritative transaction or equivalent atomic change feed. Stage lexical and vector projections under tenant, KB, page, epoch, revision and block. Check expected counts, content hashes and evidence before acknowledgment. Never assume a transaction spans independent stores. Only return a hit if both published and indexed match its revision and epoch and live access succeeds. Fall back to authorized primary sources during lag. An authorized empty page has zero searchable blocks.

**FR-INT-08.** Duplicate delivery MUST have one effective outcome. Ignore stale acknowledgments. Keep the newest tombstone or a durable epoch high-water mark through replay. Retry transient failures with bounded backoff, quarantine exhausted events and reconcile on startup, manual repair and scheduled scans. Compare desired and actual manifests, repair missing blocks and remove obsolete projections. Expose oldest pending age, failed count, desired and indexed versions, without source text.

**FR-INT-09.** Full rebuilds MUST stop new incremental claims, drain or fence outstanding writers, stage generation state separately, and replay changes since snapshot before cutover. Never flip on incomplete MAP, page failure, cancellation or stale source epoch. The MAP generation pointer certifies extraction progress only. Page visibility is decided independently. Preserve the previous valid state for recovery and keep withdrawals effective throughout.

**FR-INT-10.** Roll out additive records first. Inventory and back up revisions, policies, evidence and configuration. Backfill into private state, compare a shadow projection, then enable by KB after acceptance. On rollback disable new generation and search boosts, fence workers, deny obsolete projections and restore verified prior reader versions only after current authorization checks. Preserve human edits and replay withdrawals. Validate restore, counts, provenance and denial tests before resuming.

## 4. Delivery and acceptance

P0 maps the host. P1 proves isolation and recovery before enabling retrieval. P4 repeats failure tests under load. The parent §19 tests AC-70..75 apply. Risk of disclosure during lag is controlled by authoritative checks. The builder chooses storage, queue, retry intervals and reconciliation cadence within measured service objectives. Reference behavior includes the version guard in WeKnora fe5536297 [ref: internal/application/repository/wiki_page.go].
