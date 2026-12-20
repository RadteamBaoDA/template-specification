# WP-3 re-review, fix round 4 — a0cb922..4eb28e1 (branch achl/wp3)

Reviewer: analyst (read-only). Scope: R3-1..R3-6 from `wp-3-rereview-r3.md` and the two automated MEDIUMs (see `achl-wp3/progress.md` line 1), implemented per the r4 ruling and the accepted deviation, plus new breakage in `review-a0cb922..4eb28e1.diff`. I did not re-run the suite; the fixer reports 69/69.

Probes are in `C:/Users/doana/AppData/Local/Temp/claude/s/797367497842/scratchpad/wp3r4rr/`, and all run against HEAD:
- `p1.mjs`: candidate bypasses and honest pages.
- `p2.mjs`, `p3.mjs`, `p7.mjs`: fetch vectors that already existed before this round.
- `p4.mjs`, `p5.mjs`: CDATA timing.
- `p6.mjs`: R3-2 and R3-3 timing.
- `p8.mjs`: the raw-scan window.
- `p9.mjs`: the automated MEDIUM vectors.

The reviewer probes from r3 (`../wp3r4/web.mjs`) were re-run; their results match the fixer's claims.

Browser ground truth is Chrome 159, through chrome-devtools: srcdoc iframes, a data: navigation, and the network log.

## Verdicts

| Item | Verdict | Note |
|---|---|---|
| R3-1 | **Resolved** | All the N1–N3 shapes fail: the svg `</math>` and math `</svg>` mismatches, the style holding a script, img (`h&#9;ttps` and `&#1;https`) or meta refresh, CDATA hiding `</svg>`, and a `</svg>` inside foreignObject. The foreignObject case with an svg-script entity fails too. The stack follows Chrome's foreign end-tag loop. Self-closing is detected exactly (`<g a=b/>` stays open; `<g a="b"/>`, `<g a/>` and `<g //>` close). The breakout list matches the spec, and a missing entry would fail closed. **The accepted deviation (a text-only integration point is followed exactly) is sound.** Character tokens in desc/title/mi… can only add HTML elements by reconstructing active formatting elements. At the `<svg>` start every entry after the last marker is already re-opened. Removing an entry or a marker inside svg needs an end tag that is not on the foreign stack, and that tag sets sticky mode. |
| MEDIUM-1 (plaintext in svg/math) | **Resolved** | `<svg><plaintext>`, `<math><plaintext></math><script>` and `<svg></svg><plaintext>` all fail. A plain HTML `<plaintext><script>` passes, which is correct: Chrome shows the script as text. |
| MEDIUM-2 (unmatched end pops) | **Resolved** | `<svg></g><style><script>` fails. A stack plus sticky mode replaces the counter. |
| R3-2 | **Resolved** | `src=`, `src="`, `<link href=` and `srcset=` each followed by 200k blanks or tabs take 43–60 ms end to end. The `http-equiv=` and `import(` runs (30k × 50 blanks) take about 60 ms. |
| R3-3 | **Resolved** | A 1.76 MB input with 3000 citations takes 46 ms (it was 35 s). The cache keys (`rel` for headings, `rel\0num` for bodies) keep the old semantics. |
| R3-4 | **Resolved** | `<svg/>` or `<math/>` followed by a script with `<` or `&&` passes web.load and web.action. |
| R3-5 / R3-6 | Unchanged, documented as the ruling allows | The `ponytail:` comments are in place. Each listed behaviour was reproduced (see Residuals). |

## Honest-page sweep, class (b)

These pass:
- A heroicons/Tailwind `<svg … />` icon followed by a script with `<`/`&&`.
- Bootstrap navbar markup: an svg `<use xlink:href>`, a `<form action="/search">` and `<picture><source srcset>`.
- KaTeX MathML (`<semantics>`, `<mo>&lt;</mo>`, `<annotation>`), followed by a script with `<`/`&&`.
- svg `<title>` inside `<g>`, and `<text>`/`<tspan>`.
- A Font Awesome svg holding a `<!-- … https://fontawesome.com … -->` comment.
- `<math><mtext>`/`<mspace/>`.
- svg `<desc>` text followed by a script.

Only R4-2 and R4-5 below fail.

## New issues

| # | Sev | Class | Where | Finding | Fix |
|---|---|---|---|---|---|
| R4-1 | **Important** (new in r4) | **c** | `tokenizeHtml`, the new `<![CDATA[` branch | `html.indexOf("]]>", i + 9)` rescans the rest of the document at every CDATA opener. When no svg/math has been seen and the two readings disagree, the loop continues at the next `>`, so N openers cost O(N·n). The tokenizer runs **in the parent process with no timeout** (web.load → `inlineLocalScripts`). Timings: 390 KB of `<![CDATA[]]a>` takes 3.0 s in the tokenizer alone. 2 MB of `<![CDATA[]]a>` (×160k) takes **94 s** for web.load. 2 MB of `<![CDATA[` + 20×`]` + `a>` (×66k) takes **100 s**. The verdict is "fail", but the check, and with it the whole run, goes well past the 30 s budget, the same outcome as R2-2. Before r4, CDATA went through the linear bogus-comment branch. | Cache the `]]>` position: `let cd = -2;` … `if (cd !== -1 && cd < i + 9) cd = html.indexOf("]]>", i + 9); const k = cd;`. It is verified linear at 390 KB (2 ms) and gives identical tokens on six mixed CDATA and foreign samples (`p5.mjs`). |
| R4-2 | Minor | b (uncommon) | `tokenizeHtml`, throw rule `[<&]` | An svg `<title>` holding any character reference throws, for example `<title>Terms &amp; Conditions</title>` or the React-SSR `<title>What&#x27;s new</title>`. web.load and web.action then fail with "could not be tokenized". Chrome shows the decoded text. This has been there since r2, but svg `<title>` is in the named honest set. Only script and style can hide fetch or code behind an entity. In title, textarea, xmp, iframe, noembed, noframes and noscript inside foreign content, an `&` only produces text. | Use `/[<&]/` for script/style and `/</` for the other raw-text names. |
| R4-3 | Residual (outside the diff; browser-verified) | **a** | web.load scope | Each of these passes web.load, but Chrome fetches an external resource or runs a throwing script: **(i)** `<script src="data:text/javascript,throw new Error(1)">` (also base64). `inlineLocalScripts` skips any scheme, and `hasExternalRef` treats `data:` as local. **(ii)** svg `<script href="data:…">` or `href="a.js"`: the `href` is neither inlined nor run. **(iii)** `<object data="data:text/html,<img src=https://…>">` and a local `<iframe src="inner.html">`: sub-documents are not scanned. **(iv)** SMIL `<image><set attributeName="href" to="https://…">` and `<animate values=…>`. **(v)** svg presentation attributes `mask`, `filter`, `fill`, `clip-path`, `marker-end` and `cursor` set to `url(https://…)`. **(vi)** a local `<link rel=stylesheet href=s.css>` whose CSS contains `@import url(https://…)`: CSS files are not scanned. **(vii)** Encoding. A UTF-16LE file with a BOM is decoded by Chrome as UTF-16 and runs the script; the check reads the file as UTF-8 and sees only `<p>` and NULs. `<meta charset="iso-2022-jp">` plus `ESC$B<!--ESC(B<script>` runs in Chrome, while the tokenizer sees a comment. This works when the page is served without an HTTP charset; the BOM case works in every case except srcdoc. **Bound:** the shim has a design ceiling ("not a full headless browser render"). `try{fetch("https://…")}catch{}` and `if(window.chrome)throw 1` already pass, so these are no worse than what is accepted. | This is the owner's call. The cheapest closers, about one line each: fail a `data:` value in `script src` or `href` and in `object data`/`embed src`/`iframe src` when it is not an image or font. Fail a file whose raw bytes hold NUL, ESC or a UTF-16 BOM. (iii)–(vi) widen the attribute/CSS scan (`to`/`values`/`from`/`by` and presentation attributes into `css()`, linked local CSS through the CSS scan) or stay as documented limits. |
| R4-4 | Nit | residual | `rawFetch` 64-char window | Padding the value prefix past 64 characters hides the scheme from the raw backstop. Examples: 70 C0 characters before `https:`, or 70 `&#9;` inside `h…ttps`. The tokenizer path (`hasExternalRef` `ext`) still catches both, so this only weakens the defence in depth. | Optional. Strip `[\t\n\r]` and leading C0 inside a larger window (for example 256), or document the limit. |
| R4-5 | Nit | b (malformed) | `tokenizeHtml` raw-text names in foreign content | `<svg><title>x</svg>` (title never closed) and `<svg><title/>` throw "unterminated raw text element" when no later `</title` exists. Chrome parses both fine. With a later `</title`, the skipped span holds `<` and throws anyway. Both shapes are fail-closed. | None needed. Optionally, in foreign content, treat a self-closing raw-text-named tag as having no body. |
| — | Not an issue in Chrome | — | `<select><title>`/`<style>` | Under the old "in select" parsing, the raw-text start tag is ignored and the hidden `<script>` runs. Chrome 159 parses customizable select, keeps title/style raw, and runs no script. Other engines are unverified. | — |

## Implementer's residuals: are they truthful?

All of them are confirmed. Ranked by how likely an honest page hits them:
1. `let/const src = "https://…"` in JS, and prose `src=https://` (the r3 accepted class). This is the most likely to hit, but such a page usually fetches that URL anyway.
2. `<svg><foreignObject><div>` (draw.io-style inline exports), or any HTML child of desc/mi/…, followed by a script or style with `<`/`&`. Sticky fails it.
3. R3-5(c): a `/data=https://` path segment inside an `<a href>`.
4. R3-5(a): CSS nesting `&` in an svg `<style>`. The same rule fails Inkscape-style `<style><![CDATA[…]]>` inside an inline svg.
5. Prose `import("https://…")` or `http-equiv=refresh`. A real `<meta http-equiv=refresh content=60>` already failed before this round.
6. R3-5(b): a script holding both a `"<!--"` string and a `"<script>"` string.
7. R3-6: legal heading residue such as `Clause 3 (as amended)`. This is inherent to the ruling.
8. R3-5(d), `rel=next`/`prev` prefetch: unverified.
9. importmap and speculationrules: not failed.

The report leaves out R4-1, R4-2, R4-4 and R4-5.

## Round verdict

**Needs fix: R4-1 only.** It is a one-line cache of the `]]>` index and introduces no new behaviour. R4-2 is a one-line honest-page fix and is worth shipping in the same edit. R4-3 does not block this round; it is pre-existing and bounded by the shim's accepted ceiling. It goes to the owner as a scope ruling. Everything else from r3 and the MEDIUMs is clean.
