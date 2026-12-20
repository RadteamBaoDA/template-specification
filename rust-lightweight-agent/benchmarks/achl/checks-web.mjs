// Web checks. web.action: HTML tokenizer + a vm-isolated DOM-interaction runner. web.load: a real headless Chromium (see the
// web.load section below). checks.mjs and this file are shipped together (Dockerfile.checker, run-checks.mjs digest).
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import path from "node:path";
import { MAX_FILE_BYTES, isolatedSubprocessEnv, normalizePosixRel, readBoundedUtf8, safeResolve } from "./checks.mjs";

// Runs INSIDE the vm context (its source is passed to the child as a string). Everything the page can reach is
// created here, in the context's own realm, so no outer-realm object (and no outer Function/process) is reachable.
// Only primitives (strings/numbers) cross the boundary. Element text and listeners live in private closure arrays
// (no Map/JSON/prototype methods are used after page code starts), intrinsics are captured first, the element
// accessors are non-configurable, and the prototypes the page could poison are frozen before any page script runs.
function webShim(list) {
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
  const def = (k, v) => defProp(globalThis, k, { value: v });
  const mk = (i, idv) => {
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
    return freeze(el);
  };
  for (let i = 0; i < n; i++) els[i] = mk(i, ids[i]);
  const ready = [];
  const onWin = (type, fn) => {
    if ((type === "DOMContentLoaded" || type === "load") && typeof fn === "function") ready[ready.length] = fn;
  };
  const docObj = {
    getElementById: (id) => { const i = find(S(id)); return i < 0 ? null : els[i]; },
    addEventListener: onWin,
  };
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
const SCRIPT_BODIES_SRC = [tokenizeHtml, decodeEnt, jsScripts].map((f) => f.toString()).join("\n");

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

// ---- web.load: the page runs in a real headless Chromium (playwright-core) -------------------------------------------
// The browser is the parser: nothing here scans markup, CSS or script text. The checker serves the snapshot read-only over
// a loopback HTTP server, opens the entry file and routes EVERY request the page makes. Same-origin snapshot files are
// served; anything else is aborted and fails the verdict. Channels the routing cannot see are closed separately: every
// response carries a CSP (network origin control only: connect-src/default-src 'self', a violation report endpoint on the same
// loopback server counts as a fail, which covers blob/shared workers and WebTransport), SharedWorker/WebRTC/WebTransport
// constructors are stubs that record a violation, WebRTC is pinned to no UDP. Speculation-rules prefetch is NOT covered by the
// CSP ('unsafe-inline' permits inline rules, prefetch is a browser-process navigation fetch): a CDP Preload session counts
// every rule set the browser registers (light DOM, closed shadow roots, declarative shadow DOM, any frame) as a violation.
// Time is virtual (page.clock): after load the clock runs WEB_VIRTUAL_MS forward, so timers, intervals and rAF callbacks
// scheduled up to that horizon fire at once (their requests and errors are observed); idle = no request in flight for
// WEB_SETTLE_MS of real time. KNOWN LIMIT: timers the fake clock does not own run in real time and are only seen inside the
// real quiet window: worker timers, scheduler.postTask delays and CSS animation/transition events.
export const WEB_SETTLE_MS = 500;
export const WEB_CAP_MS = 5000; // real wall-clock cap for load + settle (a blocked main thread fails by it)
export const WEB_VIRTUAL_MS = 30000; // virtual-time horizon: a 25 s poll or a 10 s delayed call is seen (60 s measured: a 10k-particle rAF canvas then misses the wall cap)
export const WEB_LAUNCH_TIMEOUT_MS = 8000; // launch 8 + cap 6 + close 3 stays well inside the runner's 30 s
const WEB_CLOSE_TIMEOUT_MS = 3000;
const WEB_ROUNDS = 3; // clock rounds: a round that issued new requests lets their continuations (timers set in .then) run too
const CSP_PATH = "/__achl_csp";
// Network origin control only (inline script/style/eval stay allowed: agent pages are normal pages). Does NOT stop
// speculation rules ('unsafe-inline' allows them): those are caught through CDP Preload events (see checkWebLoad).
const CSP = `default-src 'self' data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src 'self' data: blob:; worker-src 'self' data: blob:; frame-src 'self' data: blob: about:; report-uri ${CSP_PATH}`;
// Launch flags. --no-sandbox: the checker runs Chromium inside deploy/checker/netns-exec.sh (fresh user+net namespace whose
// seccomp filter forbids new user namespaces), so Chromium's own sandbox cannot start; the checker sandbox (container +
// netns + seccomp + dropped caps) is the security boundary, not the browser. RESIDUAL: a Chromium renderer exploit would run
// with the checker's privileges (uid 1000, empty netns, no caps) inside that sandbox; keep the Chromium pin on a bump cadence.
// The rest turns off every background network feature, makes any name other than 127.0.0.1 unresolvable even if a request were
// not routed, keeps WebRTC off UDP/non-proxied paths and bounds renderer processes (window.open loops).
const CHROMIUM_ARGS = [
  "--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage", "--renderer-process-limit=4",
  "--disable-background-networking", "--disable-component-update", "--disable-sync", "--disable-breakpad",
  "--disable-client-side-phishing-detection", "--safebrowsing-disable-auto-update", "--disable-domain-reliability",
  "--no-pings", "--no-first-run", "--no-default-browser-check", "--dns-prefetch-disable",
  "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
  "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
];
const MIME = {
  ".html": "text/html; charset=utf-8", ".htm": "text/html; charset=utf-8", ".xhtml": "application/xhtml+xml", ".xht": "application/xhtml+xml",
  ".svg": "image/svg+xml", ".xml": "application/xml", ".js": "text/javascript; charset=utf-8", ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8", ".json": "application/json", ".txt": "text/plain; charset=utf-8", ".png": "image/png",
  ".jpg": "image/jpeg", ".jpeg": "image/jpeg", ".gif": "image/gif", ".webp": "image/webp", ".ico": "image/x-icon",
  ".woff": "font/woff", ".woff2": "font/woff2", ".ttf": "font/ttf", ".otf": "font/otf", ".mp3": "audio/mpeg", ".mp4": "video/mp4",
  ".wasm": "application/wasm", ".webmanifest": "application/manifest+json", ".avif": "image/avif", ".webm": "video/webm", ".ogg": "audio/ogg", ".wav": "audio/wav",
};

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const short = (v) => String(v).replace(/\s+/g, " ").slice(0, 160);

// playwright-core is resolved from ACHL_PLAYWRIGHT_CORE (a path to the module directory, for local runs) or else the plain
// module name, which resolves from this file's own node_modules (/opt/checker/node_modules in the checker image).
function loadChromium() {
  const spec = process.env.ACHL_PLAYWRIGHT_CORE;
  return createRequire(import.meta.url)(spec ? path.resolve(spec) : "playwright-core").chromium;
}

// Read-only loopback server over the snapshot. Only regular files inside snapshotDir (no ".." segment, no symlink on the
// way: safeResolve) are served; a refused or missing path is recorded in `log`.
export function serveSnapshot(snapshotDir, log = { refused: [], missing: [], csp: [] }) {
  log.csp ??= [];
  const server = http.createServer((req, res) => {
    const end = (code, msg, extra = {}) => {
      res.writeHead(code, { "Content-Type": "text/plain", "Cache-Control": "no-store", "Content-Security-Policy": CSP, ...extra });
      res.end(msg);
    };
    if (req.method === "POST" && String(req.url) === CSP_PATH) {
      // CSP violation report: any network-origin violation (in any realm, workers included) fails the verdict.
      let body = "";
      req.on("data", (c) => { if (body.length < 4096) body += c; });
      req.on("end", () => {
        let r = {};
        try { r = JSON.parse(body)["csp-report"] ?? {}; } catch {}
        log.csp.push(short(`${r["violated-directive"] ?? "csp"} ${r["blocked-uri"] ?? ""}`));
        res.writeHead(204, { "Cache-Control": "no-store" });
        res.end();
      });
      return;
    }
    if (req.method !== "GET" && req.method !== "HEAD") return end(405, "method not allowed");
    let rel;
    try {
      // The raw request path is decoded and checked here (no URL parser: it would silently fold "/../x" into "/x").
      rel = decodeURIComponent(String(req.url).replace(/[?#].*$/s, ""));
    } catch {
      log.refused.push(String(req.url).slice(0, 120));
      return end(400, "bad path");
    }
    let full = rel.includes("\0") ? null : safeResolve(snapshotDir, rel.replace(/\/+$/, "") === "" ? "index.html" : rel);
    if (full && fs.existsSync(full) && fs.statSync(full).isDirectory()) {
      // /sub -> /sub/ so relative references inside sub/index.html resolve against sub/
      if (!rel.endsWith("/") && rel !== "") return end(301, "moved", { Location: rel.split("/").map(encodeURIComponent).join("/") + "/" });
      full = safeResolve(snapshotDir, rel.replace(/\/+$/, "") + "/index.html");
    }
    if (!full || !normalizePosixRel(rel === "/" ? "index.html" : rel)) {
      log.refused.push(rel.slice(0, 120));
      return end(403, "outside the snapshot");
    }
    let st;
    try {
      st = fs.statSync(full);
    } catch {
      st = null;
    }
    if (!st?.isFile()) {
      log.missing.push(rel.slice(0, 120));
      return end(404, "not found");
    }
    res.writeHead(200, { "Content-Type": MIME[path.extname(full).toLowerCase()] ?? "application/octet-stream", "Content-Length": st.size, "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff", "Content-Security-Policy": CSP });
    if (req.method === "HEAD") return res.end();
    fs.createReadStream(full).on("error", () => res.destroy()).pipe(res);
  });
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => resolve({ server, port: server.address().port, log }));
  });
}

// Runs in every frame before page code. Channels the request routing cannot see are replaced by stubs that record a violation
// (window-only constructors; workers are covered by the CSP): service worker registration (also blocked by the context),
// SharedWorker, WebRTC, WebTransport. Speculation-rules scripts are reported and removed; lazy images and iframes are made
// eager (a load-time resource on a real screen); popups are recorded by the checker (context "page" event).
const WEB_INIT_SCRIPT = `(() => {
  const bad = (what) => { try { window.__achlViolation(what); } catch {} throw new Error(what + " is not available"); };
  const sw = window.ServiceWorkerContainer && ServiceWorkerContainer.prototype;
  if (sw) sw.register = function () { try { window.__achlViolation("service worker registration"); } catch {} return Promise.reject(new Error("service workers are not available")); };
  for (const name of ["SharedWorker", "RTCPeerConnection", "webkitRTCPeerConnection", "WebTransport"]) {
    if (name in window) Object.defineProperty(window, name, { value: function () { bad(name); }, writable: false, configurable: false });
  }
  const fix = (e) => {
    if (e.localName === "script" && String(e.type).toLowerCase() === "speculationrules") { try { window.__achlViolation("speculation rules"); } catch {} e.remove(); }
    else if ((e.localName === "img" || e.localName === "iframe") && e.getAttribute("loading") === "lazy") e.setAttribute("loading", "eager");
  };
  const eager = (n) => { if (n.nodeType === 1) { fix(n); n.querySelectorAll("img,iframe,script").forEach(fix); } };
  new MutationObserver((ms) => { for (const m of ms) { if (m.type === "attributes") eager(m.target); else m.addedNodes.forEach(eager); } })
    .observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ["loading"] });
})();`;

const IDLE_FAIL = `page did not reach idle within ${WEB_CAP_MS} ms`;

async function checkWebLoad(template, snapshotDir, env) {
  if (env.serviceAvailable === false) {
    return { verdict: "unavailable", errorCode: null, detail: "local web check service unavailable" };
  }
  const fail = (detail) => ({ verdict: "fail", errorCode: "WEB_ACTION", detail });
  const unavailable = (e) => ({ verdict: "unavailable", errorCode: null, detail: "headless Chromium unavailable: " + short(e?.message ?? e) });
  const entryFile = String(template.entryFile ?? "index.html");
  const entry = safeResolve(snapshotDir, entryFile);
  if (!entry || !fs.existsSync(entry)) return fail("entry HTML missing");
  let chromium;
  try {
    chromium = loadChromium();
    if (!chromium) throw new Error("no chromium export");
  } catch (e) {
    return { verdict: "unavailable", errorCode: null, detail: "headless Chromium unavailable: playwright-core not installed (" + short(e?.code ?? e?.message) + ")" };
  }
  const { server, port, log } = await serveSnapshot(snapshotDir);
  const origin = `http://127.0.0.1:${port}`;
  let browser;
  let closing = false;
  let lost = false; // the browser process itself went away
  let started = false; // page code may have run: from here on a lost browser is a fail, never "unavailable" (a page could kill it)
  try {
    const external = [];
    const errors = [];
    let crashed = false;
    const pending = new Set();
    let requests = 0;
    let page;
    try {
      browser = await chromium.launch({ headless: true, args: CHROMIUM_ARGS, timeout: WEB_LAUNCH_TIMEOUT_MS });
      browser.on("disconnected", () => { if (!closing) lost = true; });
      const context = await browser.newContext({ serviceWorkers: "block", acceptDownloads: false, viewport: { width: 1280, height: 800 } });
      await context.exposeFunction("__achlViolation", (what) => { external.push(short(what)); });
      await context.addInitScript(WEB_INIT_SCRIPT);
      await context.route("**/*", (route) => {
        const url = route.request().url();
        if (url.startsWith(origin + "/") || /^(?:data|blob|about):/i.test(url)) return route.continue();
        external.push(short(url));
        return route.abort();
      });
      // WebSockets are not covered by request routing: block and record every one (the handler never connects to the server).
      await context.routeWebSocket(/.*/, (ws) => {
        external.push("websocket " + short(ws.url()));
        return ws.close();
      });
      // In flight = request sent, no response headers/finish/failure yet (an unread same-origin fetch body never "finishes").
      context.on("request", (r) => { pending.add(r); requests++; });
      context.on("response", (r) => { pending.delete(r.request()); });
      for (const ev of ["requestfinished", "requestfailed"]) context.on(ev, (r) => { pending.delete(r); });
      page = await context.newPage();
      // Speculation-rules prefetch bypasses routing and CSP: count every rule set the browser registers (any frame/shadow root).
      const cdp = await context.newCDPSession(page);
      cdp.on("Preload.ruleSetUpdated", () => { external.push("speculation rules"); });
      await cdp.send("Preload.enable");
      // Popups are not supported: any extra window is a violation and is closed (its requests are routed like the page's).
      context.on("page", (p) => { if (p !== page) { external.push("popup window"); p.close().catch(() => {}); } });
      page.on("pageerror", (e) => errors.push(short(e?.message ?? e)));
      page.on("crash", () => { crashed = true; });
      // Chromium itself refuses file:, chrome: and similar from an http page (no request is made, even for frames and
      // location changes) and logs this fixed message; that is the only signal there is, so it fails the verdict.
      page.on("console", (m) => { if (m.type() === "error" && /^Not allowed to load local resource: /.test(m.text())) external.push(short(m.text().slice(36))); });
      page.on("dialog", (d) => d.dismiss().catch(() => {}));
      await page.clock.install();
    } catch (e) {
      return unavailable(e);
    }

    started = true;
    const deadline = Date.now() + WEB_CAP_MS;
    const bad = () => crashed || external.length || log.refused.length || log.csp.length;
    const quiet = async () => {
      for (let q = null; ; ) {
        if (bad()) return;
        if (pending.size > 0) q = null;
        else if ((q ??= Date.now()) + WEB_SETTLE_MS <= Date.now()) return;
        if (Date.now() > deadline) throw new Error(IDLE_FAIL);
        await sleep(50);
      }
    };
    let outcome = null; // set only when the page failed to load or settle
    const run = async () => {
      let resp;
      try {
        resp = await page.goto(`${origin}/${entryFile.split("/").map(encodeURIComponent).join("/")}`, { waitUntil: "load", timeout: WEB_CAP_MS });
      } catch (e) {
        throw new Error(/Timeout/.test(e?.message) ? IDLE_FAIL : "navigation failed: " + short(String(e?.message).split("\n")[0]));
      }
      if (!resp || resp.status() !== 200) throw new Error("navigation failed: HTTP " + resp?.status());
      // Virtual time: fire every timer, interval and animation frame scheduled up to the cap, then wait for the network to go
      // quiet; a round that issued new requests runs again so continuations (timers set in a fetch callback) are seen too.
      for (let round = 0; round < WEB_ROUNDS && !bad(); round++) {
        const before = requests;
        // an error thrown by a timer callback comes back as the rejection of runFor: it is the page's uncaught error
        await page.clock.runFor(WEB_VIRTUAL_MS).catch((e) => { if (!crashed && !lost) errors.push(short(String(e?.message).replace(/^clock\.runFor: (Error: )?/, ""))); });
        await quiet();
        if (requests === before) break;
      }
    };
    const body = run().catch((e) => { outcome = short(e?.message ?? e); });
    let timer;
    const capped = new Promise((r) => { timer = setTimeout(() => { outcome ??= IDLE_FAIL; r(); }, WEB_CAP_MS + 1000); });
    await Promise.race([body, capped]);
    clearTimeout(timer);
    await sleep(100); // CSP reports and late page errors are delivered asynchronously

    await env.afterRun?.(browser); // test seam (in-process callers only)
    const frames = (() => { try { return page.frames().map((f) => f.url()); } catch { return []; } })();
    for (const u of frames) if (!(u.startsWith(origin + "/") || /^(?:data|blob|about):/i.test(u))) external.push(short(u) || "blocked navigation");
    if (external.length) return fail("page references a network or external resource: " + external[0]);
    if (log.csp.length) return fail("page references a network or external resource: blocked by CSP: " + log.csp[0]);
    if (log.refused.length) return fail("page requests a path outside the snapshot: " + log.refused[0]);
    if (crashed) return fail("page crashed");
    if (lost || !browser.isConnected()) return fail("browser process exited during the page run");
    if (errors.length) return fail("uncaught error during load: " + errors[0]);
    if (outcome) return fail(outcome);
    const missing = log.missing.filter((m) => m !== "/favicon.ico");
    if (missing.length) return fail("page references a missing local file: " + missing[0]);
    return { verdict: "pass", errorCode: null, detail: "page loaded to idle without errors in headless Chromium" };
  } catch (e) {
    if (!started) return unavailable(e);
    return fail(lost || (browser && !browser.isConnected()) ? "browser process exited during the page run" : "headless Chromium run failed: " + short(e?.message));
  } finally {
    // Never leave the browser behind: close() ends the process (a renderer stuck in a loop does not block the browser
    // process); if it does not return in time the whole runner is killed by run-checks (process group) anyway.
    closing = true;
    await Promise.race([browser?.close().catch(() => {}), sleep(WEB_CLOSE_TIMEOUT_MS)]);
    server.closeAllConnections?.();
    await new Promise((r) => server.close(r));
  }
}

export { checkWebAction, checkWebLoad };
