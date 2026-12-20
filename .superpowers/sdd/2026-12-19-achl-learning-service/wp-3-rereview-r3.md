# WP-3 re-review, fix round 3 — a4b6d22..a0cb922 (branch achl/wp3)

Reviewer: analyst (read-only). Scope: R2-1..R2-5 from `wp-3-rereview-r2.md`, implemented per "Ruling WP-3 r3" (including the raw fetch-attribute scan), plus new breakage in `review-a4b6d22..a0cb922.diff`. I did not re-run the suite; the fixer reports 66/66.

Probes are in `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/wp3r3/`. All of them run against HEAD `checks.mjs`.
- `c.mjs` is a fresh copy of HEAD that exports the internals.
- `e2e.mjs` drives `runPublicChecks`.
- `web.mjs` runs the end-to-end web.load cases: the R2 regressions, the new bypasses and the honest pages.
- `misc.mjs` covers R2-3, R2-5 and the web.action false fail.
- `legal.mjs` covers the lab_legal shapes, heading edges and `#` timing.
- `redos.mjs` times `rawFetch`.
- `fuzz.mjs` runs inputs of 200 KB or more against web.load, web.action and legal.pinpoint_inputs, with timings.

Browser ground truth comes from Chrome (iframe srcdoc, scripting on) through chrome-devtools `evaluate_script`. The results are quoted under R3-1.

## Verdicts

| Item | Verdict | Note |
|---|---|---|
| R2-1 | **Partly resolved.** The original vectors are fixed; the new foreign-content guard is bypassable (R3-1). | All ten original hides now fail, including the versions that use `h&#9;ttps:`. The fixes: abrupt comments, `--!>`, `</ ` bogus comments, noscript, svg style/title/script, `\v`/NBSP names, and `</script\u00a0>`. The new `foreign` counter is wrong in the direction that matters (R3-1). |
| R2-2 | **Resolved** | 300 000 `#` take 0.9 ms. Odd `*` runs, `(a)(` runs, `Page ` runs, `Clause 1(a)(a)…`, trailing blanks and 22k `Clause 3:` lines each take ≤ 4 ms end to end. The audit is incomplete: the new `rawFetch` regex is quadratic (R3-2). |
| R2-3 | **Resolved** | (a) The svg script entity case throws. (b) The double escape throws. (c) jscript, livescript and javascript1.x all fail. (d) `@import/**/` fails. (e) src plus body is inlined and checked. (f) The `</SCRIPT>` escape is case-insensitive. A type with parameters (`text/javascript; charset=utf-8`) is not run in Chrome, and the tokenizer agrees. Residual, as disclosed: importmap and speculationrules. |
| R2-4 | **Resolved** | `Clause 3 shall …` in a body no longer takes over clause 3, and it no longer cuts clause 5. The lab_legal shapes all pass: `Page n: Clause X.Y: …` (plain and header variants), and `clause: "Clause 4.2"`. A wrong quote fails. Residual edges are in R3-6. |
| R2-5 | **Resolved** | Canonical/alternate `<link>` and svg `<a xlink:href>` pass. `alternate stylesheet`, icon, manifest and a `<link>` without rel still fail. |

## Honest-page false-fail sweep (beyond the accepted trade-offs)

These pass: `<picture><source srcset="img/a.webp 1x, …">`, `<form action="/submit">` with `formaction="/alt"`, `<img src="img/a.png">` and `<video poster="p.jpg" src="v.mp4">`. A plain svg `<style>`, a closed svg icon or MathML formula followed by a script with `<`, and an svg `<desc>` holding `&amp;` all pass. So do an old-style `<script><!-- … //--></script>`, `href` before `rel=canonical`, `?src=https://` inside an `<a href>`, `el.src = "https://…"`, `{ src: "https://…" }`, JSON-LD with `image`/`potentialAction`, an input `placeholder`/`value` URL, mailto/tel links, a local `<use href>`, and a `<textarea>` holding `src="https://…"`. The false fails beyond the accepted list are R3-4 and R3-5.

Performance on honest pages is fine: a 1.8 MB page takes 257 ms in web.load and 130 ms in web.action.

## New issues

| # | Sev | Where | Finding | Fix |
|---|---|---|---|---|
| R3-1 | **Important** (fail-open; browser-verified) | `tokenizeHtml`, the `foreign` counter | Any `</svg>` or `</math>` lowers the counter, and the tokenizer has no notion of CDATA or of HTML integration points. So the tokenizer leaves foreign mode while Chrome stays inside the `<svg>`. The `<style>` that follows is then skipped as raw text, but in Chrome it is an svg `<style>`, and its `<script>` runs or its `<img>`/`<meta>` breaks out. Each case below **passes web.load**, while Chrome runs the script or creates the HTML element (recorded in `web.mjs` N1–N3). (1) `<svg></math><style><script>import("https://…")</script></style></svg>` runs the import. The same shape with `throw` runs too, so the load-error check also passes falsely. (2) `<svg></math><style><img src="h&#9;ttps://evil/x.png"></style>` creates an HTML img; Chrome resolves `src` to `https://evil/x.png`. `&#1;https:` does the same. (3) `<svg></math><style><meta http-equiv=refresh content="0;url=https://…">` creates an HTML meta. (4) `<math></svg><style><img src="h&#9;ttps://…">` creates an HTML img. (5) CDATA: `<svg><![CDATA[ > </svg> ]]><style><script>…` runs. The tokenizer ends `<![CDATA[` at the first `>`, sees `</svg>`, and drops to 0. (6) `<svg><foreignObject><div></svg></div></foreignObject><style><script>…` runs. Chrome ignores a `</svg>` while an HTML `div` is open. The same shape with a `<script>/* &#42;/ import(&quot;…&quot;) /* */</script>` after it runs the import: this is R2-3(a) reopened. The raw scan does not catch any of these, because Chrome strips the tab/LF/C0 in the URL and the scan does not cover script code or `meta refresh`. The parent's old raw meta-refresh regex was removed in this round. | Track svg and math separately, and lower a count only on its own matching close. While in foreign content, skip `<![CDATA[` to `]]>`. Make foreign mode sticky to the end of the document (fail closed) after any of: a close that does not match the innermost foreign root; a start tag inside `foreignObject`/`desc`/`annotation-xml`/`mi`/`mo`/`mn`/`ms`/`mtext`; or an HTML breakout start tag inside svg/math. Add N1–N3 as tests. Optional hardening: in the decoded copy that the raw scan reads, drop `[\t\n\r]` and leading C0 before the scheme test. |
| R3-2 | Minor (time-boxed, fails closed) | `rawFetch` regex `[ws]*=[ws]*["']?[ws]*(…)` | Two adjacent `[ws]*` with an optional quote between them make the match quadratic. One `src=` followed by 20k blanks takes 110 ms, and 50k blanks take 693 ms. At 214 KB (`src=`, `srcset=` followed by tabs, or `<link href=` followed by blanks) the web.load child hits its 2.5 s timeout and the result is fail ("runner failed or timed out"). This contradicts the round's claim that every regex is linear. Honest input never carries that much whitespace, and web.action does not call it. | `[ws]*=[ws]*(?:["'][ws]*)?(…)` |
| R3-3 | Minor (pre-existing; in-process, no timeout) | `checkLegalPinpointInputs` | `clauseHeadings(text)` and `wsNorm(body)` are recomputed for every citation. With a 1.8 MB input and 3000 citations, the parent takes **35.4 s**. A 2 MB memo allows about 25k citations, which would take minutes. That exceeds the 30 s budget of the deploy runner, so the whole run becomes `unavailable`. Only adversarial input triggers it. | Compute the headings once per input file, and the bodies once per (file, clause): cache them next to `texts`. |
| R3-4 | Minor (honest false fail; browser-verified) | `tokenizeHtml`, the `foreign` counter | A self-closing `<svg …/>` or `<math/>` raises the counter and never lowers it. Chrome closes it at once (Chrome's `<style>` after `<svg/>` is in the xhtml namespace, and the script after it runs). Every later `<script>` or inlined `x.js` whose body holds `<` or `&` (for loops, `&&`) then throws. **web.load and web.action both fail** ("page markup could not be tokenized"). | Do not raise the counter when the start tag is self-closing. The flag must come from a `/` consumed by the ws/`/` skip just before `>`, not from an unquoted value that ends in `/` (`<svg a=b/>` is not self-closing). |
| R3-5 | Nit (honest false fail, rare) | throw rules, raw scan | (a) svg `<style>` with a CSS-nesting `&` (`&:hover`) fails. This is the R2-1 fail-closed design and is acceptable. (b) A script holding both a `"<!--"` string and a `"<script>"` string fails, as the conservative double-escape rule intends. (c) `/` is a prefix char in the raw scan, so an `<a href="https://x/q/data=https://y">` path segment fails. (d) Unverified: Firefox may prefetch `<link rel=next>`, which is listed as inert. | (a) and (b) are acceptable; document them. (c) is optional: require the `/` prefix to follow a tag-name or quote context. (d) Optional: drop `next`/`prev` from `relIsInert`. |
| R3-6 | Nit (legal heuristic residue) | `clauseHeadings` | Wrapped body lines that start `Clause 3 (as amended) …`, `Clause 3. The …`, `Clause 3 - which …`, `Clause 3 "Fees" and …`, `Clause 3 2024 …` or `Clause 3 The Supplier …` still become headings and cut the enclosing clause. This is inherent to the ruling (punct, digit, quote or capital means heading). A heading word more than 64 blanks away is not checked. `Clause 3 termination` (lowercase title) and `Clause 3 [Fees]` are not recognised as headings, so they fail with "cited clause not found". | None required, beyond optionally adding `[` to the allowed next chars. |

Not an issue:
- The tokenizer's comment, bogus-comment, attribute and duplicate-attribute states match the spec on every probe, including `--!-->`, `<img =src=…>` and a duplicate `type`/`src` (first one wins).
- The web.action id list now comes from the tokenizer. It no longer matches `data-id=` as `id`, which fixes an old bug.
- The handlers and ids in web.load come from the tokenizer, and the timings stay linear: 50k handlers take 58 ms and 14k ids take 85 ms.
- The 214 KB shapes all take ≤ 100 ms, apart from R3-2: `<svg>`×, `<title>`×, `<!---`×, `--!` inside a comment, `</ `×, `url(`/`image-set(`/`import(` plus blanks, `getElementById("`×, `<!--` inside a script, and nested srcdoc.

## Round verdict

**Needs fix.**
- R3-1: the foreign-content guard added for R2-1 can be desynchronised in four browser-verified ways. Each one lets an external fetch, a script run or a refresh through, and it reopens R2-3(a).
- R3-4: `<svg/>` before any script with `<` or `&&` false-fails both web checks.
- R3-2 and R3-3 are one-liners in the same files and should ship in the same round.

R2-2, R2-3, R2-4 and R2-5 are clean.
