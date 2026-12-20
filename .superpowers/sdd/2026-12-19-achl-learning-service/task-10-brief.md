### Task 10: One-shot run, user API, files, suggestion and feedback

**Files:**
- Create: `app/achl/oneshot.ts`, `app/achl/routes.ts`, `app/achl/files.ts`, `app/achl/suggest.ts`, `app/achl/feedback.ts`, `tests/achl/oneshot.test.ts`, `tests/achl/routes.test.ts`, `tests/achl/files.test.ts`, `tests/achl/scripted-bridge.ts`
- Modify: `app/main.ts`. Mount `achlRouter` at `/api/achl` before the `/api` 404 catch-all, and accept a `body` limit of 20 MB only on `POST /api/achl/files` (raw).

**Interfaces:**
- Consumes:
  - Tasks 3–8 (`buildAssignment`, `resolveRelease`, `recordAssignment`, `BridgeClient`, `CheckerSandbox`, `evaluate`, `commitReceipt`, `GrantStore.issue` with purpose).
  - `ProviderStore.reserveSession` / `setAchlRun` / `finish` / `confirmCleanup` and `EventHub.append`.
- Produces, in `oneshot.ts`, `class OneShot(deps: {db; store; hub; grants; sandbox; checker; settings; clock?; bridgeFactory?})`:
  - `startUserRun(input: {sessionId; templateId; params: Record<string,string>; fileIds: string[]; providerId}): Promise<void>`. It never rejects and publishes stage events on the session.
  - `runFixture(input: {fixtureId; packageDigest | packageDraft; profile; origin: "eval"|"sweep"; studyId?}): Promise<RolloutResult>`. It is used by Task 12.
  - `RolloutResult = {verdicts; code; metrics: AchlMetrics | null; usage; deliverables: Record<string,string> /* ≤ 1 MiB total */; trajectory: string /* [ACTION]/[OBSERVATION]/[ERROR], ≤ 50 000 chars */; chargeUsd: number | null}`.
  - `runEditor(input: {studyId; contextTar: Buffer; mission: string}): Promise<{tree: Buffer; text: string; chargeUsd: number | null}>`.
- Run flow:
  1. Bind the template and resolve the release.
  2. Insert the assignment.
  3. Create the sandbox and issue the grant.
  4. Upload `/achl/package/**`, `/achl/assignment.json`, `/achl/env.json` and `/workspace/in/*`.
  5. Launch, then prompt `<binding>:primary`.
  6. On `agent_end`, call `getState`, take snapshot v1, and run the checker.
  7. If it fails with a recoverable code and repairs are left, prompt `<binding>:repair:1` with the findings only, take snapshot v2 and rerun every check. Accept v2 only if all mandatory checks pass; otherwise the user gets v1 as `incomplete`.
  8. Commit the receipt.
  9. Revoke the grant, destroy the sandboxes, and `finish`.
- The outcome is mapped to the session outcome (`verified`/`incomplete` → `completed`).
- Stage events are `achl.stage {stage: "provisioning"|"agent"|"checks"|"repair"|"recheck"|"done"}` and `achl.result {status, checks: [{checkId, verdict}], releaseId, files: [{id, name, scanStatus}], limitations}`.
- Produces, in `routes.ts`:
  - `POST /api/achl/runs {conversationId, templateId, params, fileIds, providerId}` → 202 `{id}`. It returns 409 `slot_busy` only for the user slot, and 503 `achl_disabled` when `!settings.achlEnabled`.
  - `GET /api/achl/templates`, `POST /api/achl/suggest {message, fileTypes}` → `{templateId} | {}`, `POST /api/achl/files` (raw body, `x-file-name` header) → `{id, scanStatus}`, `GET /api/achl/files/:id`, `POST /api/achl/runs/:id/feedback {vote: "up"|"down", reason?: "wrong_result"|"missing_part"|"bad_format"|"other"}`.
- Produces, in `files.ts`, `storeUpload(db, dataDir, {name, bytes, templateId?}): FileRow`.
  - It checks magic bytes against the extension: zip-based OOXML must contain `[Content_Types].xml`, and `vbaProject.bin` or `.xlsm`/`.docm` is refused. Archives are refused, except OOXML.
  - Limits: 0 bytes refused, 20 MiB maximum, 10 files per run.
  - Names are sanitized to `[\w.\- ]{1,120}`, and storage is `data/files/<sha256>`.
  - `canDownload(file, {confirmedPii}) → boolean`: `clean`, or `pii_warn` with confirmation, or an admin release for `secret_blocked`/`scan_failed`. `pending` is never downloadable.
- Produces, in `suggest.ts`, `suggest(templates, message, fileExts): string | null`.
  - It is a deterministic keyword (lowercased, NFC) plus extension match. It returns a single best template only when that template's score is strictly greater than every other; otherwise null.
- Produces, in `routes.ts`, the UI-02 view model `renderUserResult(r: {status; findings: string[]; limitations: string[]}): {userStatus; findingsCount; hasLimitations; claimsLegalValidity: false}`. `userStatus` defaults to `incomplete`.
- Output files: `oneshot` stores each file of the accepted snapshot as an `achl_file` row with role `output`, and takes its scan status and findings (type, count, ranges, versions) from `CheckerOutput.scan`. A `secret_blocked` or `scan_failed` result keeps the card from reporting a deliverable success, even when the checks verified ([A] FR-RST-08). The card shows both states.
- Produces, in `feedback.ts`, `recordFeedback(db, runId, vote, reason)`, which upserts the daily counter by cell, release, vote and reason. It never touches buckets.

- [ ] **Step 1: Write the failing tests** with `scripted-bridge.ts`, a fake `BridgeClient` that plays scripted JSONL, and a fake `CheckerSandbox`:
  - `verified run writes one receipt and releases the slot`.
  - `repair accepted only when v2 passes all checks`.
  - `failed repair returns v1 incomplete`.
  - `kill during agent stops grant and deletes sandbox without upload`.
  - `projection invalid still returns user result`.
  - `ACHL disabled → 503 and no sandbox`.
  - `hostile uploads refused before dispatch`: xlsm renamed `.xlsx`, a zip with a `../` entry, an empty file and 21 MiB. Expect 422 each, and no `sandbox.create` call.
  - `download refused while pending or blocked`: 409 `scan_pending` / 403 `scan_blocked`, and the body has no finding values.
  - `suggest returns null on tie`.
  - `feedback changes only the counter`.
  - `free-text chat creates no receipt`: the existing `POST /api/agent/sessions` writes no `achl_*` rows.
- [ ] **Step 2: Run** `npx vitest run tests/achl/oneshot.test.ts tests/achl/routes.test.ts tests/achl/files.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** Reuse `RunLifecycle`'s timer constants (90 s startup, 15 min total) and its cleanup retry pattern. Do not modify `RunLifecycle`.
- [ ] **Step 4: Run** the full suite with `npx vitest run`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): one-shot verified run, files, suggestion and feedback`.

