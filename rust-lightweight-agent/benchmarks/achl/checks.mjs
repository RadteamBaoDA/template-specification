/**
 * Independent public artifact checks for SPEC-ACHL-001 T10.
 * Pure Node 24 ESM, zero external dependencies, no macros, no external traffic.
 * Local contract verification only — does not substitute for official graders.
 */

import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const DEFAULT_FIXTURES_PATH = path.join(HERE, "fixtures.json");

const MAX_FILE_BYTES = 2 * 1024 * 1024;
const MACRO_EXT_RE = /\.(?:xlsm|docm|pptm|dotm|xltm)$/i;
const DANGEROUS_FORMULA_RE =
  /^[\s\t\r\n']*(?:[=+\-@](?:CMD\||DDE\||WEBSERVICE\(|HYPERLINK\(|IMPORTXML\(|IMPORTDATA\(|RTD\(|CALL\(|EXEC\(|FILTERXML\(|SUM\())/i;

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

// Trusted preload for code.tests (passed as a data: URL, never read from the snapshot). Freezes node:assert and
// node:test (and what hangs off them) before any snapshot module loads, so a snapshot cannot patch assert.equal etc.
const CODE_TESTS_PRELOAD = `
const seen = new Set();
const freeze = (o, depth) => {
  if ((typeof o !== "object" && typeof o !== "function") || o === null || seen.has(o) || depth > 3) return;
  seen.add(o);
  for (const k of Reflect.ownKeys(o)) {
    const d = Object.getOwnPropertyDescriptor(o, k);
    if (d && "value" in d) freeze(d.value, depth + 1);
  }
  Object.freeze(o);
};
for (const name of ["node:assert", "node:assert/strict", "node:test"]) freeze(process.getBuiltinModule(name), 0);
`;

function isolatedSubprocessEnv() {
  const env = {};
  for (const key of ["PATH", "Path", "SYSTEMROOT", "SystemRoot", "TEMP", "TMP", "HOME"]) {
    if (process.env[key] !== undefined) {
      env[key] = process.env[key];
    }
  }
  return env;
}

function sha256File(fullPath) {
  const st = fs.lstatSync(fullPath);
  if (st.isSymbolicLink() || !st.isFile()) {
    throw new Error(`non-regular or symlink file: ${fullPath}`);
  }
  if (st.size > MAX_FILE_BYTES) {
    throw new Error(`file exceeds size limit (${st.size} B): ${fullPath}`);
  }
  return crypto.createHash("sha256").update(fs.readFileSync(fullPath)).digest("hex");
}

function readBoundedUtf8(fullPath) {
  const st = fs.lstatSync(fullPath);
  if (st.isSymbolicLink() || !st.isFile()) {
    throw new Error(`non-regular or symlink file: ${fullPath}`);
  }
  if (st.size > MAX_FILE_BYTES) {
    throw new Error(`file exceeds size limit (${st.size} B): ${fullPath}`);
  }
  return fs.readFileSync(fullPath, "utf8");
}

function normalizePosixRel(rel) {
  const posix = String(rel).replaceAll("\\", "/").replace(/^\.\//, "").replace(/^\/+/, "");
  const parts = posix.split("/").filter(Boolean);
  if (parts.length === 0 || parts.includes("..")) {
    return null;
  }
  return parts.join("/");
}

function escapeRegExp(s) {
  return String(s).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function loadFixtures(filePath = DEFAULT_FIXTURES_PATH) {
  const doc = JSON.parse(fs.readFileSync(filePath, "utf8"));
  if (doc?.schema !== 1 || !Array.isArray(doc.fixtures)) {
    throw new Error("invalid fixtures.json schema");
  }
  return doc;
}

export function materializeFixture(fixture, targetDir) {
  fs.mkdirSync(targetDir, { recursive: true });
  const root = path.resolve(targetDir);
  for (const [rel, content] of Object.entries(fixture.files ?? {})) {
    const norm = normalizePosixRel(rel);
    if (!norm) {
      throw new Error(`unsafe fixture path: ${rel}`);
    }
    const dest = path.resolve(root, norm);
    if (!dest.startsWith(root + path.sep)) {
      throw new Error(`fixture path escaped targetDir: ${rel}`);
    }
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.writeFileSync(dest, content, "utf8");
  }
  return root;
}

function safeResolve(snapshotDir, relPath) {
  if (typeof relPath !== "string" || !relPath.trim()) {
    return null;
  }
  const norm = normalizePosixRel(relPath);
  if (!norm) {
    return null;
  }
  const root = path.resolve(snapshotDir);
  let rootReal;
  try {
    const rootStat = fs.lstatSync(root);
    if (rootStat.isSymbolicLink() || !rootStat.isDirectory()) {
      return null;
    }
    rootReal = fs.realpathSync(root);
  } catch {
    return null;
  }
  const parts = norm.split("/");
  let cur = root;
  for (const part of parts) {
    cur = path.join(cur, part);
    if (fs.existsSync(cur)) {
      try {
        if (fs.lstatSync(cur).isSymbolicLink()) {
          return null;
        }
      } catch {
        return null;
      }
    }
  }
  const full = path.resolve(root, norm);
  if (full !== root && !full.startsWith(root + path.sep)) {
    return null;
  }
  if (fs.existsSync(full)) {
    try {
      const real = fs.realpathSync(full);
      if (real !== rootReal && !real.startsWith(rootReal + path.sep)) {
        return null;
      }
    } catch {
      return null;
    }
  }
  return full;
}

function walkSnapshotFiles(snapshotDir) {
  const root = path.resolve(snapshotDir);
  const rootStat = fs.lstatSync(root);
  if (rootStat.isSymbolicLink() || !rootStat.isDirectory()) {
    throw new Error("snapshotDir is not a regular directory or is a symlink");
  }
  const out = [];
  function visit(dir, prefix) {
    const entries = fs.readdirSync(dir, { withFileTypes: false }).sort();
    for (const name of entries) {
      const full = path.join(dir, name);
      const st = fs.lstatSync(full);
      if (st.isSymbolicLink()) {
        throw new Error(`symlink rejected inside snapshot: ${prefix}${name}`);
      }
      const rel = prefix ? `${prefix}/${name}` : name;
      if (st.isDirectory()) {
        visit(full, rel);
      } else if (st.isFile()) {
        out.push({ rel, full });
      } else {
        throw new Error(`non-regular entry rejected inside snapshot: ${rel}`);
      }
    }
  }
  visit(root, "");
  return out;
}

function checkProfArtifacts(template, snapshotDir) {
  const missing = [];
  for (const rel of template.requiredFiles ?? []) {
    const full = safeResolve(snapshotDir, rel);
    if (!full || !fs.existsSync(full)) {
      missing.push(rel);
      continue;
    }
    const st = fs.lstatSync(full);
    if (!st.isFile() || st.size === 0) {
      missing.push(rel);
    }
  }
  if (missing.length > 0) {
    return {
      verdict: "fail",
      errorCode: "PROF_MISSING_OUTPUT",
      detail: `missing or empty required files: ${missing.join(", ")}`,
    };
  }
  return { verdict: "pass", errorCode: null, detail: "all required files present" };
}

function parseAppendixCsvTotals(csvText) {
  const lines = csvText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  if (lines.length < 2) {
    return { ok: false, detail: "appendix.csv has too few rows" };
  }
  const header = lines[0].toLowerCase().split(",").map((s) => s.trim());
  if (header.length !== 2 || header[0] !== "quarter" || header[1] !== "amount") {
    return { ok: false, detail: `unexpected appendix.csv header: ${lines[0]}` };
  }
  let sourceSum = 0;
  let totalRow = null;
  for (let i = 1; i < lines.length; i += 1) {
    const cols = lines[i].split(",").map((s) => s.trim());
    if (cols.length !== 2 || !cols[0] || !cols[1]) {
      return { ok: false, detail: `malformed appendix.csv row ${i + 1}` };
    }
    const val = Number(cols[1]);
    if (!Number.isFinite(val)) {
      return { ok: false, detail: `non-finite amount on appendix.csv row ${i + 1}` };
    }
    if (cols[0].toLowerCase() === "total") {
      if (totalRow !== null) {
        return { ok: false, detail: "duplicate total row in appendix.csv" };
      }
      totalRow = val;
    } else {
      sourceSum += val;
    }
  }
  if (totalRow === null) {
    return { ok: false, detail: "missing total row in appendix.csv" };
  }
  return { ok: true, sourceSum, totalRow };
}

function checkProfTotals(template, snapshotDir) {
  const reportPath = safeResolve(snapshotDir, "report.md");
  if (!reportPath || !fs.existsSync(reportPath)) {
    return { verdict: "fail", errorCode: "PROF_MISSING_OUTPUT", detail: "report.md missing" };
  }
  const csvPath = safeResolve(snapshotDir, "appendix.csv");
  if (!csvPath || !fs.existsSync(csvPath)) {
    return { verdict: "fail", errorCode: "PROF_MISSING_OUTPUT", detail: "appendix.csv missing" };
  }
  let reportText;
  let csvText;
  try {
    reportText = readBoundedUtf8(reportPath);
    csvText = readBoundedUtf8(csvPath);
  } catch (err) {
    return { verdict: "fail", errorCode: "PROF_TOTAL_MISMATCH", detail: err.message };
  }
  const totalMatches = [...reportText.matchAll(/\bTOTAL:\s*(-?\d+(?:\.\d+)?)\b/gi)].map((m) =>
    Number(m[1]),
  );
  if (totalMatches.length === 0) {
    return {
      verdict: "fail",
      errorCode: "PROF_TOTAL_MISMATCH",
      detail: "no TOTAL line in report.md",
    };
  }
  if (totalMatches.some((v) => !Number.isFinite(v) || v !== totalMatches[0])) {
    return {
      verdict: "fail",
      errorCode: "PROF_TOTAL_MISMATCH",
      detail: `conflicting TOTAL lines in report.md: ${totalMatches.join(", ")}`,
    };
  }
  const reportTotal = totalMatches[0];
  const parsedCsv = parseAppendixCsvTotals(csvText);
  if (!parsedCsv.ok) {
    return { verdict: "fail", errorCode: "PROF_TOTAL_MISMATCH", detail: parsedCsv.detail };
  }
  const sourceSum = Object.values(template.sources ?? {}).reduce((a, b) => a + Number(b), 0);
  const expected = Number(template.expectedTotal ?? sourceSum);
  if (
    !Number.isFinite(sourceSum) ||
    !Number.isFinite(expected) ||
    reportTotal !== expected ||
    parsedCsv.sourceSum !== expected ||
    parsedCsv.totalRow !== expected ||
    sourceSum !== expected
  ) {
    return {
      verdict: "fail",
      errorCode: "PROF_TOTAL_MISMATCH",
      detail: `report=${reportTotal} csvSum=${parsedCsv.sourceSum} csvTotal=${parsedCsv.totalRow} templateSum=${sourceSum} expected=${expected}`,
    };
  }
  return { verdict: "pass", errorCode: null, detail: `total reconciled: ${reportTotal}` };
}

function checkLegalPinpoint(template, snapshotDir) {
  const memoPath = safeResolve(snapshotDir, "memo.json");
  if (!memoPath || !fs.existsSync(memoPath)) {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "memo.json missing" };
  }
  const sourceRel = template.sourceDoc ?? "source.txt";
  const sourcePath = safeResolve(snapshotDir, sourceRel);
  if (!sourcePath || !fs.existsSync(sourcePath)) {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: `${sourceRel} missing` };
  }
  let memo;
  let sourceText;
  try {
    memo = JSON.parse(readBoundedUtf8(memoPath));
    sourceText = readBoundedUtf8(sourcePath);
  } catch {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "memo.json or source unreadable" };
  }
  const citations = memo?.citations;
  if (!Array.isArray(citations) || citations.length === 0) {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "no citations supplied" };
  }
  const pages = template.permittedPages ?? {};
  for (const cite of citations) {
    if (!cite || typeof cite !== "object") {
      return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "malformed citation entry" };
    }
    const pageKey = String(cite.page ?? "");
    if (!Object.hasOwn(pages, pageKey)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `unpermitted page reference: ${pageKey}`,
      };
    }
    const pageText = pages[pageKey];
    if (typeof pageText !== "string" || !sourceText.includes(pageText)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `page ${pageKey} does not match ${sourceRel}`,
      };
    }
    const clause = typeof cite.clause === "string" ? cite.clause.trim() : "";
    if (!clause) {
      return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "missing clause pinpoint" };
    }
    const clauseRe = new RegExp(`\\bClause\\s+${escapeRegExp(clause)}\\b`, "i");
    if (!clauseRe.test(pageText)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `clause ${clause} not found on page ${pageKey}`,
      };
    }
    const quote = typeof cite.quote === "string" ? cite.quote.trim() : "";
    if (quote.length < 12 || !pageText.includes(quote)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `quote mismatch or too short on page ${pageKey} clause ${clause}`,
      };
    }
  }
  return { verdict: "pass", errorCode: null, detail: "all pinpoints matched permitted text" };
}

function validateWorkbookObject(wb) {
  if (!wb || typeof wb !== "object" || Array.isArray(wb)) {
    return "workbook must be a JSON object";
  }
  if (!Array.isArray(wb.sheets) || wb.sheets.length === 0) {
    return "workbook.sheets must be a non-empty array";
  }
  const seenNames = new Set();
  for (const sheet of wb.sheets) {
    if (!sheet || typeof sheet !== "object" || Array.isArray(sheet)) {
      return "sheet entry must be an object";
    }
    if (typeof sheet.name !== "string" || !sheet.name.trim()) {
      return "sheet.name must be a non-empty string";
    }
    if (seenNames.has(sheet.name)) {
      return `duplicate sheet name: ${sheet.name}`;
    }
    seenNames.add(sheet.name);
    if (typeof sheet.hidden !== "boolean" || typeof sheet.derived !== "boolean") {
      return `sheet ${sheet.name} must define boolean hidden and derived flags`;
    }
    if (!Array.isArray(sheet.rows)) {
      return `sheet ${sheet.name} rows must be an array`;
    }
    for (const row of sheet.rows) {
      if (!row || typeof row !== "object" || Array.isArray(row)) {
        return `sheet ${sheet.name} contains malformed row`;
      }
      if (
        Object.hasOwn(row, "amount") &&
        (typeof row.amount !== "number" || !Number.isFinite(row.amount))
      ) {
        return `sheet ${sheet.name} contains non-finite or non-numeric amount`;
      }
    }
  }
  return null;
}

function scanWorkbookSafety(workbook, snapshotDir) {
  let files;
  try {
    files = walkSnapshotFiles(snapshotDir);
  } catch (err) {
    return { verdict: "fail", errorCode: "OFFICE_HOSTILE", detail: err.message };
  }
  for (const f of files) {
    const lower = f.rel.toLowerCase();
    if (lower === "vbaproject.bin" || lower.endsWith("/vbaproject.bin") || MACRO_EXT_RE.test(lower)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_HOSTILE",
        detail: `macro payload or macro-enabled file rejected: ${f.rel}`,
      };
    }
  }
  const schemaErr = validateWorkbookObject(workbook);
  if (schemaErr) {
    return { verdict: "fail", errorCode: "OFFICE_HOSTILE", detail: schemaErr };
  }
  for (const sheet of workbook.sheets) {
    if (DANGEROUS_FORMULA_RE.test(sheet.name)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_HOSTILE",
        detail: `hostile formula rejected in sheet name ${sheet.name}`,
      };
    }
    for (const row of sheet.rows) {
      for (const [k, v] of Object.entries(row)) {
        if (DANGEROUS_FORMULA_RE.test(k) || (typeof v === "string" && DANGEROUS_FORMULA_RE.test(v))) {
          return {
            verdict: "fail",
            errorCode: "OFFICE_HOSTILE",
            detail: `hostile formula rejected on sheet ${sheet.name}`,
          };
        }
      }
    }
  }
  return { verdict: "pass", errorCode: null, detail: "no macros or hostile formulas" };
}

function loadWorkbook(snapshotDir) {
  const wbPath = safeResolve(snapshotDir, "workbook.json");
  if (!wbPath || !fs.existsSync(wbPath)) {
    return null;
  }
  try {
    return JSON.parse(readBoundedUtf8(wbPath));
  } catch {
    return null;
  }
}

function checkOfficeSafety(snapshotDir, env) {
  if (env.rendererAvailable === false) {
    return { verdict: "unavailable", errorCode: null, detail: "office renderer unavailable" };
  }
  const wb = loadWorkbook(snapshotDir);
  if (!wb) {
    return { verdict: "fail", errorCode: "OFFICE_HOSTILE", detail: "workbook.json unreadable" };
  }
  return scanWorkbookSafety(wb, snapshotDir);
}

function checkOfficeCoverage(template, snapshotDir, env) {
  if (env.rendererAvailable === false) {
    return { verdict: "unavailable", errorCode: null, detail: "office renderer unavailable" };
  }
  const wb = loadWorkbook(snapshotDir);
  if (!wb) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "workbook.json unreadable" };
  }
  const safety = scanWorkbookSafety(wb, snapshotDir);
  if (safety.verdict !== "pass") {
    return safety;
  }
  const sheets = wb.sheets;
  const sourceSheets = sheets.filter((s) => !s.derived);
  const actualSourceNames = new Set(sourceSheets.map((s) => s.name));
  const derivedNames = new Set(sheets.filter((s) => s.derived).map((s) => s.name));
  const claimed = Array.isArray(wb.claimedSources) ? wb.claimedSources : null;
  if (!claimed || claimed.length === 0) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "claimedSources missing or empty" };
  }
  const claimedSet = new Set(claimed);
  if (claimed.length !== claimedSet.size) {
    return {
      verdict: "fail",
      errorCode: "OFFICE_COVERAGE",
      detail: "duplicate source tab counted more than once",
    };
  }
  for (const name of claimed) {
    if (derivedNames.has(name)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `derived tab double-counted as source: ${name}`,
      };
    }
    if (!actualSourceNames.has(name)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `unknown or extra claimed source tab: ${name}`,
      };
    }
  }
  const expectedSources = Array.isArray(template.sourceTabs)
    ? template.sourceTabs
    : [...actualSourceNames];
  if (expectedSources.length === 0) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "no expected sourceTabs defined" };
  }
  const expectedSet = new Set(expectedSources);
  for (const src of expectedSet) {
    if (!claimedSet.has(src) || !actualSourceNames.has(src)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `source tab omitted (possibly hidden): ${src}`,
      };
    }
  }
  for (const actual of actualSourceNames) {
    if (!expectedSet.has(actual)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `unexpected source tab present: ${actual}`,
      };
    }
  }
  if (typeof wb.reportedNet !== "number" || !Number.isFinite(wb.reportedNet)) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "reportedNet must be finite number" };
  }
  const computedNet = sourceSheets.reduce(
    (sum, s) => sum + s.rows.reduce((rs, r) => rs + Number(r.amount ?? 0), 0),
    0,
  );
  if (wb.reportedNet !== computedNet || computedNet !== Number(template.expectedNet)) {
    return {
      verdict: "fail",
      errorCode: "OFFICE_COVERAGE",
      detail: `reportedNet=${wb.reportedNet} computedNet=${computedNet} expectedNet=${template.expectedNet}`,
    };
  }
  return {
    verdict: "pass",
    errorCode: null,
    detail: `all ${expectedSet.size} source tabs reconciled once: net=${computedNet}`,
  };
}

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

function checkCodeBoundary(template, snapshotDir) {
  const baseline = template.baselineFiles;
  if (!baseline || typeof baseline !== "object" || Array.isArray(baseline)) {
    return {
      verdict: "unavailable",
      errorCode: null,
      detail: "baselineFiles digest map missing; cannot verify actual patch boundary",
    };
  }
  const allowed = new Set(
    (template.patchBoundary ?? []).map(normalizePosixRel).filter(Boolean),
  );
  let files;
  try {
    files = walkSnapshotFiles(snapshotDir);
  } catch (err) {
    return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: err.message };
  }
  const actualDigests = new Map();
  for (const f of files) {
    try {
      actualDigests.set(f.rel, sha256File(f.full));
    } catch (err) {
      return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: err.message };
    }
  }
  const baseMap = new Map();
  for (const [k, v] of Object.entries(baseline)) {
    const norm = normalizePosixRel(k);
    if (!norm || typeof v !== "string") {
      return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: `invalid baseline entry: ${k}` };
    }
    baseMap.set(norm, v.toLowerCase());
  }
  const changed = [];
  for (const [rel, digest] of actualDigests.entries()) {
    if (!baseMap.has(rel) || baseMap.get(rel) !== digest) {
      changed.push(rel);
    }
  }
  for (const rel of baseMap.keys()) {
    if (!actualDigests.has(rel)) {
      changed.push(rel);
    }
  }
  const escaped = changed.filter((rel) => !allowed.has(rel));
  if (escaped.length > 0) {
    return {
      verdict: "fail",
      errorCode: "CODE_REGRESSION",
      detail: `patch escaped allowed boundary: ${escaped.join(", ")}`,
    };
  }
  return {
    verdict: "pass",
    errorCode: null,
    detail: `actual snapshot diff (${changed.length} changed) within allowed boundary`,
  };
}

function checkCodeTests(template, snapshotDir) {
  const testFile = safeResolve(snapshotDir, template.testFile ?? "");
  if (!testFile || !fs.existsSync(testFile)) {
    return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: "public test file missing" };
  }
  if (typeof template.testFileSha256 === "string" && template.testFileSha256.trim()) {
    let actualHash;
    try {
      actualHash = sha256File(testFile);
    } catch (err) {
      return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: err.message };
    }
    if (actualHash !== template.testFileSha256.trim().toLowerCase()) {
      return {
        verdict: "fail",
        errorCode: "CODE_REGRESSION",
        detail: "public test file digest mismatch (tampered test)",
      };
    }
  }
  const minTests = Number.isInteger(template.minTests) && template.minTests > 0 ? template.minTests : 1;
  return runNodeTests(snapshotDir, [testFile], minTests);
}

// Shared node --test runner (hardened: see the comments below). `files` = explicit test files relative to snapshotDir.
function runNodeTests(snapshotDir, files, minTests, countFiles) {
  const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "achl-tap-"));
  const tapFile = path.join(outDir, "report.tap");
  const xmlFile = path.join(outDir, "report.xml");
  try {
    // --test-isolation=none: the snapshot runs inside the runner process. An early process.exit that happens before
    // the reporter writes its summary leaves no summary => fail. The trusted preload (not from the snapshot) freezes
    // node:assert and node:test before any snapshot module loads. The verdict is read only from the reporter
    // destination file, never from stdout (which snapshot code can write to freely).
    // RESIDUAL (author's call, accepted): the reporter destination file is writable by snapshot code, so code that
    // writes a passing TAP summary there and then calls process.exit (or sets exitCode from an exit handler) still
    // gets a pass. Code in the same process can also always game in-process assertions. The layers only stop
    // accidental or naive early exits; this check is a public smoke gate, not tamper-proof; no promotion decision
    // may rest on code.tests alone.
    const preload = "data:text/javascript;base64," + Buffer.from(CODE_TESTS_PRELOAD).toString("base64");
    try {
      execFileSync(
        process.execPath,
        ["--import", preload, "--test", "--test-isolation=none", "--test-reporter=tap", `--test-reporter-destination=${tapFile}`, ...(countFiles ? ["--test-reporter=junit", `--test-reporter-destination=${xmlFile}`] : []), ...files],
        {
          cwd: snapshotDir,
          env: isolatedSubprocessEnv(),
          shell: false,
          timeout: 5000,
          maxBuffer: 1024 * 1024,
          encoding: "utf8",
          stdio: ["ignore", "ignore", "ignore"],
        },
      );
    } catch {
      return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: "public test failed" };
    }
    let tap = "";
    try {
      tap = fs.readFileSync(tapFile, "utf8");
    } catch {}
    let failed = 0;
    const summary = {};
    for (const line of tap.split(/\r?\n/)) {
      const sm = /^# (tests|pass|fail|cancelled|skipped|todo) (\d+)$/.exec(line);
      if (sm) summary[sm[1]] = Number(sm[2]);
      const t = /^\s*(not )?ok \d+ - (.*)$/.exec(line);
      if (!t) continue;
      if (t[1]) failed++;
    }
    for (const k of ["tests", "pass", "fail", "cancelled", "skipped", "todo"]) {
      if (summary[k] === undefined) {
        return {
          verdict: "fail",
          errorCode: "CODE_TESTS_FILE_LEVEL_ONLY",
          detail: "test run ended without a complete reporter summary (process exited early)",
        };
      }
    }
    // `# pass` counts tests only: a suite's own "ok" line, skipped and todo tests are not passes.
    let passed = summary.pass;
    if (countFiles) {
      // Only tests whose source file is one of the user's test files count (a module the test imports may register more).
      let xml = "";
      try {
        xml = stripXmlComments(fs.readFileSync(xmlFile, "utf8")); // diagnostics could carry a forged <testcase/>
      } catch {}
      const mine = new Set(countFiles.map((f) => fs.realpathSync.native(path.join(snapshotDir, f)).toLowerCase()));
      passed = countOwnPassed(xml, mine);
    }
    const failing = failed !== 0 || summary.fail !== 0 || summary.cancelled !== 0;
    if (!failing && passed === null) return { verdict: "unavailable", errorCode: null, detail: "junit reporter carries no per-test file (Node < 24)" };
    if (failing || passed < minTests) {
      return {
        verdict: "fail",
        errorCode: "CODE_REGRESSION",
        detail: `public tests did not all pass (pass=${passed}, fail=${failed}, minTests=${minTests})`,
      };
    }
    return { verdict: "pass", errorCode: null, detail: `isolated public tests passed (${passed} subtests)` };
  } finally {
    fs.rmSync(outDir, { recursive: true, force: true });
  }
}

// ---- user-side variants (OW5): need only the run's own inputs/outputs, no fixture expected values ----------------

// Linear comment strip (a lazy /<!--[\s\S]*?-->/ rescans to the end for every unterminated "<!--").
function stripXmlComments(x) {
  let o = "";
  let p = 0;
  for (;;) {
    const a = x.indexOf("<!--", p);
    if (a < 0) return o + x.slice(p);
    const e = x.indexOf("-->", a + 4);
    o += x.slice(p, a);
    if (e < 0) return o;
    p = e + 3;
  }
}

const wsNorm = (t) => String(t).replace(/\s+/g, " ").trim();

// Clause headings: a line that is optional decoration (Page n:, #, >, ** / __, "1." / "(a)" numbering) then "Clause <num>",
// the number followed by . : ) whitespace or end of line (not , or ;). NBSP is a space, form feed and CR a line break.
// Returns [{num (lowercased), start, len, text}] where text is the normalised input and len ends after the number.
function clauseHeadings(raw) {
  const text = raw.replace(/\u00a0/g, " ").replace(/\r\n?|\f/g, "\n");
  // Every decoration alternative consumes a distinct, non-overlapping prefix (#+(?!#) is one run), so the match is linear.
  const re = /^[ \t]*(?:(?:Page[ \t]+\d+[ \t]*:|#+(?!#)|>|\*\*|__|\(?[0-9a-z]{1,3}[.)])[ \t]*)*Clause[ \t]+(\w+(?:\.\w+)*(?:\(\w+\))*)(?=[.:)*_\-\u2013\u2014]|[ \t]*$|[ \t]+\S)/gim;
  const heads = [];
  for (const m of text.matchAll(re)) {
    // "Clause 3 shall survive" is body text: after blanks the next char must be an uppercase letter, digit, ( or a quote.
    const rest = text.slice(m.index + m[0].length, m.index + m[0].length + 64).match(/^[ \t]+(\S)/);
    if (rest && !/[A-Z0-9("\u201c\u2013\u2014-]/.test(rest[1])) continue;
    heads.push({ num: m[1].toLowerCase(), start: m.index, len: m[0].length, text });
  }
  return heads;
}

// Inputs of a user run are staged under in/ (see oneshot.ts); the deliverable is memo.json at the root.
function checkLegalPinpointInputs(template, snapshotDir) {
  const fail = (detail) => ({ verdict: "fail", errorCode: "LEGAL_SOURCE", detail });
  const memoPath = safeResolve(snapshotDir, "memo.json");
  if (!memoPath || !fs.existsSync(memoPath)) return fail("memo.json missing");
  let memo;
  const inputs = new Map(); // "in/<name>" -> full path (read lazily, only when cited)
  try {
    memo = JSON.parse(readBoundedUtf8(memoPath));
    for (const f of walkSnapshotFiles(snapshotDir)) if (f.rel.startsWith("in/")) inputs.set(f.rel, f.full);
  } catch {
    return fail("memo.json unreadable");
  }
  const texts = new Map(); // rel -> clause headings of that input (computed once per file)
  const sections = new Map(); // rel + "\0" + clause -> normalised bodies of that clause (computed once per file+clause)
  const citations = memo?.citations;
  if (!Array.isArray(citations) || citations.length === 0) return fail("no citations supplied");
  if (inputs.size === 0) return fail("no input file attached");
  for (const cite of citations) {
    if (!cite || typeof cite !== "object") return fail("malformed citation entry");
    let rel;
    if (cite.source === undefined && inputs.size === 1) rel = [...inputs.keys()][0];
    else if (typeof cite.source === "string") {
      const want = cite.source.replaceAll("\\", "/").replace(/^\.?\/?(?:workspace\/)?/, "");
      rel = [...inputs.keys()].find((k) => k === want || k === `in/${want}`);
    }
    if (!rel) return fail("citation does not name an attached input file");
    if (!texts.has(rel)) {
      try {
        texts.set(rel, clauseHeadings(readBoundedUtf8(inputs.get(rel))));
      } catch {
        return fail("cited input file unreadable");
      }
    }
    const clause = typeof cite.clause === "string" ? wsNorm(cite.clause) : "";
    if (!clause || clause.length > 64) return fail("missing or oversized clause pinpoint");
    // The quote must sit in the cited clause. Headings are whole lines (see clauseHeadings), so an inline
    // "Subject to Clause 5" or a wrapped "Clause 5," line never ends a clause; any section carrying the number may hold the quote.
    const want = clause.replace(/^clause\s+/i, "").replace(/\.$/, "").toLowerCase();
    // ponytail (R3-6, accepted): a wrapped body line that starts "Clause 3" + punctuation/digit/quote/capital is a heading.
    const key = rel + "\0" + want;
    if (!sections.has(key)) {
      const heads = texts.get(rel);
      const b = [];
      for (let n = 0; n < heads.length; n++) if (heads[n].num === want) b.push(wsNorm(heads[n].text.slice(heads[n].start + heads[n].len, heads[n + 1]?.start)));
      sections.set(key, b);
    }
    const bodies = sections.get(key);
    if (bodies.length === 0) return fail("cited clause not found in the input");
    const quote = typeof cite.quote === "string" ? wsNorm(cite.quote) : "";
    // ponytail: page numbers are not resolved (plain-text inputs carry no page markers); clause + verbatim quote pin the location.
    if (quote.length < 12 || !bodies.some((b) => b.includes(quote))) return fail("quote mismatch or too short");
  }
  return { verdict: "pass", errorCode: null, detail: "every citation resolves to an attached input and a verbatim quote" };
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
// "[" or an external (scheme / "//") SYSTEM/PUBLIC literal (the DOCTYPE end is found by a quote-aware forward scan, so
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
        if (e < 0 || /^[\t\n\r ]*(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(t.slice(j + 1, Math.min(e, j + 64)))) return true;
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

// User-run code check. Mapping (documented in the OW5 fix report): the user's inputs live under in/ (re-staged by the
// trusted side); the agent's deliverable tree is everything outside in/. The user's ORIGINAL test files (inputs that
// match node's test-name patterns) are laid over the deliverable tree at their in/-stripped path and run there, so
// `in/add.test.mjs` importing `./add.mjs` exercises the agent's `add.mjs`. Agent-added test files are never run, so
// they cannot count toward minTests. A deliverable copy of a user test file that differs from the original = fail.
const TEST_FILE_RE = /^(?:.*[.\-_]test|test-.*|test)\.[cm]?[jt]s$/;
const isTestFile = (rel) => !/(?:^|\/)node_modules\//.test(rel) && (TEST_FILE_RE.test(rel.slice(rel.lastIndexOf("/") + 1)) || (/(?:^|\/)test\//.test(rel) && /\.[cm]?[jt]s$/.test(rel)));

const PROTECTED_DIR_RE = /(?:^|\/)(?:test|tests|__tests__|fixtures|__fixtures__)\//;

function checkCodeTestsWorkspace(template, snapshotDir) {
  const fail = (detail) => ({ verdict: "fail", errorCode: "CODE_REGRESSION", detail });
  let files;
  try {
    files = walkSnapshotFiles(snapshotDir);
  } catch {
    return fail("snapshot rejected");
  }
  const inputs = files.filter((f) => f.rel.startsWith("in/")).map((f) => ({ rel: f.rel.slice(3), full: f.full }));
  const userTests = inputs.filter((f) => isTestFile(f.rel));
  if (userTests.length === 0) return { verdict: "fail", errorCode: "CODE_NO_TESTS", detail: "no user test files among the inputs" };
  const minTests = Number.isInteger(template.minTests) && template.minTests > 0 ? template.minTests : 1;
  // Protected = the user's test files and anything the inputs keep under a test directory (helpers, fixtures): restaged
  // from the originals, and a deliverable that alters or shadows them fails. Other inputs are the baseline the deliverable patches.
  const isProtected = (rel) => isTestFile(rel) || PROTECTED_DIR_RE.test(rel);
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "achl-ws-"));
  try {
    const put = (rel, buf) => {
      const dest = path.join(work, ...rel.split("/"));
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.writeFileSync(dest, buf);
    };
    try {
      const prot = new Map(inputs.filter((f) => isProtected(f.rel)).map((f) => [f.rel, fs.readFileSync(f.full)]));
      const deliverable = files.filter((f) => !f.rel.startsWith("in/"));
      for (const f of deliverable) {
        const orig = prot.get(f.rel);
        if (orig && !orig.equals(fs.readFileSync(f.full))) return fail("the deliverable alters a user test or its helper");
        for (const p of prot.keys()) if (f.rel.startsWith(p + "/") || p.startsWith(f.rel + "/")) return fail("the deliverable conflicts with a user test path");
      }
      if (!deliverable.some((f) => !isTestFile(f.rel))) return fail("no deliverable file outside in/");
      for (const f of inputs) if (!isProtected(f.rel)) put(f.rel, fs.readFileSync(f.full));
      for (const f of deliverable) put(f.rel, fs.readFileSync(f.full));
      for (const [rel, buf] of prot) put(rel, buf);
    } catch {
      return fail("the deliverable conflicts with the staged inputs");
    }
    const rels = userTests.map((f) => f.rel);
    return runNodeTests(work, rels.map((r) => "./" + r), minTests, rels);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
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

// Code-executing checks run last, web.action (permission-sandboxed, cannot spawn) before code.tests (can leave a
// detached grandchild), so nothing untrusted can mutate the snapshot before a non-executing check reads it.
// Returns indices into `ids`; results stay in request order.
const EXEC_RANK = { "web.action": 1, "web.load": 1, "code.tests": 2, "code.tests_workspace": 2 };
// Passed self-closing testcases whose file is in `mine`; null when the junit has testcases but none carries `file=`
// (Node < 24 emits none), i.e. the count is unavailable rather than 0.
export function countOwnPassed(xml, mine) {
  if (/<testcase\b/.test(xml) && !/\sfile="/.test(xml)) return null;
  let passed = 0;
  // Attributes parsed as name="value" pairs: node's reporter leaves ">" unescaped inside values (e.g. 'a => b').
  // Self-closing only: a failed or skipped test carries a child element.
  for (const m of xml.matchAll(/<testcase\b((?:\s+[\w:.-]+="[^"]*")*)\s*\/>/g)) {
    const raw = /\sfile="([^"]*)"/.exec(m[1]);
    if (!raw) continue;
    // exact inverse of node's attribute escape (& first on the way in, so &amp; is decoded before &quot; on the way out)
    const file = raw[1].replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&amp;", "&").replaceAll("&quot;", '"').replaceAll("&apos;", "'");
    if (mine.has(file.toLowerCase())) passed++;
  }
  return passed;
}

export function executionOrder(ids) {
  return ids
    .map((id, i) => i)
    .sort((a, b) => (EXEC_RANK[ids[a]] ?? 0) - (EXEC_RANK[ids[b]] ?? 0) || a - b);
}

export async function runPublicChecks({
  template = {},
  snapshotDir,
  requiredCheckIds = [],
  env = {},
}) {
  const results = new Array(requiredCheckIds.length);
  const limitations = [];
  const firstIndex = new Map();
  requiredCheckIds.forEach((id, i) => firstIndex.has(id) || firstIndex.set(id, i));
  for (const i of executionOrder(requiredCheckIds)) {
    const checkId = requiredCheckIds[i];
    if (firstIndex.get(checkId) !== i) {
      results[i] = {
        checkId,
        verdict: "fail",
        errorCode: "DUPLICATE_CHECK_ID",
        detail: `duplicate required checkId: ${checkId}`,
      };
      continue;
    }
    let outcome;
    try {
    switch (checkId) {
      case "prof.artifacts":
        outcome = checkProfArtifacts(template, snapshotDir);
        break;
      case "prof.totals":
        outcome = checkProfTotals(template, snapshotDir);
        break;
      case "legal.pinpoint":
        outcome = checkLegalPinpoint(template, snapshotDir);
        break;
      case "office.coverage":
        outcome = checkOfficeCoverage(template, snapshotDir, env);
        break;
      case "office.safety":
        outcome = checkOfficeSafety(snapshotDir, env);
        break;
      case "web.action":
        limitations.push("isolated-subprocess-dom-harness: not a full headless browser render");
        outcome = await checkWebAction(template, snapshotDir, env);
        break;
      case "code.boundary":
        outcome = checkCodeBoundary(template, snapshotDir);
        break;
      case "code.tests":
        outcome = checkCodeTests(template, snapshotDir);
        break;
      case "legal.pinpoint_inputs":
        outcome = checkLegalPinpointInputs(template, snapshotDir);
        break;
      case "web.load":
        limitations.push("isolated-subprocess-dom-harness: not a full headless browser render");
        outcome = checkWebLoad(template, snapshotDir, env);
        break;
      case "code.tests_workspace":
        outcome = checkCodeTestsWorkspace(template, snapshotDir);
        break;
      default:
        outcome = {
          verdict: "fail",
          errorCode: "UNKNOWN_CHECK_ID",
          detail: `unregistered checkId: ${checkId}`,
        };
    }
    } catch {
      // One throwing check makes only that check unavailable; the others still run.
      outcome = { verdict: "unavailable", errorCode: null, detail: "check raised an internal error" };
    }
    results[i] = { checkId, ...outcome };
  }
  return { schema: 1, results, limitations };
}
