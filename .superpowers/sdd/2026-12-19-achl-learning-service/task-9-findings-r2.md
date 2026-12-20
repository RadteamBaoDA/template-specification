# Task 9 — fix round 2 findings (FIX_BASE abf0cad)

## Critical (promoted out-of-scope observation — RULING: security false-clean, cheap fix, enters loop)
C-1 Locale-dependent false `clean`. detect-secrets reads files with `open(filename)` in the locale encoding and silently returns no lines on UnicodeDecodeError (detect_secrets/core/scan.py:261-270). On a cp1252 host a UTF-8 file with Japanese text + an AWS key scans `clean`; with `-X utf8` it is `secret_blocked`. A container with a non-UTF-8 LANG reopens it. Fix (both):
  (a) scan.py guarantees UTF-8 mode: at startup, if `not sys.flags.utf8_mode`, re-exec itself with `-X utf8` (os.execv with sys.executable), preserving argv/env; and
  (b) fail closed: if a temp copy written for detect-secrets cannot be read back as lines (or detect-secrets reports zero lines scanned for non-empty text), return `scan_failed` code `DECODE_FAILED` — or equivalently write temp copies as UTF-8 and verify detect-secrets processes them; pick the approach that makes a silent skip impossible.
  Tests: UTF-8 file with Japanese text + planted AWS key → secret_blocked, run under the host's default locale (no -X utf8 passed by the test); same for Vietnamese and a .py file. A test that forces a non-UTF-8 env (PYTHONUTF8=0, PYTHONIOENCODING unset, LANG=C on POSIX) still yields secret_blocked.

## Report correction
R-1 task-9-report.md "Fix round 1" says a `name_scan_failed` keeps the content status; actually it yields `secret_blocked` (scan.py:152,175-177). Correct the report text (behaviour stays: fail-closed).
