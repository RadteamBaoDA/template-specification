# Fix wave Y8b — two follow-ups to Y8

Context: fix-wave-y8-report.md (same folder). Same files you may change as Y8, and the same ban on functional files (wave X5 is editing them now).
Tests go in tests/backend/understanding/test_und_fixwave_y8.py (append).

1. Verb-family call rule (Y8 item 2b) false fire: key_flows "authorize_account_erasure ... checks the durable operation scope" was correct and got removed. A function can check or reconcile inline, without a callee.
   New condition: the rule fires only when ALL of these hold:
   - no callee of X (one hop) matches the verb stem or the object's head noun, and
   - X's own body text contains neither the verb stem (`check`, `valid`, `reconcil`) nor the object's head noun (e.g. `scope`).
   Add the authorize_account_erasure shape as a must-not-fire test. Keep the tasks:43 / key_flows:202 "reconciles goal links" case firing (create_task_in_uow has no reconcil* token and no goal-link token in its body; check this against the source at C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS before you rely on it — if the body does contain such a token, report it and leave that case unfixed).
2. Empty outline heading: when removals empty a section whose H2 is part of the page outline (e.g. "## Build and Deployment" on the configuration page), keep the H2 and put this fixed line under it: "Not covered by the indexed sources." Do not drop outline headings.

Replay on slice7 `pre_check_pages` again and give removals before/after and every non-meta fire with its audit class (W/C).
Gates: the full suite is green, and the v1 diff is empty.
