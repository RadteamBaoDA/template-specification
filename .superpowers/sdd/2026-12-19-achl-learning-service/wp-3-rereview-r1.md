# WP-3 re-review, fix round 1 — 2179cda..bf81111 (branch achl/wp3)

Reviewer: analyst (read-only). Scope: F-1..F-7 from wp-3-review.md, the controller's B37 Linux regression, and new breakage in the fix diff (`review-2179cda..bf81111.diff`). Suites were not re-run; the fixer reports checks 58/58, and on Linux docker cargo `--test business` 5/5 and `--lib tools::documents` 11/11.
Probes are in `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/wp3r/`:
- `probe.mjs`: legal cases end to end, plus `parseAttrs`/`jsScripts`/`hasExternalRef` extracted from the shipped file.
- `legal2.mjs` and `web2.mjs`: base 2179cda (`old/checks.mjs`, taken from `git show`) against head bf81111, run end to end through `runPublicChecks`.

## Verdicts

| Item | Verdict | Note |
|---|---|---|
| B37 regression | **Resolved** | The lookup is under `#[cfg(debug_assertions)]`, an attribute on the statement, so release builds do not compile it. `[profile.release]` only sets `strip`, and `Dockerfile.sandbox` builds `--release`. It is the only env-based exe lookup in `src/` (the other `CARGO_BIN_EXE_` uses are `env!` in `tests/`). The bin name equals the package name, and `env_clear` stays on the child. Nit (unverified): it relies on cargo exporting `CARGO_BIN_EXE_<name>` at test run time. That is true on current stable (Linux run 5/5). On an older cargo the test falls back to the harness exe and fails; nothing becomes unsafe. |
| F-1 | **Not resolved — new false fails** | Inline "Subject to Clause 5" no longer ends the clause (the original case passes). But a heading only counts when it starts the line (`^[ \t]*Clause`), so honest inputs whose heading has a prefix now fail with "cited clause not found", where base passed. The worst case is the **lab_legal house format** (`sample-code/app/achl/fixtures.ts:104`: `Page 3: Clause 7.1: Termination requires …`). The `lab_legal` template lists `legal.pinpoint_inputs` as a user check (`templates.json:15`), and an honest memo on that source fails at head while it passes at base (`legal2.mjs`). The same happens for `## Clause 3` (`.md` is a permitted source), `**Clause 3**`, `1. Clause 3`, `\fClause 3` (pdftotext page break) and `Clause\u00a03`. Still failing as before: a table of contents line `Clause 3 Indemnity` ahead of the body is the first match, and the loop stops at it. A hard-wrapped line that starts with `Clause 5, …` still cuts the clause (and becomes a false "Clause 5" section). |
| F-2 | Resolved for the listed vectors | input/track/frame, imagesrcset, unquoted srcset, image-set, `&#104;`, `&Tab;`, a literal tab and `\\` are all detected. The tokenizer change re-opens vectors base caught (N-1, N-3). Residual gaps are in N-4. |
| F-3 | Resolved | `data-background`/`data-poster`/`data-ping`, `new URL("https://…")` and prose `url(…)`/`import(…)`/`src="…"` all pass. |
| F-4 | Resolved for the reported case | `type` is read from the parsed `type` attribute only. Duplicate `type`: the first one wins, as in a browser. A bare `type` reads as `""`, which is JS (correct). The new quote-aware tag regex brings its own bypass (N-1). |
| F-5 | Resolved | Inlined scripts keep their other attributes. `type="module"` and `text/plain` survive; `"` is re-escaped as `&quot;` and raw values are kept as written. `type="text/plain" src=…` passes. The end of the tag is still found without regard to quotes (N-2). |
| F-6 | Resolved | Failure is checked first, and `unavailable` applies only to a non-failing run with `passed === null`. |
| F-7 | Resolved | `is_cancelled()` is checked before `spawn`. The test cancels mid-run from a thread at 200 ms and asserts under 2 s. If a stall makes the token fire before spawn, the result is still "Operation aborted". The second call checks that an already-cancelled token spawns no child. |

## New issues

| # | Sev | Where | Finding | Fix |
|---|---|---|---|---|
| N-1 | **Important** (fail-open regression) | `hasExternalRef` / `jsScripts` tag regex `((?:"[^"]*"\|'[^']*'\|[^>"'])*)>`; `parseAttrs` unquoted value `[^\s"'>]+` | The regex treats every quote as a string delimiter. Browsers do that only right after `=`, and an unquoted value may contain `'` or `"`. With an unbalanced quote the tag regex fails, or swallows the next tag, so the whole tag is never parsed. At head these pass `web.load`; base failed them (`web2.mjs`): `<img alt=it's src=https://x/a.png>`, `<img src=https://x/a.png title=it's>`, `<script data-x=it's>throw new Error()</script>` (the script is never run or scanned; `web.action` shares `jsScripts`). | Use a browser-parity attribute tokenizer: names `[^\s\/>=][^\s\/>=]*`, quotes only directly after `=`, unquoted values `[^\s>]*`. Fail closed when a `<[a-z]` start does not tokenize to a `>`. |
| N-2 | **Important** (fail-open regression) | `inlineLocalScripts` (`j = low.indexOf(">", i)`) vs the quote-aware `jsScripts` | The two now disagree on where the tag ends. Take `<script data-x="a>b" src="x.js"></script>`. `inlineLocalScripts` cuts the tag at the `>` inside the quotes, finds no `src` and does not inline. `jsScripts` sees a JS script with an empty body. The browser runs x.js, but x.js is never checked: a throwing x.js or one holding `import("https://…")` passes at head. Base failed it, by accident, through a SyntaxError on the mis-split body. | Find the tag end in `inlineLocalScripts` with the same tokenizer as N-1, so all three agree on the tag span. |
| N-3 | Minor (regression) | `hasExternalRef` | `<iframe srcdoc="<img src='https://x/a.png'>">` passes. Base caught it with its whole-document regex; now the value sits inside a matched tag and `srcdoc` is never scanned. The entity-encoded form (`&lt;img …`) was missed by both. | Run `hasExternalRef(decode(value))` on `srcdoc`, or fail on any `srcdoc`. |
| N-4 | Minor (residual, pre-existing) | `hasExternalRef`, `jsScripts`, meta refresh | These still pass, at base and at head: SVG `<feImage href="https://…">`; srcset split before entity decode (`a.png 1x&#44;https://x/b.png 2x`); CSS escapes (`url(\68ttps://…)`, `u\72l(https://…)`, `@\69mport`); entity-encoded `type` (`text/&#106;avascript` hides a script that runs, including its `import()`); `</script >` end tag (the script is hidden); `http-equiv="&#114;efresh"`. | Decode before splitting srcset and before reading `type`. Add `feimage` to the href tags. Accept `</script[\s/>]`. Either decode CSS escapes or list these in the `limitations` text. |

## Round verdict

**Needs fix.**
- F-1 is still open. Line anchoring breaks the template's own source format (`Page N: Clause x:`) and markdown or numbered headings. Suggested shape: try every `\bClause\s+<cited>` occurrence, wherever it sits. End each span at the next line whose prefix (`Page N:`, `#`, `*`, `1.`, `\f`, whitespace) is followed by `Clause\s+\S`. Pass if any span contains the quote. That also covers the TOC case.
- N-1 and N-2 are fail-open regressions in `web.load`/`web.action` that base caught.

B37 and F-3, F-5, F-6 and F-7 are clean.
