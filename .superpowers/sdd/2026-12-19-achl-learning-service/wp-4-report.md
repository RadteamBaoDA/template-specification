# WP-4 report — boot lifecycle, one-shot, UI, scripts, learner

Status: DONE (all 11 items fixed, none skipped). Branch `achl/wp4`, base a8d831b.

Commits:
- abbe4a3 fix(achl): boot lifecycle, one-shot and provider listing (B19–B24, server half)
- d317cb1 fix(achl): admin probe keeps its error code; env-managed providers read-only (B24 UI, B25)
- 8666665 fix(achl): sweep port check follows proxy host; live-loop step 9 name (B26, B27)
- cb55aaf fix(achl): qualify rejects malformed input and treats empty status as missing (B28, B29)

Items:
- B19 done — openAchlDb closes the handle on any setup throw (red before: close 0×).
- B20 done — seeds run before listen; startServers closes servers, lifecycle, ACHL db and store on a boot throw (red before: port stayed bound). No escalation needed.
- B21 done — binary and over-cap deliverables are counted and skipped, later files still delivered.
- B22 done — onCancel disposer kept and called in shutdown() (red before: stop called on closed instance).
- B23 done — db test helper rejects when the holder exits (red before: hang).
- B24 done — PublicProvider.envManaged; UI hides edit/delete for env-managed rows.
- B25 done — probeAchl/achlOffNotice: only achl_disabled says "disabled".
- B26 done — answers() takes host; sweep checks proxyHost (red before: proceeded).
- B27 done — step 9 renamed; docs/achl-ac-map.md step 9 row updated to match.
- B28 done — shape validation up front → INVALID_INPUT hold, policyValid false.
- B29 done — `elif not status`.

Tests: `tests/achl/defects-wp4.test.ts` (new), `web/src/admin-notice.test.ts` (new), additions in `tests/achl/db.test.ts` and `learner/tests/test_qualify.py`.
- sample-code: `npx tsc --noEmit -p .` clean; `npx vitest run` 38 files / 797 tests pass.
- learner: `PYTHONPATH="learner;…/harness2" python -m pytest learner/tests -q --ignore=learner/tests/test_h2_demo.py` → 87 passed.
- web: `npx vitest run` 4 files pass. `npm ci` run in web/.

Concerns / outside list:
- `tests/providers.test.ts` (not in WP-4 list) got one line `envManaged: false` in the exact-shape assertion; needed because B24 adds the field to every provider.
- `web/src/api.ts` `Provider` type lacks `envManaged`; Providers.tsx casts locally. Add the field there in a follow-up.
- Providers.tsx new block is not prettier-formatted (indentation inside the `map` callback).
- B26 test returns early (vacuous pass) if the host cannot bind 127.0.0.2.
- B27 test is a source-string assertion, not behaviour.
- Commit trailer is Claude Opus 5.5 per the task brief; the session attribution reminder names Haiku 5.5.
- Not touched: docs/achl-ac-map.md stale counts (no specific stale figure identified).

## Follow-up

Commit 84cc8df on `achl/wp4`.

- N5: `qualify.py` holds malformed input as INVALID_INPUT (non-dict input, unhashable or non-iterable group/fallback lists, non-finite retry values, non-dict L2Bootstrap); bootstrap tasks and registeredDomains that are malformed return INVALID_PARAMETERS. Tests added in `test_qualify.py`.
- N1: `Provider.envManaged: boolean` in `web/src/api.ts`; cast removed from `Providers.tsx`. Prettier is not installed in web, so formatting is unchanged (N2 still open).
- N4: providers-only `seedEnvModels(store, null)` moved above `createApp`; comment updated.
- M1: B20 test case throws after the management listener is bound; asserts the server close and the store close are called and the port is free.
- M2: B21 over-cap test: a >1 MiB valid UTF-8 file is counted as omitted and the later file is delivered.

Verification: sample-code `tsc --noEmit` clean; `vitest run` 38 files / 799 tests passed; web `tsc` clean, `vitest` 33 passed; learner pytest 91 passed (excluding test_h2_demo.py).
