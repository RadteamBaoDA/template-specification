# WP-1 report (branch achl/wp1)
Commits: 2c55eda B1, b23096a B2, b3f299a B3, 4be1746 B4+B39, 4ab088f B5-B8 + tests.
All 9 items done (B1-B8, B39); tests in sample-code/tests/achl/defects-wp1.test.ts (13 failed before fixes, 16 pass after).
Verify: tsc clean; vitest 38 files / 805 tests pass.
- B1: splitHostPort strips [..]; checker probe strips brackets, ENOTFOUND/EAI_AGAIN on an IP literal => control_failed (exit 5); bash PROBE_SCRIPT extra targets that are IPv6 => exit 5 (fail closed).
- B2: [Content_Types].xml decoded for UTF-16 BOM (LE/BE) and &#x..;/&#..; refs before MACRO_TYPES.
- B3: revoke schedules a 10-min unref'd totals prune unless the run id was re-issued.
- B4: studyScope + price lookup moved inside try; fallback unknown charge.
- B39: nonNeg moved above judgeRoute and used on fault path.
- B5: abort registers a pending "abort" entry; not_running rejects it first; snapshot rejected only by snapshot-scoped codes.
- B6: exit frame failPending("agent exited"). B7: close() wakes events(); events() returns when closed+empty. B8: auth_ok after close destroys socket; reconnect re-checks closed.
Concerns: B1 live IPv6 probe test self-skips when ::1 is unavailable (and passed pre-fix on this host, so the node-script part is guarded by code reading, not a failing test). Bash probe IPv6 rejection untested (no bash harness).

## Fix round 1
- I-1 files.ts decodeXml: UTF-32 BOMs and any NUL after decoding (BOM-less UTF-16/32) throw → `file_content_mismatch`. Tests: BOM-less UTF-16LE/BE, UTF-32LE, UTF-32 BOM refused; plain UTF-8 accepted.
- M-5 zipEntries throws on duplicate entry name. Test added.
- M-1 routes-policy no-fault path uses `nonNeg`. No fixture has a negative cost. Test added.
- M-2 exit frame rejects only pending RPCs; snapshot survives. Test added.
- Skipped M-3/M-4/M-6. tsc clean; vitest 38 files / 815 tests pass.
