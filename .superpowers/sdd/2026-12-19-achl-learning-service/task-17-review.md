# Task 17 review: web chat verified-run mode and ACHL admin view

**Commit reviewed:** `abb691d` on `achl/t17` (base `a171fa2`)
**Reviewer scope:** read-only. Diff package, `web/src/*`, `web/e2e/achl.spec.ts`, `scripts/e2e.ts`, `scripts/evidence.ts`, backend `app/achl/routes.ts`, `files.ts`, `feedback.ts`, `oneshot.ts`, `admin.ts`, `app/main.ts`, spec §4.4.
**Re-run:** `npx vitest run src/achl.test.ts` in `web/` gives 9/9. No full suites were re-run; the implementer reports web 25/25, e2e 10/10, vitest 643/643 and a clean typecheck.

**Verdict: CHANGES REQUIRED** (0 Critical, 2 Important, 11 Minor)

---

## Spec and brief compliance

| # | Requirement | Status | Evidence |
|---|---|---|---|
| B1 | `api.ts`: listTemplates, suggestTemplate, raw `uploadFile` with `x-file-name`, startVerifiedRun, sendFeedback, file download, admin calls | ✅ | `web/src/api.ts:129-249`. `fileUrl(id)` became `downloadFile()` (fetch + blob), as note 1 requires. |
| B2 | `events.ts` folds `achl.stage` and `achl.result` | ✅ | `events.ts` `case "achl.stage"` / `"achl.result"`. The result is sanitised field by field. |
| B3 | Composer: 📎 Attach, template picker, ⓘ suggestion for free text with attachments | ✅ | `Chat.tsx` (suggest effect, debounced 300 ms; picker only when templates load). |
| B4 | `View` gains `"achl-admin"`, no router | ✅ | `App.tsx:82`. No router dependency was added. |
| B5 | Statuses verified, incomplete, failed, cancelled; unknown reads incomplete | ✅ | `VerifiedRun.tsx` `headline()`, matching `renderUserResult` in `routes.ts`. |
| B6 | Scan badge for 5 states; download disabled unless allowed; `pii_warn` confirms | ✅ | `downloadState()`; `window.confirm` then `?confirmPii=1`. The backend `canDownload` enforces the same rules. |
| B7 | Card always shows the disclaimer and "Names not checked" | ✅ | `DISCLAIMER` is rendered unconditionally. `names_not_checked` is always appended by `oneshot.ts:353`. |
| B8 | Feedback is 👍/👎 plus a fixed-enum reason, no free text | ✅ | `Feedback` in `VerifiedRun.tsx`. The reason enum matches `feedback.ts` `REASONS`. |
| B9 | Admin: cells (profile, stage, rates, flags), release detail with approve, pause, rollback (`expectedRevision`), fixtures approve/revoke, roles and budget, file release, audit, profile badge on every decision | ⚠️ partly | All sections are present and `expectedRevision` is sent. Pause and rollback sit in the cells table, which is fine. The profile badge disappears when there are no cells (M-2). |
| B10 | Unit tests: stage folding, no "correct"/"legally", download disabled while pending | ✅ (weak in one place) | `achl.test.ts`. The scan-status loop in the wording test is vacuous (M-4). |
| B11 | Scripted Playwright scenario, steps 1–7, via `E2E_ACHL_SCRIPTED=1` in `scripts/e2e.ts` | ⚠️ | All seven steps exist, with the accepted deviations. The cleanup evidence for verified runs is claimed but not checked (I-2). The step 7 UI assertion is weak (M-5). |
| N1 | Uploads and `GET /files/:id` send `x-conversation-id`; download is fetch + blob, never a bare href | ✅ (with a bug) | `api.ts` `uploadFile` / `downloadFile`. The header value is not stable across remounts (I-1). |
| N2 | 👍/👎 only after `achl.result` (receipt) | ✅ | The card mounts only on `achl.result`. `oneshot.ts` commits the receipt before `deliver()` (lines ~866–877), and a 409 is shown as a retry message. |
| N3 | `NOT_CHECKED:<id>` renders as "not checked"; no "correct"/"legally" in dynamic text; fixed disclaimer | ✅ (by content, not by construction) | `limitationText()`. Unknown checker limitations pass through raw (M-3). |
| N4 | pending, secret_blocked and scan_failed disable download; pii_warn confirms | ✅ | `downloadState()`, plus the server gate in `files.ts:260`. |
| N5 | Admin shows only ids, digests, enums and numbers; operator credential; `expectedRevision`; read-only when disabled | ✅ / ⚠️ | No prompt, content or error string is shown. `errorCode()` shows the backend `error` code, and the backend `errorHandler` only emits codes or `internal_error`. The credential is the session cookie (accepted below). The read-only state is untested, and it also blocks the read-only release lookup (M-1). |
| §4.4 | Follow-up: "The user may attach earlier outputs as new inputs" | ➖ not in the brief | The backend `/runs` only accepts `role = 'input'` file ids, so this is not possible today. Out of scope for T17. |

## Adjudication of the self-reported deviations and concerns

| Item | Ruling | Reason |
|---|---|---|
| `q4.csv` instead of `q4.xlsx` | **Accepted** | The scripted path suggests `jobbench_professional`, whose permitted sources include csv. A `.xlsx` would need a real workbook to pass `checkContent`. The scenario's intent (attach, suggest, accept) is kept. The `.xlsx` upload path is therefore not e2e-covered. |
| Run history per sidebar (one card at a time) | **Accepted** | The brief says to reuse the existing Chat reducer, which is single-run. Spec §4.4 "follow-up starts a new verified run" is met. The sidebar shows 2 distinct run ids. |
| "Verified chat" renamed to "Verified text" | **Accepted** | A history item containing "chat" collides with `getByRole('button', { name: 'Chat' })`, which matches substrings, in later specs (`workers: 1`, shared DB). The launcher scenario is renamed consistently. |
| Feedback step moved before normal chat | **Accepted** | This follows from the single-card transcript. Feedback is still given on a real, receipted run. |
| Admin uses the session cookie, not a token header | **Accepted** | `admin.ts` does no authentication itself. The `/api` gate in `main.ts:111-122` accepts `Bearer <operatorToken>` **or** the `HttpOnly; SameSite=Strict` session cookie issued by `POST /api/login` for that same token. `roleOf()` defaults to `approver` when there is no `x-achl-role` header. No token is held in JS. This is the same credential path the rest of the UI uses. |
| Read-only admin has no automated test | **Accepted as a gap → M-1** | The true gate is the backend: `achlAdminRouter({ readOnly })` answers 503 to every non-GET at boot. The UI fieldset is a convenience, so a missing UI test is Minor. |
| `scripts/evidence.ts` `verifyEvidence` "fix" | **Code accepted; rationale inaccurate → M-10** | The original code compared against `scenarios.length`, which is never consumed, so there was no pre-existing bug. The change (`required = expected.length` before the loop) is the correct way to include the `extra` scenarios. No test covers the new `extra` parameter. |
| Commit trailer Haiku 5.5 instead of the brief's Opus 5.5 | **Controller's call → M-9** | — |

## Specific checks requested

- **XSS:** Clean. There is no `dangerouslySetInnerHTML` or `innerHTML` anywhere in `web/src`. File names, check ids, limitations, release ids and the suggestion id are all React text nodes. Server-side, output and input names pass through `sanitizeName` (`files.ts:66`) before reaching `Content-Disposition`. The `link.download = file.name` assignment is a property, not markup.
- **Blob URL revocation:** OK. `URL.createObjectURL` runs only after a successful fetch, and it is revoked after 10 s (`VerifiedRun.tsx` `download()`). Nothing leaks on the error path.
- **Conversation id vs the chat's own id:** **Bug → I-1.** The id is per `Chat` mount, not per conversation or run.
- **Client-side trust:** The backend is the real gate for everything the UI gates:
  - scan gating: `canDownload`, 409 `scan_pending` / `pii_confirmation_required`, 403 `scan_blocked`;
  - conversation binding: download 404, and `/runs` checks `f.conversationId === conversationId`;
  - feedback before the receipt: 409 `run_not_finished`;
  - boot read-only: 503 on non-GET;
  - stale revision: CAS returns 409 `stale_revision`;
  - roles: `gate()`.

  One case where the UI is the only gate: with the runtime emergency switch off, the admin router is not `readOnly`, so the backend accepts writes while the UI disables them. That backend behaviour is deliberate, because an approver must still be able to act, so the UI is stricter, not weaker. See M-1.
- **Do the tests exercise the notes?**
  - N1: Yes, implicitly. A download without the matching header would 404, and `/runs` refuses files from another conversation, so step 1 → 4 passing proves the header round-trip.
  - N2: Partly. The 409 path is not tested. The ordering is guaranteed by `oneshot.ts`.
  - N3: Yes for the mapping, but with fixed inputs only (M-3, M-4).
  - N4: Unit-tested via `downloadState()`. There is no component-level test that the button is disabled.
  - N5: Not tested (M-1).

---

## Findings

### Critical

None.

### Important

**I-1. The conversation id changes whenever `Chat` remounts, so earlier outputs become undownloadable.**
`web/src/Chat.tsx:59` `const [conversationId] = useState(() => crypto.randomUUID());` · `web/src/App.tsx:82` renders `Chat` conditionally.

Switching to *ACHL admin* or *Providers* and back, or reloading the page, mounts a new `Chat` with a new UUID. `refreshSessions(true)` re-adopts the newest run (or the user picks one from the sidebar), the SSE replay rebuilds the card, and `FileRow` downloads with the new id. Output rows carry the run's original `conversation_id` (`oneshot.ts:337`), so `routes.ts` answers 404 `not_found` and the user sees "Download refused: not_found" on a verified result. Pending attachments are also orphaned. The e2e never leaves the chat view, so it cannot catch this.

**Fix (smallest):** keep the id per tab. For example, `useState(() => sessionStorage.getItem("achl.conversationId") ?? (() => { const id = crypto.randomUUID(); sessionStorage.setItem("achl.conversationId", id); return id; })())`. A run opened from another tab's history would still fail; if that matters, the backend can return `conversationId` on the session summary, and the card can use the run's own id. Add one e2e step: after the download, click *ACHL admin*, then *Chat*, and download again.

**I-2. The launcher drops verified runs from all evidence checks, while its comments claim cleanup is proven.**
`sample-code/scripts/e2e.ts:183` ("…so the launcher still proves cleanup") and `:232-236` ("Verified runs have their own evidence (cleanup above…)").

`achlIds` sessions are filtered out of `verifyEvidence`, and nothing else fails on them. `verifyNoSandboxes` only *records* `cleanup` and `remainingSandboxes`, and `leftover` goes into `summary` without failing the run. A verified run that never reaches `cleanup = done`, leaves a sandbox, or is missing entirely (count ≠ 2) still yields `passed: true`. The fake `provisionAchl` may also never register with `scripted.findByRun`, so `remainingSandboxes` may be empty by construction.

**Fix:** after `achlIds`, push failures when any verified session has `cleanup !== "done"`, `remainingSandboxes.length > 0`, or `outcome !== "completed"`, and when `achlIds.size !== 2`. If the fake's sandboxes are invisible to `findByRun`, also assert `achlFake` holds no live sandbox, or correct the comment.

### Minor

**M-1. Read-only admin: the release lookup is blocked, the state starts enabled, and there is no test.** `web/src/Admin.tsx:45`, `:98`, `:148`.
- The `<fieldset disabled>` also disables the *Load release* form, which is a GET. Read-only mode should still allow release detail.
- `achlOff` starts `false`, so the mutation controls are live until the probe resolves.
- No test covers this.

**Fix:** move the digest lookup form outside the fieldset. Initialise `achlOff` to `true` (or `null` → disabled) until `listTemplates` settles. Add one unit or e2e check, for example a launcher run with `achlEnabled: false` that expects the read-only notice. Optionally note that the UI also blocks rollback during a runtime emergency-off, where the backend would allow it, and that there is no UI to re-enable the emergency switch (not in the brief).

**M-2. The profile badge is missing when no cell exists.** `web/src/Admin.tsx:76`. The profile is derived from the first cell's deployment. On a fresh install there are no cells, so the fixture, role, budget and file-release decisions show no badge, which goes against the brief's "a `local` profile badge on every decision" and spec §6 ("The admin view and every decision record carry the active profile name"). **Fix:** expose `settings.thresholdProfile` from an admin GET (for example `GET /admin/cells` wrapped as `{ profile, cells }`, or a tiny `GET /admin/profile`) and badge from that.

**M-3. Checker limitations are free text, not fixed codes.** `web/src/VerifiedRun.tsx:32` renders `Limitation: <raw>`. `web/src/events.ts:57` claims "Limitations are fixed codes". The checker emits prose, for example `checks.mjs:885` "isolated-subprocess-dom-harness: not a full headless browser render". Note 3 therefore holds only because today's checker strings happen not to say "correct" or "legally". **Fix:** correct the comment, and either map unknown limitations to a fixed phrase ("Other limitation reported by the checker") or add a unit test over the checker's known limitation strings.

**M-4. The wording test's scan loop is vacuous, and the scan badges are not covered.** `web/src/achl.test.ts:48` loops over five scan statuses, but `resultText()` ignores `files`, and `SCAN_TEXT` is not part of the tested text. **Fix:** include `SCAN_TEXT[f.scanStatus]` per file in `resultText()`, or assert `Object.values(SCAN_TEXT)` and `STATUS_TEXT` against the regex.

**M-5. The e2e step 7 assertion is satisfied before the new run starts.** `web/e2e/achl.spec.ts:60`. The previous verified run already shows "Run finished: completed" (`mapSession` maps verified to completed, and the status text is in `Chat.tsx:304`), so the assertion can pass on stale state. The real proof is the launcher scenario `["Verified text: <b>x</b>", "completed"]`. **Fix:** first assert the transcript shows `You: Verified text: <b>x</b>` (the literal, which also re-checks escaping), then the finish line.

**M-6. The Attach control changes normal chat when ACHL is off or no template is used.** `web/src/Chat.tsx:435`. 📎 Attach is always rendered. With ACHL off, every upload fails with "Upload refused: achl_disabled", against AR-3 (normal chat unchanged). With attachments but no template, `send()` silently ignores them. **Fix:** render the attach control only when `templates.length > 0`, and show a hint ("attachments are only used by verified runs") or clear the attachments on a normal send.

**M-7. Downloads do not trigger the login screen on 401.** `web/src/api.ts:174` `downloadFile` bypasses `unwrap`, so a 401 never dispatches `UNAUTHORIZED_EVENT`. **Fix:** `if (res.status === 401) window.dispatchEvent(new Event(UNAUTHORIZED_EVENT));` before throwing.

**M-8. An admin-released blocked output cannot be downloaded from the card.** The card is an `achl.result` snapshot with no `releasedBy`, so `secret_blocked` and `scan_failed` stay disabled after an admin release, even though `canDownload` would allow it. This is consistent with binding note 4, but it leaves no user path for the spec's "Download needs an admin release" (§9). Track it as a follow-up (for example, try the download and let the backend decide, or re-query the file state).

**M-9. Commit trailer.** The commit uses `Co-Authored-By: Claude Haiku 5.5`, and the brief asked for Opus 5.5. This is the controller's call; amend it if the Opus line is required.

**M-10. The report misdescribes the `evidence.ts` change.** The original `scenarios.length + 3` was not buggy. The new `required` line is correct for `extra`. No test covers `extra` (`tests/evidence.test.ts` is unchanged). **Fix:** correct the report and add one case to `evidence.test.ts` with an extra scenario.

**M-11. `crypto.randomUUID()` needs a secure context.** `Chat.tsx:59`. On a non-localhost `http://` origin it is undefined and `Chat` throws at mount, which would break normal chat too. That is fine for the loopback-only sample. If remote http hosting is ever allowed, fall back to `crypto.getRandomValues`.

---

## ⚠️ Cannot verify

- The full suites (web 25/25, e2e 10/10, backend 643/643, typecheck): not re-run, per the instructions. Only `achl.test.ts` (9/9) was re-run.
- Whether `fakeSandbox().provisionAchl` sandboxes are visible to `scripted.findByRun`, which decides whether I-2's recorded `remainingSandboxes` is meaningful. The `tests/achl/scripted-bridge.ts` internals were not read.
- The rendered UI. No browser session was run, so the remount bug in I-1 is derived from the code path (`App.tsx` conditional render, `useState` initialiser, `routes.ts` conversation check), not reproduced.
- The intermittent `ERR_INVALID_STATE` from `RunService.expire` reported by the implementer. It is not in this diff, and its cause was not investigated.

---

## Re-review r1

**Commit reviewed:** `ab39197` (fix round 1; diff `623a975..ab39197`). Read-only.
**Re-run:** `npm.cmd --prefix web test` gives 30/30. `npx vitest run tests/evidence.test.ts tests/achl/oneshot.test.ts tests/achl/rollout.test.ts` gives 99/99. The scripted and default Playwright runs were not re-run.

**Verdict: APPROVED** (0 Critical, 0 Important, 1 Minor, 1 Nit; none of them block)

### Prior findings

| # | Status | Evidence |
|---|---|---|
| I-1 | ✅ Fixed | `oneshot.ts:352` puts `conversationId` in `achl.result`. `events.ts` sanitises it, and `VerifiedRun.tsx` uses `result.conversationId ?? chat id`. The only caller is `routes.ts:145`, and `/runs` requires and validates `conversationId`, so new runs always carry it. Older events without it fall back to the previous behaviour. Backend test `oneshot.test.ts` and e2e step 4b cover the fix (remount, then open from history, then download again). The implementer reports RED→GREEN. |
| I-2 | ✅ Fixed | `scripts/e2e.ts:72` `verifyVerifiedRuns` fails on: a run count other than 2, `cleanup !== "done"`, remaining sandboxes, `outcome !== "completed"`, and live test-double sandboxes (`:254`). Confirmed: `{ ...scripted, provisionAchl }` leaves `create`/`findByRun`/`destroy` on the scripted sandbox, whose methods are closures, so the spread is safe. `oneshot.ts:648/944/950` call those, so `verifyNoSandboxes` sees the verified sandboxes. The comments are now accurate. The failure paths have no negative test; that is acceptable for a launcher check. |
| M-1 | ✅ | The release lookup sits outside the fieldset. Approve keeps `readOnly ||`. `achlOn` starts `null`, which is read-only. There is a unit test for `isReadOnly` and an e2e in the default suite (notice shown, `File id` disabled, `Digest` enabled). See R1-M1. |
| M-2 | ✅ | `GET /admin/profile` is behind the `/api` auth gate plus `gate("view")` and returns only the `production\|local` enum (AR-1). The read-only router lets the GET through. Rollout R1-8 asserts it. Every decision badge uses it. |
| M-3 | ✅ | Unknown limitations map to the fixed phrase "Other limitation reported by the checker". The comment is corrected. List keys now include the index, which handles duplicate limitations. |
| M-4 | ✅ | `resultText` includes the per-file scan text. `STATUS_TEXT` and `SCAN_TEXT` are asserted against `/correct\|legally/`. |
| M-5 | ✅ | Step 7 asserts the literal `You: Verified text: <b>x</b>` first. |
| M-6 | ✅ | Attach renders only when `templates.length > 0`. ACHL off gives a 503, `templates = []`, and so no Attach button, which leaves normal chat unchanged (AR-3). A normal send clears the attachments and shows a hint. |
| M-7 | ✅ | `api.ts` dispatches `UNAUTHORIZED_EVENT` on a 401, and a unit test covers it. |
| M-8 | ➖ Deferred to T18 (controller ruling) | — |
| M-9 | ➖ Accepted (controller ruling) | — |
| M-10 | ✅ | The report is corrected. The new `evidence.test.ts` case covers `extra` (the required set and the provider floor). |
| M-11 | ✅ | A ponytail note was added at `Chat.tsx:59`. |

### Specific checks

- **Does `conversationId` in `achl.result` weaken the file binding? No.**
  - `achl.result` is stored as a session event. It can only be read through `/api/agent/sessions/:id/events`, behind the single `/api` gate (`main.ts:111-122`: the operator bearer token or the session cookie).
  - The sample has one principal (`achl_file.owner` is always `operator`), so the event cannot reach another user.
  - The conversation id was never a secret. The client generates it, its format is checked against `CONVERSATION_ID`, and whoever could read the event could already list every session.
  - The binding still holds. `GET /files/:id` still needs `x-conversation-id === file.conversationId` (`routes.ts:96`), and `/runs` still refuses inputs from another conversation (`routes.ts:134`).
  - What changes is intended: whoever can read a run's result can download that run's outputs. As a side effect, a client holding that id could also start a new run reusing that conversation's unexpired inputs, but it is the same principal.
  - If the app ever has several users, event reads need per-owner scoping. That is a prerequisite with or without this change.
- **`GET /admin/profile`:** authorisation and AR-1 are OK (see M-2 above).
- **The template picker resets on remount, and finished runs are not re-adopted: not a regression.** `shouldAdopt` (in `api.ts`, used at `Chat.tsx:78`) re-adopts only running runs or runs with cleanup pending. That rule predates T17 and applies the same way to normal chat. The original I-1 text ("re-adopts the newest run") overstated it. Before T17 there was no picker. Prompt and active run already reset on remount, and a finished run is reached from history, which now downloads correctly. On remount, attachments that were not yet sent are orphaned and expire through the file TTL. This is acceptable.
- **Binding constraints:**
  - Download via fetch + blob with the header: unchanged.
  - Feedback only after the receipt: unchanged; the card mounts on `achl.result`.
  - No "correct"/"legally" in dynamic text: now holds by construction.
  - Admin shows ids, digests, enums and numbers only: the release detail and profile add enums and numbers only.
  - Read-only when ACHL is off: yes.
  - AR-3: yes.
- **The skipped e2e test is by design.** `web/e2e` holds 11 tests: chat 8, providers 1, achl 2. The two ACHL tests skip each other's mode.
  - The default suite (`achlEnabled: false`, `e2e.ts:176`) runs the read-only/Attach test and skips the scripted verified-run test.
  - `E2E_ACHL_SCRIPTED=1` does the opposite.
  - So both modes report 10 passed and 1 skipped.

### Findings

**R1-M1 (Minor). Any probe failure shows "ACHL is disabled".** `web/src/Admin.tsx:65`, `:103`. `listTemplates().then(() => true, () => false)` treats a 401, a network error or a 5xx the same as `achl_disabled`. Keeping the view read-only in those cases (fail closed) is right, but the notice wrongly says ACHL is disabled. **Fix (optional):** keep the error code, and show "ACHL is disabled" only for `achl_disabled`; otherwise show "ACHL state unknown (<code>): this view is read-only."

**R1-N1 (Nit). Stale header comment.** `web/e2e/achl.spec.ts:5` says the default suite "skips this file". It now runs the read-only test. **Fix:** reword it to "runs only the ACHL-off read-only test".
