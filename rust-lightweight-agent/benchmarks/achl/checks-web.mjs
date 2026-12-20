// Web checks (web.load / web.action): HTML tokenizer, external-reference scanners and the two vm-isolated runners.
// Moved out of checks.mjs unchanged. checks.mjs and this file are shipped together (Dockerfile.checker, run-checks.mjs digest).
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { MAX_FILE_BYTES, isolatedSubprocessEnv, normalizePosixRel, readBoundedUtf8, safeResolve } from "./checks.mjs";

// Runs INSIDE the vm context (its source is passed to the child as a string). Everything the page can reach is
// created here, in the context's own realm, so no outer-realm object (and no outer Function/process) is reachable.
// Only primitives (strings/numbers) cross the boundary. Element text and listeners live in private closure arrays
// (no Map/JSON/prototype methods are used after page code starts), intrinsics are captured first, the element
// accessors are non-configurable, and the prototypes the page could poison are frozen before any page script runs.
function webShim(list, wide) {
  const S = String;
  const defProp = Object.defineProperty;
  const freeze = Object.freeze;
  const ids = [];
  const texts = [];
  const handlers = [];
  const els = [];
  const n = list.length;
  for (let i = 0; i < n; i++) {
    ids[i] = S(list[i].id);
    texts[i] = S(list[i].text);
    handlers[i] = [];
  }
  const find = (id) => {
    for (let i = 0; i < n; i++) if (ids[i] === id) return i;
    return -1;
  };
  // wide (web.load only): inert DOM surface so honest pages do not fail on missing APIs. All of it is no-op or
  // closure-held; nothing here reaches outside the context and nothing is read back into the verdict.
  const def = (k, v) => defProp(globalThis, k, { value: v });
  const noop = () => {};
  const nul = () => null;
  const none = () => [];
  const PROPS = ["onclick", "onchange", "oninput", "onsubmit", "onkeydown", "onkeyup", "onload", "onerror", "innerHTML", "innerText", "className", "value", "hidden", "disabled", "checked", "src", "href", "title", "type", "name", "placeholder"];
  const mk = (i, idv, isRoot) => {
    const el = {};
    defProp(el, "id", { value: idv, enumerable: true });
    defProp(el, "textContent", {
      get: () => texts[i],
      set: (v) => {
        texts[i] = S(v);
      },
      enumerable: true,
    });
    defProp(el, "addEventListener", {
      value: (type, fn) => {
        if (type === "click" && typeof fn === "function") handlers[i][handlers[i].length] = fn;
      },
    });
    if (wide) {
      for (let p = 0; p < PROPS.length; p++) {
        let v = "";
        defProp(el, PROPS[p], { get: () => v, set: (x) => { v = x; }, enumerable: true });
      }
      const cl = freeze({ add: noop, remove: noop, toggle: () => false, contains: () => false, replace: () => false });
      defProp(el, "classList", { value: cl });
      defProp(el, "style", { value: { setProperty: noop, removeProperty: noop, getPropertyValue: () => "" } });
      defProp(el, "dataset", { value: {} });
      defProp(el, "children", { value: freeze([]) });
      defProp(el, "parentNode", { value: null });
      defProp(el, "parentElement", isRoot ? { value: null } : { get: () => root() }); // one shared root, so a walk up ends
      for (const k of ["setAttribute", "removeAttribute", "removeEventListener", "click", "focus", "blur", "remove", "append", "prepend", "replaceChildren", "scrollIntoView"]) defProp(el, k, { value: noop });
      for (const k of ["appendChild", "removeChild"]) defProp(el, k, { value: (c) => c });
      defProp(el, "insertBefore", { value: (c) => c });
      defProp(el, "getAttribute", { value: nul });
      defProp(el, "closest", { value: nul });
      defProp(el, "querySelector", { value: () => inert() });
      defProp(el, "querySelectorAll", { value: none });
      for (const k of ["getElementsByClassName", "getElementsByTagName", "getElementsByName"]) defProp(el, k, { value: none });
      defProp(el, "hasAttribute", { value: () => false });
      defProp(el, "contains", { value: () => false });
      defProp(el, "dispatchEvent", { value: () => false });
    }
    return freeze(el);
  };
  for (let i = 0; i < n; i++) els[i] = mk(i, ids[i]);
  const inert = (isRoot) => {
    const i = ids.length;
    ids[i] = "";
    texts[i] = "";
    handlers[i] = [];
    return mk(i, "", isRoot);
  };
  let rootEl;
  const root = () => (rootEl ??= inert(true));
  const ready = [];
  const onWin = (type, fn) => {
    if ((type === "DOMContentLoaded" || type === "load") && typeof fn === "function") ready[ready.length] = fn;
  };
  const docObj = {
    getElementById: (id) => { const i = find(S(id)); return i < 0 ? null : els[i]; },
    addEventListener: onWin,
  };
  if (wide) {
    docObj.removeEventListener = noop;
    docObj.querySelector = (sel) => {
      const t = S(sel);
      if (t.charAt(0) === "#") { const i = find(t.slice(1)); return i < 0 ? null : els[i]; }
      return inert();
    };
    docObj.querySelectorAll = none;
    for (const k of ["getElementsByClassName", "getElementsByTagName", "getElementsByName"]) docObj[k] = none;
    docObj.createElement = inert;
    docObj.createElementNS = inert;
    docObj.createTextNode = inert;
    docObj.createDocumentFragment = inert;
    docObj.body = inert();
    docObj.head = inert();
    docObj.documentElement = inert();
    docObj.readyState = "complete";
    let title = "";
    defProp(docObj, "title", { get: () => title, set: (x) => { title = x; }, enumerable: true });
    def("addEventListener", onWin);
    def("removeEventListener", noop);
    const store = () => freeze({ getItem: nul, setItem: noop, removeItem: noop, clear: noop, key: nul, length: 0 });
    def("localStorage", store());
    def("sessionStorage", store());
    def("alert", noop);
    def("confirm", () => false);
    def("getComputedStyle", () => ({}));
    def("matchMedia", () => freeze({ matches: false, addEventListener: noop, removeEventListener: noop }));
  }
  def("document", freeze(docObj));
  def("__ready", () => {
    for (let j = 0; j < ready.length; j++) ready[j]();
  });
  def("__click", (id) => {
    const i = find(id);
    const arr = handlers[i];
    const len = arr.length;
    for (let j = 0; j < len; j++) arr[j]();
  });
  def("__text", (id) => { const i = find(id); return i < 0 ? null : texts[i]; });
  def("__listeners", (id) => { const i = find(id); return i < 0 ? -1 : handlers[i].length; });
  for (const proto of [Object.prototype, Function.prototype, Array.prototype, String.prototype]) freeze(proto);
}

// Shared by the web child programs (embedded via toString, so they must stay self-contained function declarations).
// ONE HTML tokenizer for every consumer. It follows the HTML5 tag/attribute states: whitespace is ONLY [\t\n\f\r ]
// (never \s: NBSP or VT do not separate names); a name runs to whitespace, "/", ">" or "="; after "=" a value is quoted
// only when its first char is a quote, otherwise it runs to whitespace or ">". Comments end at "-->" or "--!>"
// ("<!-->" and "<!--->" are empty); "</" + non-letter is a bogus comment up to ">". Raw-text elements (incl. noscript,
// scripting on) end at "</name" + [ws/>]. A script body that opens a double-escape ("<!--" plus "<script") throws.
// Foreign content (svg/math): a stack of the open foreign elements is kept (a self-closing "<x/>" is not pushed; an end
// tag pops down to the nearest open element of its name, as the browser's foreign end-tag loop does). Inside it a
// raw-text-named element is NOT raw text in a browser, so one whose body holds "<" or "&" throws (fail closed), and
// "<![CDATA[" runs to "]]>". Anything the stack cannot follow exactly switches to STICKY foreign mode for the rest of the
// document (the throw rule then applies to every raw-text-named element): an end tag with no open foreign element of
// its name, a start tag directly inside an HTML integration point (svg foreignObject/desc/title, math mi/mo/mn/ms/mtext/
// annotation-xml; text-only content is followed exactly), or an HTML breakout start tag. "<![CDATA[" whose CDATA and
// bogus-comment readings end at different places throws once any svg/math was seen; "<plaintext>" ends the document only
// when no svg/math was ever seen, else throws. Returns tokens {name, close, attrs:[[lowercased name, raw value|null]],
// start, end, bodyEnd?}; a raw-text start tag has bodyEnd (body = html.slice(end, bodyEnd), the end tag is the next
// token). Throws on an unterminated tag. Linear time (each foreign element is pushed and popped at most once).
function tokenizeHtml(html) {
  const out = [];
  const n = html.length;
  const ws = /[\t\n\f\r ]/;
  const raw = /^(?:script|style|textarea|title|xmp|iframe|noembed|noframes|noscript)$/;
  const ip = /^(?:foreignobject|desc|title|mi|mo|mn|ms|mtext|annotation-xml)$/;
  const breakout = /^(?:b|big|blockquote|body|br|center|code|dd|div|dl|dt|em|embed|h[1-6]|head|hr|i|img|li|listing|menu|meta|nobr|ol|p|pre|ruby|s|small|span|strong|strike|sub|sup|table|tt|u|ul|var|plaintext)$/;
  const stack = []; // open foreign elements (lowercased names), root svg/math first
  let sticky = false; // the stack lost sync with the browser: treat the rest of the document as foreign
  let seen = false; // any svg/math start tag so far
  let cd = -2; // cached next "]]>" position (-2 = unknown, -1 = none): keeps CDATA openers linear
  let i = 0;
  for (;;) {
    i = html.indexOf("<", i);
    if (i < 0 || i + 1 >= n) return out;
    const c = html[i + 1];
    if (html.startsWith("<!--", i)) {
      if (html.startsWith("<!-->", i)) { i += 5; continue; }
      if (html.startsWith("<!--->", i)) { i += 6; continue; }
      const re = /--!?>/g;
      re.lastIndex = i + 4;
      const f = re.exec(html);
      if (!f) return out; // unterminated comment swallows the rest: nothing in it is markup
      i = f.index + f[0].length;
      continue;
    }
    if (html.startsWith("<![CDATA[", i)) {
      const e = html.indexOf(">", i);
      if (cd !== -1 && cd < i + 9) cd = html.indexOf("]]>", i + 9);
      const k = cd;
      if (e < 0 && k < 0) return out; // both readings swallow the rest
      if (k >= 0 && e === k + 2) { i = e + 1; continue; } // CDATA and bogus comment agree
      if (seen) throw new Error("ambiguous CDATA section");
      if (e < 0) return out;
      i = e + 1;
      continue;
    }
    if (c === "!" || c === "?" || (c === "/" && !/[a-zA-Z]/.test(html[i + 2] ?? ""))) {
      const e = html.indexOf(">", i);
      if (e < 0) return out;
      i = e + 1;
      continue;
    }
    const close = c === "/";
    let p = i + (close ? 2 : 1);
    if (!/[a-zA-Z]/.test(html[p] ?? "")) { i++; continue; }
    const start = i;
    let q = p;
    while (q < n && !ws.test(html[q]) && html[q] !== "/" && html[q] !== ">") q++;
    const name = html.slice(p, q).toLowerCase();
    const attrs = [];
    let selfClose = false;
    for (;;) {
      const s0 = q;
      while (q < n && (ws.test(html[q]) || html[q] === "/")) q++;
      if (q >= n) throw new Error("unterminated tag");
      if (html[q] === ">") { selfClose = q > s0 && html[q - 1] === "/"; break; }
      let a = q++;
      while (q < n && !ws.test(html[q]) && html[q] !== "/" && html[q] !== ">" && html[q] !== "=") q++;
      const an = html.slice(a, q).toLowerCase();
      let r = q;
      while (r < n && ws.test(html[r])) r++;
      let val = null;
      if (html[r] === "=") {
        r++;
        while (r < n && ws.test(html[r])) r++;
        if (r >= n) throw new Error("unterminated tag");
        if (html[r] === '"' || html[r] === "'") {
          const e = html.indexOf(html[r], r + 1);
          if (e < 0) throw new Error("unterminated attribute");
          val = html.slice(r + 1, e);
          q = e + 1;
        } else {
          let e = r;
          while (e < n && !ws.test(html[e]) && html[e] !== ">") e++;
          val = html.slice(r, e);
          q = e;
        }
      }
      attrs.push([an, val]);
    }
    const tok = { name, close, attrs, start, end: q + 1 };
    out.push(tok);
    i = q + 1;
    if (!close && (name === "svg" || name === "math")) seen = true;
    if (!sticky) {
      if (close) {
        if (stack.length) {
          const k = stack.lastIndexOf(name);
          if (k < 0) sticky = true;
          else stack.length = k;
        }
      } else if (stack.length) {
        if (ip.test(stack[stack.length - 1]) || breakout.test(name) || (name === "font" && attrs.some((a) => /^(?:color|face|size)$/.test(a[0])))) sticky = true;
        else if (!selfClose) stack.push(name);
      } else if ((name === "svg" || name === "math") && !selfClose) stack.push(name);
    }
    if (!close && name === "plaintext") {
      if (seen) throw new Error("plaintext after foreign content");
      return out; // the rest of the document is text
    }
    if (!close && raw.test(name)) {
      const m = new RegExp("</" + name + "(?=[\\t\\n\\f\\r />])", "gi");
      m.lastIndex = i;
      const f = m.exec(html);
      if (!f) throw new Error("unterminated raw text element");
      const body = html.slice(i, f.index);
      if ((sticky || stack.length > 0) && (name === "script" || name === "style" ? /[<&]/ : /</).test(body)) throw new Error("raw-text element in foreign content holds markup");
      if (name === "script" && body.includes("<!--") && /<script[\t\n\f\r />]/i.test(body)) throw new Error("script double escape");
      tok.bodyEnd = f.index;
      i = f.index;
    }
  }
}

// Numeric and the common named character references; unknown names are left as written.
function decodeEnt(v) {
  const named = { colon: ":", sol: "/", bsol: "\\", Tab: "\t", NewLine: "\n", amp: "&", quot: '"', apos: "'", lt: "<", gt: ">", comma: ",", period: ".", semi: ";", equals: "=", nbsp: "\u00a0" };
  return v.replace(/&#(x[0-9a-f]+|\d+);?|&([a-z][a-z0-9]*);/gi, (all, n, nm) => {
    if (nm) return nm in named ? named[nm] : all;
    const c = n[0] === "x" || n[0] === "X" ? parseInt(n.slice(1), 16) : parseInt(n, 10);
    return c > 0 && c <= 0x10ffff ? String.fromCodePoint(c) : all;
  });
}

// The bodies of <script> elements that are JavaScript (no type, a JS MIME or "module"); data blocks such as
// application/ld+json are not run. Only the `type` attribute itself decides; it is entity-decoded first and an
// undecodable one (still holding &name;) counts as JS, so it can never hide a script.
function jsScripts(html) {
  const out = [];
  for (const t of tokenizeHtml(html)) {
    if (t.name !== "script" || t.close) continue;
    const ta = t.attrs.find((a) => a[0] === "type");
    const type = ta && ta[1] !== null ? decodeEnt(ta[1]).trim() : "";
    if (type === "" || /&[a-z][a-z0-9]*;/i.test(type) || /^(?:module|(?:text|application)\/(?:x-)?(?:java|ecma)script|text\/javascript1\.[0-5]|text\/(?:jscript|livescript))$/i.test(type)) out.push(html.slice(t.end, t.bodyEnd));
  }
  return out;
}

// rel values whose <link href> is not fetched by a load (navigation hints / metadata). icon, stylesheet, preload,
// prefetch, preconnect, dns-prefetch, modulepreload and manifest are NOT here.
function relIsInert(rel) {
  const toks = rel.trim().toLowerCase().split(/[\t\n\f\r ]+/);
  return toks.every((t) => /^(?:canonical|alternate|author|license|help|next|prev|search|bookmark)$/.test(t)) && toks[0] !== "";
}

// Independent raw scans (no tokenizer, linear), used on the raw text AND its entity-decoded copy as defence in depth
// against any tokenizer/browser divergence: (1) a fetch attribute (src, srcset, ..., or href/xlink:href on
// link/base/use/image/feimage) whose value starts with an external scheme, "//" or backslashes once the ASCII tab/LF/CR
// and leading C0/space that URL parsing strips are removed; (2) any http-equiv refresh; (3) import( with a quoted
// external URL, anywhere in the document.
// ponytail (R3-5, accepted): "/" counts as an attribute-name boundary, so a path segment like ".../data=https://..."
// inside an <a href> fails; text mentioning http-equiv=refresh or import("https://...") fails too.
function rawFetch(s) {
  const ext = (v) => {
    v = v.replace(/[\t\n\r]/g, "").replace(/^[\u0000-\u0020]+/, "");
    const m = /^(?:([a-z][a-z0-9+.-]*):|[\\\/]{2})/i.exec(v);
    return !!m && !/^(?:data|blob|about|javascript)$/i.test(m[1] ?? "");
  };
  if (/http-equiv[\t\n\f\r ]*=[\t\n\f\r ]*(?:["'][\t\n\f\r ]*)?refresh/i.test(s)) return true;
  for (const m of s.matchAll(/\bimport\s*\(\s*["'`](?=([^"'`]{0,64}))/g)) if (ext(m[1])) return true;
  const re = /<(link|base|use|image|feimage)(?=[\t\n\f\r \/>])|(>)|(?:^|[\t\n\f\r "'\/])(src|srcset|imagesrcset|poster|data|background|action|formaction|ping|href|xlink:href)[\t\n\f\r ]*=[\t\n\f\r ]*(?:["'][\t\n\f\r ]*)?(?=([^"'>]{0,64}))/gi;
  let tag = null;
  let ts = 0;
  let hit = false;
  const fin = (end) => {
    if (!tag || !hit) return false;
    if (tag !== "link") return true;
    const m = /(?:^|[\t\n\f\r "'\/])rel[\t\n\f\r ]*=[\t\n\f\r ]*(?:"([^"]*)"|'([^']*)'|([^\t\n\f\r >]*))/i.exec(s.slice(ts, end));
    return !m || !relIsInert(m[1] ?? m[2] ?? m[3]);
  };
  for (const m of s.matchAll(re)) {
    if (m[1]) {
      if (fin(m.index)) return true;
      tag = m[1].toLowerCase();
      ts = m.index;
      hit = false;
    } else if (m[2]) {
      if (fin(m.index)) return true;
      tag = null;
      hit = false;
    } else {
      if (!ext(m[4])) continue;
      if (/^(?:href|xlink:href)$/i.test(m[3])) { if (tag) hit = true; } else return true;
    }
  }
  return fin(s.length);
}

// CSS helpers shared by hasExternalRef (child) and the parent-side local stylesheet scan.
function unesc(c) {
  return c.replace(/\\([0-9a-f]{1,6})[ \t\n\r\f]?|\\([\s\S])/gi, (all, h, ch) => {
    if (ch !== undefined) return ch;
    const cp = parseInt(h, 16);
    return cp > 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : "\ufffd";
  });
}
function noComments(c) {
  let o = "";
  let p = 0;
  for (;;) {
    const a = c.indexOf("/*", p);
    if (a < 0) return o + c.slice(p);
    const e = c.indexOf("*/", a + 2);
    o += c.slice(p, a);
    if (e < 0) return o; // unterminated comment runs to the end
    p = e + 2;
  }
}
// Parent-side CSS tokenizer (linear, one forward pass): comments, quoted strings (escapes) and identifiers (escapes decoded,
// so u\72l( is url( ) are recognised before any url(...) / @import target is cut out. Returns { urls, imports } with the
// escape-decoded targets (CSS has no entity decoding). Anything malformed (unterminated string/url, a quote, "(" or
// inner whitespace in an unquoted url, a non-data: target over 4096 chars) throws = fail closed.
function cssScan(c) {
  const urls = [];
  const imports = [];
  const n = c.length;
  const WS = /[\t\n\f\r ]/;
  const idc = /[a-z0-9_\u0080-\uffff-]/i;
  const bad = (m) => { throw new Error("css: " + m); };
  const str = (i) => { // i at the opening quote -> [raw content, index after the closing quote]
    const q = c[i];
    let j = i + 1;
    for (; j < n && c[j] !== q; j++) {
      if (c[j] === "\\") j++;
      else if (c[j] === "\n") bad("newline in string");
    }
    if (j >= n) bad("unterminated string");
    return [c.slice(i + 1, j), j + 1];
  };
  const ident = (i) => {
    let j = i;
    while (j < n) {
      if (c[j] === "\\") { j++; let h = 0; while (h < 6 && /[0-9a-f]/i.test(c[j] ?? "")) { j++; h++; } if (h === 0) j++; else if (WS.test(c[j] ?? "x")) j++; }
      else if (idc.test(c[j])) j++;
      else break;
    }
    return j;
  };
  const target = (v, imp) => {
    if (v.length > 4096 && !/^\s*data:/i.test(v)) bad("target too long");
    (imp ? imports : urls).push(unesc(v));
  };
  let imp = false;
  let want = false; // the next string / url() is the @import target
  let i = 0;
  while (i < n) {
    const ch = c[i];
    if (ch === "/" && c[i + 1] === "*") { const e = c.indexOf("*/", i + 2); if (e < 0) break; i = e + 2; continue; }
    if (ch === '"' || ch === "'") { const [v, e] = str(i); if (want) { target(v, true); want = false; } i = e; continue; }
    if (ch === ";" || ch === "{") { imp = want = false; i++; continue; }
    if (ch === "@") { const e = ident(i + 1); if (unesc(c.slice(i + 1, e)).toLowerCase() === "import") imp = want = true; i = e; continue; }
    if (ch === "\\" || idc.test(ch)) {
      const e = ident(i);
      const isUrl = c[e] === "(" && unesc(c.slice(i, e)).toLowerCase() === "url";
      i = e;
      if (!isUrl) { want = false; continue; }
      let j = i + 1;
      while (j < n && WS.test(c[j])) j++;
      let v;
      if (c[j] === '"' || c[j] === "'") { [v, j] = str(j); }
      else {
        const st = j;
        while (j < n && c[j] !== ")") {
          if (c[j] === "\\") j += 2;
          else if (WS.test(c[j]) || c[j] === '"' || c[j] === "'" || c[j] === "(") break;
          else j++;
        }
        v = c.slice(st, j);
      }
      while (j < n && WS.test(c[j])) j++;
      if (c[j] !== ")") bad("malformed url()");
      target(v, imp && want);
      want = false;
      i = j + 1;
      continue;
    }
    i++;
  }
  return { urls, imports };
}

// True when the page would fetch something from outside: a scheme or protocol-relative URL (data: is fine) in a
// URL-bearing attribute, in <style>/style="" CSS (escapes decoded), in srcdoc (scanned recursively) or in script code.
// Text nodes are never scanned. An attribute value that still holds an undecodable &name; is treated as external.
function hasExternalRef(html, depth = 0, asCss = false) {
  const ext = (u) => {
    u = u.replace(/[\t\r\n]/g, "").replace(/^[\s\u0000-\u001f]+/, "").replace(/^[\\/]{2}/, "//");
    return /^(?!data:)(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(u);
  };
  // Captures are capped (only the URL prefix matters): an unbounded [^"')]* rescans to the end for every "url(".
  const css = (c, flags, urlOnly) => {
    if (!urlOnly) c = noComments(c);
    const res = [/url\(\s*["']?([^"')]{0,512})/, /@import\s*(?:url\(\s*)?["']?([^"';)\s]{0,512})/, /image-set\(\s*["']([^"']{0,512})/];
    for (const re of urlOnly ? res.slice(0, 1) : res) {
      for (const m of c.matchAll(new RegExp(re.source, flags))) if (ext(decodeEnt(m[1]))) return true;
    }
    return false;
  };
  if (asCss) return css(unesc(html), "gi"); // a stylesheet file: only the CSS scan applies
  const undecoded = /&[a-z][a-z0-9]*;/i;
  if (rawFetch(html) || rawFetch(decodeEnt(html))) return true;
  const toks = tokenizeHtml(html);
  for (let k = 0; k < toks.length; k++) {
    const t = toks[k];
    if (t.close) continue;
    if (t.name === "style" && css(unesc(html.slice(t.end, t.bodyEnd)), "gi")) return true;
    const attr = (nm) => { const a = t.attrs.find((x) => x[0] === nm); return a && a[1] !== null ? decodeEnt(a[1]) : null; };
    if (t.name === "meta" && (attr("http-equiv") ?? "").trim().toLowerCase() === "refresh") return true;
    // ponytail: residual (owner's call): runtime-built URLs in scripts are not modelled; local sub-documents and
    // stylesheets are scanned parent-side (localRefsBad), where any <base href> fails closed.
    if (/^(?:set|animate|animatemotion|animatetransform|animatecolor)$/.test(t.name)) {
      const an = (attr("attributename") ?? "").trim().toLowerCase();
      if (/^(?:xlink:)?href$|^src$/.test(an)) return true;
      for (const nm of ["to", "from", "by", "values"]) {
        const v = attr(nm);
        if (v !== null && (undecoded.test(v) || /url\(/i.test(v) || ext(v) || v.split(";").some((p) => ext(p.trim())))) return true;
      }
    }
    if (t.name === "meta") {
      const cs = attr("charset") ?? /charset\s*=\s*["']?([^\s"';]+)/i.exec(attr("content") ?? "")?.[1];
      if (cs != null && !/^(?:utf-?8|us-ascii)$/i.test(cs.trim())) return true;
    }
    for (const [name, raw] of t.attrs) {
      if (raw === null) continue;
      const v = decodeEnt(raw);
      if ((name === "src" && /^(?:script|embed|iframe|frame)$/.test(t.name)) || (name === "data" && t.name === "object") || ((name === "href" || name === "xlink:href") && t.name === "script")) {
        if (/^[\s\u0000-\u001f]*(?:d[\t\n\r]*a[\t\n\r]*t[\t\n\r]*a)[\t\n\r]*:/i.test(v)) return true;
      }
      if (name !== "style" && /url\(/i.test(unesc(v)) && css(unesc(v), "gi")) return true; // SVG presentation attributes etc.
      if (name === "srcdoc") {
        if (depth >= 3 || hasExternalRef(v, depth + 1)) return true;
      } else if (name === "style") {
        if (css(unesc(v), "gi")) return true;
      } else if (name === "srcset" || name === "imagesrcset") {
        if (undecoded.test(v) || v.split(",").some(ext)) return true;
      } else if (name === "href" && t.name === "link" && relIsInert(attr("rel") ?? "")) {
        continue;
      } else if (name === "src" || (name === "xlink:href" && t.name !== "a") || (name === "href" && !/^(?:a|area)$/.test(t.name)) || /^(?:poster|ping|background|formaction)$/.test(name)
        || (name === "action" && t.name === "form") || (name === "data" && t.name === "object")) {
        if (undecoded.test(v) || ext(v)) return true;
      }
    }
  }
  for (const code of jsScripts(html)) {
    if (css(code, "g", true)) return true; // case-sensitive: new URL("https://...") is not CSS
    for (const m of code.matchAll(/\bimport\s*\(\s*["'`]([^"'`]{0,512})/g)) if (ext(m[1])) return true;
  }
  return false;
}
const SCRIPT_BODIES_SRC = [tokenizeHtml, decodeEnt, jsScripts, relIsInert, rawFetch, unesc, noComments, hasExternalRef].map((f) => f.toString()).join("\n");

// Child program (run under the Node permission model). The verdict is computed here from primitives only.
const WEB_RUNNER_SCRIPT = `
import fs from "node:fs";
import vm from "node:vm";
const payload = JSON.parse(fs.readFileSync(0, "utf8"));
const { html, clickId, statusId, initialText, expectedTextAfterClick, shimSource } = payload;
const done = (ok, detail) => {
  console.log(JSON.stringify({ ok, detail }));
  process.exit(0);
};

const list = [];
const byId = (id) => list.find((e) => e.id === id);

${SCRIPT_BODIES_SRC}
let scripts;
try {
  scripts = jsScripts(html);
  // <name ... id="x" ...>text</name>, found via the shared tokenizer (a regex over the markup is quadratic on hostile input)
  for (const t of tokenizeHtml(html)) {
    const ia = t.close ? null : t.attrs.find((a) => a[0] === "id");
    if (!ia || !ia[1] || t.bodyEnd !== undefined) continue;
    const lt = html.indexOf("<", t.end);
    if (lt < 0 || html.slice(lt, lt + t.name.length + 3).toLowerCase() !== "</" + t.name + ">") continue;
    if (!list.some((e) => e.id === ia[1])) list.push({ id: ia[1], text: html.slice(t.end, lt) });
  }
} catch { done(false, "page markup could not be tokenized"); }
if (!byId(statusId) || !byId(clickId)) done(false, "missing interactive DOM elements");
if (byId(statusId).text !== initialText) done(false, "initial status mismatch before interaction");
if (scripts.length === 0) done(false, "no script handler present");

// Null-prototype outer sandbox: the page's global has no outer prototype chain. Code generation from strings is off.
const ctx = vm.createContext(Object.create(null), { codeGeneration: { strings: false, wasm: false } });
const q = (expr) => vm.runInContext(expr, ctx, { timeout: 1000 });
const textOf = () => q("__text(" + JSON.stringify(statusId) + ")");
const listenersOf = () => q("__listeners(" + JSON.stringify(clickId) + ")");
try {
  vm.runInContext("(" + shimSource + ")(" + JSON.stringify(list) + ")", ctx, { timeout: 1000 });
  for (const code of scripts) vm.runInContext(code, ctx, { timeout: 1000 });
} catch {
  done(false, "script load error or timeout");
}
let text = textOf();
let clicks = listenersOf();
if (typeof text !== "string" || typeof clicks !== "number" || !Number.isInteger(clicks)) done(false, "interaction state unreadable");
if (text !== initialText) done(false, "status mutated on load without click interaction");
if (clicks < 1) done(false, "no click listener registered on control");
try {
  vm.runInContext("__click(" + JSON.stringify(clickId) + ")", ctx, { timeout: 1000 });
} catch {
  done(false, "click handler error or timeout");
}
text = textOf();
if (typeof text !== "string" || text !== expectedTextAfterClick) done(false, "status did not reach the expected text after click");
done(true, "DOM interaction transitioned to the expected text");
`;

// web.load only (runs in the same context after webShim): inert console, timers queued and drained once ("run to idle").
// Still no network, no fetch/XHR, no outer-realm object: those globals simply do not exist in the context.
function webLoadShim() {
  const defProp = Object.defineProperty;
  const noop = () => {};
  const q = [];
  const def = (k, v) => defProp(globalThis, k, { value: v });
  const later = (fn) => {
    if (typeof fn === "function") q[q.length] = fn;
    return q.length;
  };
  def("console", Object.freeze({ log: noop, info: noop, warn: noop, error: noop, debug: noop }));
  def("setTimeout", later);
  def("setInterval", later);
  def("clearTimeout", noop);
  def("clearInterval", noop);
  def("window", globalThis);
  def("requestAnimationFrame", later);
  // Run to idle: a queue that still has work after 1000 callbacks never settles, which is a failure (throws).
  let p = 0; // resumable: a second call only runs callbacks queued since the first
  def("__idle", () => {
    for (; p < q.length; p++) {
      if (p >= 1000) throw 0;
      q[p]();
    }
  });
}

// web.load child (same permission model as web.action). No expected click outcome: the page must parse, make no
// network reference, reference only elements that exist, and run its scripts to idle without an uncaught error.
const WEB_LOAD_SCRIPT = `
import fs from "node:fs";
import vm from "node:vm";
const { html, shimSource, loadShimSource } = JSON.parse(fs.readFileSync(0, "utf8"));
const done = (ok, detail) => {
  console.log(JSON.stringify({ ok, detail }));
  process.exit(0);
};
process.on("unhandledRejection", () => done(false, "unhandled rejection during load"));
process.on("uncaughtException", () => done(false, "uncaught error during load"));
if (!/<html[\\s>]|<body[\\s>]|<[a-z][a-z0-9]*[\\s>]/i.test(html)) done(false, "page has no markup");
${SCRIPT_BODIES_SRC}
if (hasExternalRef(html)) done(false, "page references a network or external resource");
const ids = new Set();
const list = [];
const handlers = [];
let m;
// ids and inline handlers come from the shared tokenizer (hasExternalRef above already ran it; regexes over the markup are quadratic on hostile input)
for (const t of tokenizeHtml(html)) {
  if (t.close) continue;
  for (const [an, av] of t.attrs) {
    if (av === null) continue;
    if (an === "id" && av !== "" && !ids.has(av)) { ids.add(av); list.push({ id: av, text: "" }); }
    else if (/^on[a-z]+$/.test(an)) handlers.push(av);
  }
}
const scripts = jsScripts(html);
const refRe = /getElementById\\(\\s*(?:"([^"]+)"|'([^']+)')\\s*\\)/g;
for (const code of [...scripts, ...handlers]) {
  while ((m = refRe.exec(code)) !== null) {
    if (!ids.has(m[1] ?? m[2])) done(false, "script references an element that does not exist");
  }
}
const ctx = vm.createContext(Object.create(null), { codeGeneration: { strings: false, wasm: false } });
const run = (code) => vm.runInContext(code, ctx, { timeout: 1000 });
try {
  run("(" + shimSource + ")(" + JSON.stringify(list) + ", true)");
  run("(" + loadShimSource + ")()");
  for (const code of scripts) run(code);
  run("__ready()");
  run("__idle()");
} catch {
  done(false, "script error or timeout during load");
}
// Promise jobs queued by the page run before the verdict: two immediates let the microtask queue and the
// unhandled-rejection pass drain; a microtask loop never reaches them and is killed by the parent timeout (= fail).
// The first immediate also drains timers that promise jobs registered.
setImmediate(() => {
  try {
    run("__idle()");
  } catch {
    done(false, "script error or timeout during load");
  }
  setImmediate(() => done(true, "page loaded to idle without errors"));
});
`;

function serveOnceAndFetch(htmlContent) {
  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      res.writeHead(200, {
        "Content-Type": "text/html; charset=utf-8",
        Connection: "close",
      });
      res.end(htmlContent);
    });
    server.on("error", reject);
    const done = (fn, val) => {
      server.closeAllConnections?.();
      server.close(() => fn(val));
    };
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      const req = http.get(
        { host: "127.0.0.1", port: addr.port, path: "/", timeout: 2000, headers: { Connection: "close" } },
        (res) => {
          let body = "";
          res.setEncoding("utf8");
          res.on("data", (chunk) => {
            body += chunk;
            if (body.length > MAX_FILE_BYTES) {
              req.destroy(new Error("response too large"));
            }
          });
          res.on("end", () => done(resolve, { status: res.statusCode, body }));
        },
      );
      req.on("timeout", () => req.destroy(new Error("local web fetch timed out")));
      req.on("error", (err) => done(reject, err));
    });
  });
}

async function checkWebAction(template, snapshotDir, env) {
  if (env.serviceAvailable === false) {
    return { verdict: "unavailable", errorCode: null, detail: "local web check service unavailable" };
  }
  const entry = safeResolve(snapshotDir, template.entryFile ?? "index.html");
  if (!entry || !fs.existsSync(entry)) {
    return { verdict: "fail", errorCode: "WEB_ACTION", detail: "entry HTML missing" };
  }
  let rawHtml;
  try {
    rawHtml = readBoundedUtf8(entry);
  } catch (err) {
    return { verdict: "fail", errorCode: "WEB_ACTION", detail: err.message };
  }
  const fetched = await serveOnceAndFetch(rawHtml);
  if (fetched.status !== 200) {
    return {
      verdict: "fail",
      errorCode: "WEB_ACTION",
      detail: `unexpected HTTP status ${fetched.status}`,
    };
  }
  try {
    const out = execFileSync(process.execPath, ["--permission", "--input-type=module", "-e", WEB_RUNNER_SCRIPT], {
      input: JSON.stringify({
        shimSource: String(webShim),
        html: fetched.body,
        clickId: template.clickId,
        statusId: template.statusId,
        initialText: template.initialText,
        expectedTextAfterClick: template.expectedTextAfterClick,
      }),
      env: isolatedSubprocessEnv(),
      shell: false,
      timeout: 2500,
      maxBuffer: 1024 * 1024,
      encoding: "utf8",
      stdio: ["pipe", "pipe", "pipe"],
    });
    const parsed = JSON.parse(out.trim());
    if (parsed.ok) {
      return { verdict: "pass", errorCode: null, detail: parsed.detail };
    }
    return { verdict: "fail", errorCode: "WEB_ACTION", detail: parsed.detail };
  } catch (err) {
    return {
      verdict: "fail",
      errorCode: "WEB_ACTION",
      detail: `isolated web interaction runner failed/timed out: ${err.message}`,
    };
  }
}

// Linear single pass over the shared tokenizer (so its tag spans agree with jsScripts/hasExternalRef); a page that
// cannot be tokenized throws (= fail). Total inlined bytes are capped.
const badEncoding = (t) => /[\u0000\u001b]/.test(t) || t.startsWith("\ufffd\ufffd"); // NUL, ESC, UTF-16 BOM: the browser would decode it differently
function inlineLocalScripts(html, snapshotDir, entryFile) {
  if (badEncoding(html)) throw new Error("unsupported encoding");
  const toks = tokenizeHtml(html);
  const dir = path.posix.dirname(entryFile);
  let out = "";
  let pos = 0;
  let total = 0;
  let count = 0;
  for (let k = 0; k < toks.length; k++) {
    const t = toks[k];
    if (t.name !== "script" || t.close || t.bodyEnd === undefined) continue;
    const sa = t.attrs.find((a) => a[0] === "src");
    const src = sa && sa[1] !== null ? decodeEnt(sa[1]) : null;
    // A browser ignores the body of a script that has a src, so the file is inlined (and checked) whatever the body holds.
    if (src === null || /^[\t\n\f\r ]*(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(src)) continue;
    if (++count > 256) throw new Error("too many local scripts");
    const full = safeResolve(snapshotDir, path.posix.join(dir, src.replace(/[?#].*$/s, "")));
    if (!full || !fs.existsSync(full)) throw new Error("script source missing");
    const code = readBoundedUtf8(full);
    if (badEncoding(code)) throw new Error("unsupported encoding");
    total += code.length;
    if (total > MAX_FILE_BYTES) throw new Error("inlined scripts exceed the size limit");
    // Keep the other attributes (type/module) so a non-JS typed script is still skipped by jsScripts.
    const rest = t.attrs.filter((a) => a[0] !== "src").map((a) => (a[1] === null ? ` ${a[0]}` : ` ${a[0]}="${a[1].replaceAll('"', "&quot;")}"`));
    const closeEnd = toks[k + 1].end;
    out += html.slice(pos, t.start) + `<script${rest.join("")}>${code.replace(/<\/script/gi, "<\\/script")}</script>`;
    pos = closeEnd;
  }
  return out + html.slice(pos);
}

// Parent-side scan of LOCAL sub-resources the child cannot read: <iframe/frame src>, <object data>, <embed src> (read as
// HTML and scanned with hasExternalRef, recursively, plus their own local scripts/sub-resources) and local stylesheets
// (<link rel=stylesheet>, @import in <style> or in a stylesheet, scanned with the CSS scanner). Depth cap 3 (as srcdoc),
// at most 256 reads and MAX_FILE_BYTES in total across the whole page. true = bad; throws (= fail) on a missing,
// unresolvable or undecodable target; any <base href> fails closed (it would re-root every relative reference).
const isHtmlName = (p) => /\.html?$/i.test(p.replace(/[?#].*$/s, ""));
// A document a browser parses as XML (anything but .html/.htm) can pull in the network where the HTML tokenizer sees
// nothing, so it fails closed on: a processing instruction other than one leading <?xml ...?> declaration
// (xml-stylesheet); any <!ENTITY / <!ATTLIST (default href) / <!NOTATION / <!ELEMENT; a DOCTYPE with an internal subset
// "[" (the DOCTYPE end is found by a quote-aware forward scan, so
// a ">" inside a literal cannot hide the subset); and any "&" in a <style>/<script> body outside <![CDATA[ ]]> (XML
// decodes entities there, HTML does not). Attribute values: decodeEnt already covers XML's predefined and numeric
// references (and more), and a still-undecoded &name; makes any local reference fail (read()). Linear.
function xmlBad(t) {
  const first = t.charCodeAt(0) === 0xfeff ? 1 : 0;
  for (let k = t.indexOf("<?"); k >= 0; k = t.indexOf("<?", k + 2)) if (k !== first || !/^<\?xml[\t\n\r ]/.test(t.slice(k, k + 7))) return true;
  if (/<!(?:ENTITY|ATTLIST|NOTATION|ELEMENT)/i.test(t)) return true;
  const re = /<!DOCTYPE/gi;
  for (let m; (m = re.exec(t)); ) {
    let j = m.index + 9;
    for (;;) {
      const ch = t[j];
      if (ch === undefined || ch === "[") return true;
      if (ch === ">") break;
      if (ch === '"' || ch === "'") {
        const e = t.indexOf(ch, j + 1);
        if (e < 0) return true; // an external DTD literal is fine: browsers never fetch external DTDs
        j = e;
      }
      j++;
    }
    re.lastIndex = j;
  }
  if (t.includes("&")) {
    for (const k of tokenizeHtml(t)) {
      if (k.close || (k.name !== "style" && k.name !== "script") || k.bodyEnd === undefined) continue;
      let b = t.slice(k.end, k.bodyEnd);
      let o = "";
      for (let p = 0; ; ) {
        const a = b.indexOf("<![CDATA[", p);
        if (a < 0) { o += b.slice(p); break; }
        o += b.slice(p, a);
        const e = b.indexOf("]]>", a + 9);
        if (e < 0) break;
        p = e + 3;
      }
      if (o.includes("&")) return true;
    }
  }
  return false;
}

const DOC_EXT = /\.(?:svg|xml|xhtml|xht|xsl|xslt|mml|html?)$/i;
const INERT_EXT = /\.(?:png|jpe?g|gif|webp|avif|bmp|ico|woff2?|ttf|otf|eot|mp3|mp4|webm|ogg|wav|pdf)$/i;
function localRefsBad(html, snapshotDir, baseDir, depth, st) {
  // ref is already entity-decoded exactly once by the caller (attr()); strict: a document type is read, an inert media type
  // (images, fonts, audio/video, pdf) is not, anything else fails closed.
  const read = (ref, dir, d, strict) => {
    let p = ref.replace(/[\t\n\r]/g, "").trim();
    if (/^(?:[a-z][a-z0-9+.-]*:|[\\/]{2})/i.test(p)) return null; // external or data:/about: (hasExternalRef decides those)
    p = p.replace(/[?#].*$/s, "");
    if (p === "") return null;
    if (p.includes("&")) throw new Error("local reference still holds '&' after one entity decode (double-encoded)");
    p = decodeURIComponent(p).replaceAll("\\", "/");
    if (strict && !DOC_EXT.test(p)) {
      if (INERT_EXT.test(p)) return null;
      throw new Error("local reference has an unrecognised type: " + p.slice(0, 80));
    }
    if (d >= 3) throw new Error("sub-resource nesting too deep");
    const relPath = p.startsWith("/") ? p : path.posix.join(dir, p);
    if (++st.n > 256) throw new Error("too many local sub-resources");
    const full = safeResolve(snapshotDir, relPath);
    if (!full || !fs.existsSync(full)) throw new Error("local sub-resource missing");
    const text = readBoundedUtf8(full);
    if (badEncoding(text)) throw new Error("unsupported encoding");
    st.bytes += text.length;
    if (st.bytes > MAX_FILE_BYTES) throw new Error("local sub-resources exceed the size limit");
    return { text, relPath: normalizePosixRel(relPath) };
  };
  const scanDoc = (r, d) => {
    if (!isHtmlName(r.relPath) && xmlBad(r.text)) return true;
    const inl = inlineLocalScripts(r.text, snapshotDir, r.relPath);
    return hasExternalRef(inl, d + 1) || localRefsBad(inl, snapshotDir, path.posix.dirname(r.relPath), d + 1, st);
  };
  // url(...) pointing at a local document (filter/mask/marker/... load it as a resource document): scanned like an iframe target.
  const cssUrls = (text, dir, d) => {
    for (const u of cssScan(text).urls) {
      const r = read(u, dir, d, true);
      if (r && scanDoc(r, d)) return true;
    }
    return false;
  };
  const css = (text, dir, d) => {
    const { urls, imports } = cssScan(text);
    for (const u of urls) {
      const r = read(u, dir, d, true);
      if (r && scanDoc(r, d)) return true;
    }
    for (const imp of imports) {
      const r = read(imp, dir, d);
      if (r && (hasExternalRef(r.text, 0, true) || css(r.text, path.posix.dirname(r.relPath), d + 1))) return true;
    }
    return false;
  };
  for (const t of tokenizeHtml(html)) {
    if (t.close) continue;
    const attr = (nm) => { const a = t.attrs.find((x) => x[0] === nm); return a && a[1] !== null ? decodeEnt(a[1]) : null; };
    if (t.name === "base" && attr("href") !== null) throw Object.assign(new Error("<base href> is not supported: it re-roots every relative reference, so local sub-resources cannot be checked statically"), { direct: true });
    if (t.name === "style") {
      if (css(html.slice(t.end, t.bodyEnd), baseDir, depth)) return true;
      continue;
    }
    const sd = attr("srcdoc");
    if (sd !== null && (depth >= 3 || localRefsBad(sd, snapshotDir, baseDir, depth + 1, st))) return true;
    for (const [name, raw] of t.attrs) {
      if (raw === null || name === "srcdoc") continue;
      const v = decodeEnt(raw);
      if (/url\(/i.test(unesc(v)) && cssUrls(v, baseDir, depth)) return true; // style="" and presentation attributes
    }
    if (t.name === "use") {
      for (const nm of ["href", "xlink:href"]) {
        const u = attr(nm);
        const r = u === null ? null : read(u, baseDir, depth, true);
        if (r && scanDoc(r, depth)) return true;
      }
    }
    if (t.name === "link" && /(?:^|[\t\n\f\r ])stylesheet(?:$|[\t\n\f\r ])/i.test(attr("rel") ?? "") && attr("href") !== null) {
      const r = read(attr("href"), baseDir, depth);
      if (r && (hasExternalRef(r.text, 0, true) || css(r.text, path.posix.dirname(r.relPath), depth + 1))) return true;
      continue;
    }
    const ref = (t.name === "iframe" || t.name === "frame" || t.name === "embed") ? attr("src") : t.name === "object" ? attr("data") : null;
    if (ref === null) continue;
    const r = read(ref, baseDir, depth, t.name === "embed" || t.name === "object");
    if (!r) continue;
    if (scanDoc(r, depth)) return true;
  }
  return false;
}

function checkWebLoad(template, snapshotDir, env) {
  if (env.serviceAvailable === false) {
    return { verdict: "unavailable", errorCode: null, detail: "local web check service unavailable" };
  }
  const fail = (detail) => ({ verdict: "fail", errorCode: "WEB_ACTION", detail });
  const entry = safeResolve(snapshotDir, template.entryFile ?? "index.html");
  if (!entry || !fs.existsSync(entry)) return fail("entry HTML missing");
  let html;
  try {
    html = readBoundedUtf8(entry);
    // Local <script src> is inlined (the child has no file access); network or unresolvable sources are left for the child to reject.
    html = inlineLocalScripts(html, snapshotDir, String(template.entryFile ?? "index.html"));
    if (!isHtmlName(String(template.entryFile ?? "index.html")) && xmlBad(html)) return fail("entry document carries an XML processing instruction or entity");
    if (localRefsBad(html, snapshotDir, path.posix.dirname(String(template.entryFile ?? "index.html")), 0, { n: 0, bytes: 0 })) return fail("page loads a local sub-document or stylesheet that references the network");
  } catch (e) {
    return fail(e?.direct ? e.message : "entry HTML, a local script, sub-document or stylesheet unreadable or unsafe: " + String(e?.message).slice(0, 160));
  }
  try {
    const out = execFileSync(process.execPath, ["--permission", "--input-type=module", "-e", WEB_LOAD_SCRIPT], {
      input: JSON.stringify({ html, shimSource: String(webShim), loadShimSource: String(webLoadShim) }),
      env: isolatedSubprocessEnv(),
      shell: false,
      timeout: 2500,
      maxBuffer: 1024 * 1024,
      encoding: "utf8",
      stdio: ["pipe", "pipe", "pipe"],
    });
    const parsed = JSON.parse(out.trim());
    return parsed.ok ? { verdict: "pass", errorCode: null, detail: parsed.detail } : fail(parsed.detail);
  } catch {
    return fail("isolated web load runner failed or timed out");
  }
}

export { checkWebAction, checkWebLoad };
