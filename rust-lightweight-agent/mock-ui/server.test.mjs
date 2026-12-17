import test, { after } from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import net from "node:net";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createSandboxServer, validateRepoRequest, confinedChild } from "./server.mjs";

async function withSrv(opts, fn) {
  const srv = createSandboxServer({ port: 0, sandboxMode: "local", ...opts });
  const { port, host } = await srv.listen();
  try {
    await fn({ srv, port, host, base: `http://127.0.0.1:${port}`, auth: { headers: { Authorization: `Bearer ${srv.token}` } } });
  } finally {
    await srv.close();
  }
}

function rawGet(port, headers, path = "/api/status") {
  return new Promise((resolve, reject) => {
    const r = http.request({ host: "127.0.0.1", port, path, headers }, (res) => {
      res.resume();
      resolve(res.statusCode);
    });
    r.on("error", reject);
    r.end();
  });
}

// Resolves the status code, or "closed" when the server drops the connection before answering.
function rawPost(port, p, authorization, body) {
  return new Promise((resolve) => {
    const r = http.request(
      {
        host: "127.0.0.1",
        port,
        path: p,
        method: "POST",
        headers: { Authorization: authorization, "Content-Type": "application/json", "Content-Length": Buffer.byteLength(body) },
      },
      (res) => {
        res.resume();
        resolve(res.statusCode);
      },
    );
    r.on("error", () => resolve("closed"));
    r.end(body);
  });
}

function upgrade(port, query, origin, host = `127.0.0.1:${port}`) {
  return new Promise((resolve) => {
    const s = net.connect(port, "127.0.0.1", () => {
      s.write(
        [
          `GET /ws${query} HTTP/1.1`,
          `Host: ${host}`,
          ...(origin ? [`Origin: ${origin}`] : []),
          "Upgrade: websocket",
          "Connection: Upgrade",
          "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==",
          "Sec-WebSocket-Version: 13",
          "",
          "",
        ].join("\r\n"),
      );
    });
    s.once("data", (d) => {
      s.destroy();
      resolve(d.toString().split("\r\n")[0]);
    });
    s.on("close", () => resolve(""));
  });
}

test("binds loopback by default", () =>
  withSrv({}, async ({ host }) => assert.equal(host, "127.0.0.1")));

test("api requires token", () =>
  withSrv({}, async ({ base, auth }) => {
    assert.equal((await fetch(`${base}/api/status`)).status, 401);
    assert.equal((await fetch(`${base}/api/status`, auth)).status, 200);
  }));

test("token compare rejects wrong token of equal length", () =>
  withSrv({}, async ({ base, srv }) => {
    const bad = "0".repeat(srv.token.length);
    const r = await fetch(`${base}/api/status`, { headers: { Authorization: `Bearer ${bad}` } });
    assert.equal(r.status, 401);
  }));

test("rejects foreign Origin even with token", () =>
  withSrv({}, async ({ base, srv }) => {
    const r = await fetch(`${base}/api/status`, {
      headers: { Authorization: `Bearer ${srv.token}`, Origin: "http://evil.example" },
    });
    assert.equal(r.status, 403);
  }));

test("rejects foreign Host (DNS rebinding)", () =>
  withSrv({}, async ({ port, srv }) => {
    const st = await rawGet(port, { Host: `evil.example:${port}`, Authorization: `Bearer ${srv.token}` });
    assert.equal(st, 403);
  }));

test("mock-llm requires token as bearer or x-api-key", () =>
  withSrv({}, async ({ base, srv }) => {
    const post = (path, headers) =>
      fetch(`${base}${path}`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...headers },
        body: JSON.stringify({ messages: [{ role: "user", content: "hi" }], model: "m" }),
      }).then(async (r) => {
        await r.text();
        return r.status;
      });
    assert.equal(await post("/mock-llm/v1/chat/completions", {}), 401);
    assert.equal(await post("/mock-llm/v1/chat/completions", { Authorization: `Bearer ${srv.llmToken}` }), 200);
    assert.equal(await post("/mock-llm/v1/messages", { "x-api-key": srv.llmToken }), 200);
  }));

test("index embeds token meta on loopback bind only with token", () =>
  withSrv({}, async ({ base, srv }) => {
    assert.equal((await fetch(`${base}/`)).status, 401);
    const r = await fetch(`${base}/?token=${srv.token}`);
    assert.equal(r.status, 200);
    assert.ok((await r.text()).includes(`content="${srv.token}"`));
  }));

test("ws upgrade needs token and allowed origin", () =>
  withSrv({}, async ({ port, srv }) => {
    assert.match(await upgrade(port, ""), /^HTTP\/1\.1 401/);
    assert.match(await upgrade(port, `?token=${srv.token}`, `http://127.0.0.1:${port}`), /^HTTP\/1\.1 101/);
  }));

test("ws_rejects_other_localhost_origin", () =>
  withSrv({}, async ({ port, srv }) => {
    assert.match(await upgrade(port, `?token=${srv.token}`, "http://localhost:9999"), /^HTTP\/1\.1 403/);
  }));

test("non-loopback bind requires token for index", () =>
  withSrv({ bindHost: "0.0.0.0" }, async ({ base, srv }) => {
    assert.equal((await fetch(`${base}/`)).status, 401);
    assert.equal((await fetch(`${base}/?token=${srv.token}`)).status, 200);
  }));

test("malformed Host does not crash: http answers and server stays up", () =>
  withSrv({}, async ({ base, port, auth }) => {
    const st = await rawGet(port, { Host: "a b", Authorization: auth.headers.Authorization });
    assert.ok(st >= 400 && st < 500, `expected 4xx, got ${st}`);
    assert.equal((await fetch(`${base}/api/status`, auth)).status, 200);
  }));

test("malformed Host does not crash: ws upgrade answers and server stays up", () =>
  withSrv({}, async ({ port, base, srv, auth }) => {
    assert.match(await upgrade(port, `?token=${srv.token}`, undefined, "a b"), /^HTTP\/1\.1 (400|403)/);
    assert.equal((await fetch(`${base}/api/status`, auth)).status, 200);
  }));

test("x-api-key is not accepted on /api/*", () =>
  withSrv({}, async ({ base, srv }) => {
    assert.equal((await fetch(`${base}/api/status`, { headers: { "x-api-key": srv.token } })).status, 401);
  }));

test("?token= is not accepted on /api/*", () =>
  withSrv({}, async ({ base, srv }) => {
    assert.equal((await fetch(`${base}/api/status?token=${srv.token}`)).status, 401);
  }));

test("llmToken is separate and only valid on /mock-llm/*", () =>
  withSrv({}, async ({ base, port, srv }) => {
    const L = srv.llmToken;
    assert.notEqual(L, srv.token);
    assert.equal((await fetch(`${base}/api/status`, { headers: { Authorization: `Bearer ${L}` } })).status, 401);
    assert.equal((await fetch(`${base}/?token=${L}`)).status, 401);
    assert.match(await upgrade(port, `?token=${L}`, `http://127.0.0.1:${port}`), /^HTTP\/1\.1 40[13]/);
    const post = (path, headers) =>
      fetch(`${base}${path}`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...headers },
        body: JSON.stringify({ messages: [{ role: "user", content: "hi" }], model: "m" }),
      }).then(async (r) => (await r.text(), r.status));
    assert.equal(await post("/mock-llm/v1/chat/completions", { Authorization: `Bearer ${L}` }), 200);
    assert.equal(await post("/mock-llm/v1/messages", { "x-api-key": L }), 200);
    assert.equal(await post("/mock-llm/v1/chat/completions", { Authorization: `Bearer ${srv.token}` }), 401);
  }));

// ---------------------------------------------------------------------------
// Repo request validation, confined paths, workspace files.
// All filesystem fixtures live in a temp dir; demo-workspace is never written.
// ---------------------------------------------------------------------------

const root = fs.mkdtempSync(path.join(os.tmpdir(), "rla-confine-"));
const outside = fs.mkdtempSync(path.join(os.tmpdir(), "rla-outside-"));
fs.writeFileSync(path.join(outside, "secret.txt"), "secret");
after(() => {
  fs.rmSync(root, { recursive: true, force: true });
  fs.rmSync(outside, { recursive: true, force: true });
});

// Directory link kind that works unprivileged on this platform: junction on Windows, symlink elsewhere.
const DIR_LINK = process.platform === "win32" ? "junction" : "dir";

const postJson = (base, p, auth, body) =>
  fetch(`${base}${p}`, { method: "POST", headers: { ...auth.headers, "Content-Type": "application/json" }, body: JSON.stringify(body) });

test("validateRepoRequest rejects option and non-https urls", () => {
  for (const repoUrl of ["--upload-pack=touch /tmp/x", "file:///etc", "ext::sh -c id", "git@github.com:a/b", "https://"])
    assert.throws(() => validateRepoRequest({ repoUrl }), { status: 400 });
});
test("validateRepoRequest rejects bad branch", () => {
  for (const branch of ["-x", "a..b", "a b", "x;rm"]) assert.throws(() => validateRepoRequest({ repoUrl: "https://h/o/r", branch }), { status: 400 });
});
test("validateRepoRequest branch edge cases", () => {
  for (const branch of ["-x", "a..b", "a//b", "feat/", "x.lock", "a/.b", "a b", "x;rm"])
    assert.throws(() => validateRepoRequest({ repoUrl: "https://h/o/r", branch }), { status: 400 }, branch);
  for (const branch of ["main", "feat/x-1", "release-1.2"])
    assert.equal(validateRepoRequest({ repoUrl: "https://h/o/r", branch }).branch, branch);
});
test("validateRepoRequest rejects non-boolean flags", () => {
  assert.throws(() => validateRepoRequest({ repoUrl: "https://h/o/r", forceReindex: "yes" }), { status: 400 });
  assert.throws(() => validateRepoRequest({ repoUrl: "https://h/o/r", indexWithGraphify: 1 }), { status: 400 });
});
test("validateRepoRequest rejects unknown keys", () => {
  for (const k of ["uvxCmd", "graphifyPackage", "workspacesDir"]) assert.throws(() => validateRepoRequest({ repoUrl: "https://h/o/r", [k]: "x" }), /unknown field/);
});
test("validateRepoRequest accepts a good request and passes the normalized URL", () => {
  assert.deepEqual(validateRepoRequest({ repoUrl: "https://H.Example/o/r", branch: "feat/x-1", indexWithGraphify: false }), {
    repoUrl: "https://h.example/o/r", branch: "feat/x-1", indexWithGraphify: false, forceReindex: false,
  });
});
test("confinedChild refuses traversal", () => {
  for (const n of ["..", ".", "../x", "a/b", ".git"]) assert.throws(() => confinedChild(root, n), { status: 400 });
  assert.equal(confinedChild(root, "o-r"), path.join(fs.realpathSync(root), "o-r"));
});
test("confinedChild refuses symlink leaving root", { skip: process.platform === "win32" }, () => {
  fs.symlinkSync(outside, path.join(root, "evil-sym"), "dir");
  assert.throws(() => confinedChild(root, "evil-sym"), { status: 400 });
});
test("confinedChild refuses junction leaving root (Windows)", { skip: process.platform !== "win32" }, () => {
  fs.symlinkSync(outside, path.join(root, "evil-junc"), "junction");
  assert.throws(() => confinedChild(root, "evil-junc"), { status: 400 });
});
test("confinedChild refuses dangling link with 400, not a 500 leak", () => {
  fs.symlinkSync(path.join(outside, "missing-target"), path.join(root, "dangling"), DIR_LINK);
  assert.throws(() => confinedChild(root, "dangling"), (err) => err.status === 400 && !/missing-target/.test(err.message));
});
test("POST /api/repo/prepare with injected url returns 400", () =>
  withSrv({}, async ({ base, auth }) => {
    assert.equal((await postJson(base, "/api/repo/prepare", auth, { repoUrl: "--upload-pack=x" })).status, 400);
    assert.equal((await postJson(base, "/api/repo/prepare", auth, { repoUrl: "https://h/o/r", uvxCmd: "calc" })).status, 400);
  }));
test("POST /api/sandbox/start rejects unknown keys", () =>
  withSrv({}, async ({ base, auth }) => {
    assert.equal((await postJson(base, "/api/sandbox/start", auth, { workspacesDir: "/" })).status, 400);
  }));
test("POST /api/sandbox/start rejects wrong field types", () =>
  withSrv({}, async ({ base, auth }) => {
    assert.equal((await postJson(base, "/api/sandbox/start", auth, { repoUrl: {} })).status, 400);
    assert.equal((await postJson(base, "/api/sandbox/start", auth, { indexWithGraphify: "yes" })).status, 400);
    assert.equal((await postJson(base, "/api/sandbox/start", auth, { temperature: ["0.2"] })).status, 400);
  }));

test("oversize JSON body gets 413 (or a closed connection) and the server keeps answering", () =>
  withSrv({}, async ({ base, port, auth }) => {
    const st = await rawPost(port, "/api/sandbox/start", auth.headers.Authorization, JSON.stringify({ repoUrl: "x".repeat(6 * 1024 * 1024) }));
    assert.ok(st === 413 || st === "closed", `got ${st}`);
    assert.equal((await fetch(`${base}/api/status`, auth)).status, 200);
  }));
test("malformed JSON body gets 400", () =>
  withSrv({}, async ({ port, auth }) => {
    assert.equal(await rawPost(port, "/api/sandbox/start", auth.headers.Authorization, "{not json"), 400);
  }));

test("workspace file read: allowed and traversal refused", () => {
  const ws = fs.mkdtempSync(path.join(os.tmpdir(), "rla-ws-"));
  fs.writeFileSync(path.join(ws, "hello.txt"), "hi");
  return withSrv({ fallbackWorkspaceDir: ws }, async ({ base, auth }) => {
    const get = (p) => fetch(`${base}/api/workspace/file?path=${encodeURIComponent(p)}`, auth);
    assert.equal((await get("hello.txt")).status, 200);
    assert.equal((await get("../secret.txt")).status, 403);
  });
});
test("workspace file read: file names starting with '..' are not traversal", () => {
  const ws = fs.mkdtempSync(path.join(os.tmpdir(), "rla-ws-"));
  fs.writeFileSync(path.join(ws, "..notes.txt"), "ok");
  return withSrv({ fallbackWorkspaceDir: ws }, async ({ base, auth }) => {
    assert.equal((await fetch(`${base}/api/workspace/file?path=${encodeURIComponent("..notes.txt")}`, auth)).status, 200);
  });
});
test("workspace file read refuses symlink or junction escape", () => {
  const ws = fs.mkdtempSync(path.join(os.tmpdir(), "rla-ws-"));
  fs.symlinkSync(outside, path.join(ws, "zz-link"), DIR_LINK);
  return withSrv({ fallbackWorkspaceDir: ws }, async ({ base, auth }) => {
    const r = await fetch(`${base}/api/workspace/file?path=${encodeURIComponent("zz-link/secret.txt")}`, auth);
    assert.equal(r.status, 403);
  });
});
test("workspace file read with missing workspace dir answers 404 without the path", () => {
  const missing = path.join(root, "no-such-ws");
  return withSrv({ fallbackWorkspaceDir: missing }, async ({ base, auth }) => {
    const r = await fetch(`${base}/api/workspace/file?path=a.txt`, auth);
    const body = await r.text();
    assert.equal(r.status, 404);
    assert.ok(!body.includes(root), "response must not leak the workspace path");
  });
});
