### Task 17: Web chat verified-run mode and admin view

**Files:**
- Create: `web/src/VerifiedRun.tsx`, `web/src/Admin.tsx`, `web/src/achl.test.ts`, `web/e2e/achl.spec.ts`
- Modify:
  - `web/src/api.ts`: `listTemplates`, `suggestTemplate`, `uploadFile(file: File): Promise<{id; scanStatus}>` with a raw `fetch` and the `x-file-name` header, `startVerifiedRun`, `sendFeedback`, `fileUrl(id)`, and the admin calls.
  - `web/src/events.ts`: apply `achl.stage` and `achl.result`.
  - `web/src/Chat.tsx`: the composer gains `📎 Attach` and the template picker; the ⓘ suggestion appears for free text with attachments.
  - `web/src/App.tsx`: `View` gains `"achl-admin"`.

**Interfaces:**
- Consumes the routes of Tasks 10 and 13.
- Text and states, per [D] §4.4:
  - Result statuses `verified | incomplete | failed | cancelled`.
  - Scan badge `clean | pii_warn | secret_blocked | scan_failed | pending`. The download button is disabled unless `canDownload`, and `pii_warn` asks for confirmation.
  - The card always shows "Checks prove structure, not business or legal correctness" and "Names not checked".
  - Feedback is 👍 / 👎 plus a reason select from the fixed enum, with no free text.
- Admin view:
  - A cells table with profile, stage, rates and flags.
  - Release detail with approve, pause and rollback (sends `expectedRevision`).
  - Fixtures with approve and revoke.
  - Roles and budget.
  - File release and audit list.
  - A `local` profile badge on every decision.

- [ ] **Step 1: Write the failing unit tests** in `web/src/achl.test.ts`: `applyEvent` folds stages in order, the result card text never contains "correct" or "legally", and download is disabled while pending.
- [ ] **Step 2: Write the failing Playwright test** `web/e2e/achl.spec.ts`, run through `npm.cmd run e2e` with a scripted bridge and checker (`E2E_ACHL_SCRIPTED=1` swaps `bridgeFactory` and `checker` in `scripts/e2e.ts`). The scenario:
  1. Attach `q4.xlsx`.
  2. The suggestion appears; accept it.
  3. The stages stream.
  4. The verified card shows a download.
  5. A second message starts a new run ID.
  6. A free-text message with no template goes to normal chat with no card.
  7. 👎 + `missing_part` changes only the admin counter.
- [ ] **Step 3: Run** `npm.cmd --prefix web test` and `npm.cmd run e2e`. Expected: FAIL.
- [ ] **Step 4: Implement.** Reuse the existing `Chat` reducer and SSE. Do not add a router.
- [ ] **Step 5: Run** the same commands. Expected: PASS.
- [ ] **Step 6: Commit** `feat(achl): verified-run chat mode and ACHL admin view`.

