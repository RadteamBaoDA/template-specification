# WP-3 report (branch achl/wp3, base a8d831b)
Commits: 3718af0 (B30-B36, checks.mjs + test), 2179cda (B37-B38, documents.rs + business.rs).
All 9 items done; none skipped.
- B30 web.load scans srcset/poster/ping/background/formaction/xlink:href, <base|use|image href>, CSS url(), @import, import("..").
- B31 quote searched only between the cited `Clause <x>` and the next `Clause ` token (inline "see Clause 2" ends the section early — ponytail comment).
- B32 inputs read lazily, only when cited; unreadable cited input fails that citation.
- B33 shared jsScripts helper (web.load + web.action) skips non-JS typed scripts.
- B34 `(?:^|\s)src`.
- B35 __idle resumable; second drain inside first setImmediate.
- B36 exported countOwnPassed returns null when testcases lack file= -> verdict unavailable.
- B37 deviation: OnceLock override unreachable from integration tests (`mod documents` private, mod.rs off-limits). Instead debug-only: if current_exe is in target/<profile>/deps, use the sibling agent binary. set_var removed.
- B38 run_bounded takes &CancellationToken; kills child, "Operation aborted". Unit test added (unix-only).
Tests: node --test checks.test.mjs 54/54. Rust: see handback (worktree HEAD does not compile: adaptive.rs:189 E0063, pre-existing 3beae1f owner break; verified in a scratch copy with the main tree's src overlay, Windows only).

## Fix round 1 (bf81111)

- Regression root cause: under the Linux harness the test binary lives at `<target>/debug/build/<pkg>/<hash>/out/business-<hash>` (not `.../deps/`), so the "parent dir is deps" lookup never fired and `current_exe` (the harness) was re-exec'd. Fix: debug-only read of `CARGO_BIN_EXE_rust-lightweight-agent` (cargo exports it at run time), no env mutation, no layout assumption. Linux docker: `--test business` 5/5, `--lib tools::documents` 11/11.
- F-1 legal sections cut at line-anchored `Clause <x>` headings in raw text; F-3/F-2 `hasExternalRef` (attribute parser, entity/tab decode, `\\`, input/track/frame, imagesrcset, unquoted srcset, image-set; url()/import() only in style/style attr/JS code, `url(` case-sensitive in scripts); F-4 `jsScripts` uses `parseAttrs`; F-5 inlined scripts keep attributes; F-6 failure checked before unavailable; F-7 cancel checked before spawn, cancel test cancels mid-run via thread, bound < 2 s.
- `node --test checks.test.mjs`: 58/58.

## Fix round 2

Only `checks.mjs` / `checks.test.mjs`. Result: `node --test checks.test.mjs` 61/61 (58 old + 3 new table tests); reviewer `web2.mjs` / `legal2.mjs` all pass end to end.

- A (N-1, N-2, `</script >`): one `tokenizeHtml` (HTML5 tag/attr states, quote only right after `=`, raw-text elements end at `</name[\s/>]`, comments skipped, unterminated tag/quote/raw element throws = fail closed) now feeds `jsScripts`, `hasExternalRef` and `inlineLocalScripts` (same tag spans). Embedded in the children via `SCRIPT_BODIES_SRC`; `parseAttrs` removed.
- B: attribute values entity-decoded (`decodeEnt`); URL attrs (src, href, xlink:href, srcset/imagesrcset, poster, ping, background, formaction, form action, object data) with an undecodable `&name;` fail; srcset decoded before the comma split; script `type` decoded, undecodable => JS.
- C: `srcdoc` decoded and scanned recursively, depth > 3 fails.
- D: CSS escapes decoded for `<style>` and `style=""`; generic `src`/`href`/`xlink:href` on any element (feImage etc.); any `http-equiv=refresh` (decoded) fails.
- E (F-1): `clauseHeadings` (decorated whole-line headings, NBSP/FF/CR normalised, number must be followed by `. : ) * _` / whitespace / EOL, not `,`/`;`); exact number match; pass if any section with that number holds the quote.
- Limitations: `<a href>`/`<area href>` stay allowed (navigation, not a fetch); script-data double-escape (`<!--<script>`) not modelled; entity table is the common named set.

## Fix round 3

Scope: `checks.mjs`, `checks.test.mjs` only. Findings R2-1..R2-5 from `wp-3-rereview-r2.md`.

- R2-1: `tokenizeHtml` uses `[\t\n\f\r ]` everywhere; comments end at `-->`/`--!>` (`<!-->`, `<!--->` empty); `</`+non-letter is a bogus comment; `noscript`/`plaintext` raw; raw-text-named element in open svg/math with `<` or `&` in the body throws; script double-escape (`<!--` + `<script`) throws. Plus an independent linear `rawFetch` scan (raw and entity-decoded copy) run first in `hasExternalRef`.
- R2-2: heading decoration `#+(?!#)`; every snapshot-controlled regex audited. Replaced quadratic ones (`idRe`, `handlerRe`, meta-refresh regex, web.action `tagRe`, junit comment strip, CSS comment strip) with tokenizer/indexOf loops; CSS `url(`/`@import`/`image-set`/`import(` captures capped at 512 chars.
- R2-3: local `<script src>` is inlined whatever its body holds; `</script` escaped case-insensitively; added text/jscript, livescript, javascript1.0-1.5 (x-javascript/ecmascript were already matched); CSS comments stripped before `@import`/`url(` scan; entity-decoded `<svg><script>` and `<!--<script>` now throw. Residual: `importmap` / `speculationrules` not failed.
- R2-4: heading number must be followed by `.:)*_-–—`, end of line, or blanks then uppercase/digit/`(`/quote/dash.
- R2-5: `<link rel>` of canonical/alternate/author/license/help/next/prev/search/bookmark and svg `<a xlink:href>` allowed (tokenizer and raw scan agree; `alternate stylesheet`, icon, manifest, preload... still fail).

Behaviour changes accepted: the raw scan is deliberately conservative, so `src="https://…"` written as prose in a text node, or an external `<img>` inside a comment, or inside `<noscript>`, now fails web.load (tests updated). Existing test `Clause 1 xxx` fixture changed to `Clause 1: xxx` (lowercase continuation is no longer a heading).
Tests: 66/66 (5 new, incl. timing: 100k-element hostile markup shapes < 4 s each; 10 000 `#` and 10 other adversarial heading lines < 1 s).

## Fix round 4 (4eb28e1)

Scope: `checks.mjs`, `checks.test.mjs` only. Findings R3-1..R3-6 (`wp-3-rereview-r3.md`) plus the two automated MEDIUMs.

- R3-1 + MEDIUMs: the `foreign` counter is replaced by a stack of open foreign elements (stricter than the ruled separate svg/math counters: an end tag pops down to the nearest open element of its name, as the browser's foreign end-tag loop does). `<![CDATA[` runs to `]]>` inside foreign content. STICKY foreign mode (until end of document) on: an end tag with no open foreign element of that name (`</math>` in svg, `</svg>` in math); a start tag directly inside an HTML integration point (svg foreignObject/desc/title, math mi/mo/mn/ms/mtext/annotation-xml); an HTML breakout start tag (spec list, `font` with color/face/size, plus `plaintext`). While stack or sticky, a raw-text-named body with `<` or `&` throws. `<plaintext>` ends the document only if no svg/math start tag was seen, else throws. A CDATA whose CDATA and bogus-comment readings end at different `>` throws once svg/math was seen.
  - Deviation from the ruling: an integration point by itself is NOT ambiguous; only a start tag directly inside it is. Text-only `<title>`, `<desc>`, `<mi>x</mi>`, `<mo>&lt;</mo>` are followed exactly, which is what keeps the honest svg-icon and MathML-formula pages passing (the ruling's own honest set requires both).
- R3-4: self-closing flag only from a `/` consumed by the ws/`/` skip right before `>`; `<svg/>`/`<math/>` is not pushed. `<svg a=b/>` and `<svg / >` stay open (Chrome agrees).
- Raw scans (`rawFetch`, raw + decoded copy): any `http-equiv … refresh`; whole-document `import(` + quote + external scheme or `//`; fetch-attribute value prefix captured in a lookahead (no consumption, so a following attribute is still scanned) and cleaned of tab/LF/CR and leading C0/space before the scheme test (`h&#9;ttps`, `&#1;https`). R3-2: `[ws]*=[ws]*(?:["'][ws]*)?`.
- R3-3: `clauseHeadings` cached per input file, normalised bodies per file+clause.
- R3-5/R3-6: unchanged; `ponytail:` comments in `rawFetch` and `checkLegalPinpointInputs`.

Behaviour changes accepted: prose `import("https://…")` and prose `http-equiv=refresh` now fail web.load (existing prose test changed to `import(x)`); `<svg><foreignObject><div>…` or any HTML child of desc/mi/… followed by a script with `<`/`&` fails (sticky).
Tests: 69/69 (3 new: 15 R3-1/MEDIUM fail cases, 8 honest pass cases + web.action `<svg/>`, timing). Timings: src=/src="/link href= + 200k blanks < 1 s each (whole check ~40-70 ms); legal 1.75 MB × 3000 citations 24 ms end to end (was 35 s). Reviewer probes `wp3r3` re-run against HEAD (copy in `scratchpad/wp3r4`): all `ok`; only expected `??` and the known R3-6 `Clause 3 (as amended)` residue differ.

## Fix round 5

- R4-1: `tokenizeHtml` caches the next `]]>` (`cd`), CDATA openers are linear; both 2 MB review inputs take ~100 ms through web.load.
- R4-2: foreign raw-text `[<&]` throw only for script/style; other raw-text names throw on `<` only (svg `<title>` with `&amp;`/`&#x27;` passes).
- R4-3 (cheap closers): `data:` in script src, svg script href/xlink:href, object data, embed/iframe/frame src fails; NUL/ESC/UTF-16-BOM (U+FFFD pair) in the entry or an inlined local script fails; `<meta charset>` (or content charset) other than utf-8/us-ascii fails. Remaining R4-3 items (SMIL, svg presentation url(), local iframe/CSS @import recursion) left as a `ponytail:` residual comment.
- Tests: 70/70 pass.
