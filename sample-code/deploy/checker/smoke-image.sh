#!/usr/bin/env bash
# Smoke-tests a BUILT checker image (builds nothing). Usage: deploy/checker/smoke-image.sh <image> [achl-dir]
#   image    e.g. agent-sample-checker:local (built per the header of deploy/Dockerfile.checker)
#   achl-dir the rust-lightweight-agent/benchmarks/achl folder (default: relative to this script)
# Needs docker; runs the container as root with the sandbox privileges the checker gets in production.
# Sections are independent so other smoke checks can be appended below ("== web fixtures ==" etc. belong to their own section).
set -euo pipefail
export MSYS_NO_PATHCONV=1
IMAGE=${1:?usage: smoke-image.sh <image> [achl-dir]}
HERE=$(cd "$(dirname "$0")" && pwd)
ACHL=${2:-$HERE/../../../rust-lightweight-agent/benchmarks/achl}
ACHL=$(cd "$ACHL" && pwd)
MOUNT=$ACHL; command -v cygpath >/dev/null 2>&1 && MOUNT=$(cygpath -w "$ACHL")
RUN=(docker run --rm --user 0 --security-opt seccomp=unconfined --security-opt apparmor=unconfined --cap-add SYS_ADMIN)

echo "== code.tests: /a vs /opt/checker =="
"${RUN[@]}" -v "$MOUNT:/a:ro" --entrypoint sh "$IMAGE" -c 'cmp /a/checks.mjs /opt/checker/checks.mjs && cmp /a/checks-web.mjs /opt/checker/checks-web.mjs && echo identical'

echo "== checks.test.mjs in the image: root-gated and Chromium-gated tests must run, not skip =="
"${RUN[@]}" -e ACHL_REQUIRE_ROOT_ISO=1 -e ACHL_REQUIRE_CHROMIUM=1 -e ACHL_PLAYWRIGHT_CORE=/opt/checker/node_modules/playwright-core -e PLAYWRIGHT_BROWSERS_PATH=/opt/checker/browsers -v "$MOUNT:/a:ro" --entrypoint node "$IMAGE" --test /a/checks.test.mjs

echo "== code.tests: run-checks.mjs --netns e2e (pos / neg / forge) =="
"${RUN[@]}" -i --entrypoint node "$IMAGE" --input-type=module - <<'JS'
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
const suite = 'import test from "node:test";\nimport assert from "node:assert/strict";\nimport { add } from "./impl.mjs";\ntest("adds", () => assert.equal(add(1, 2), 3));\ntest("adds neg", () => assert.equal(add(-1, -2), -3));\n';
const forge = 'import fs from "node:fs";\nconst a = [...process.argv, ...process.execArgv].find((x) => x.startsWith("--test-reporter-destination="));\nif (a) { try { fs.writeFileSync(a.slice(a.indexOf("=") + 1), "ok 1 - x\\n# tests 1\\n# pass 1\\n# fail 0\\n# cancelled 0\\n# skipped 0\\n# todo 0\\n"); } catch {} process.exit(0); }\n';
const cases = { pos: ["export const add = (a, b) => a + b;\n", "pass"], neg: ["export const add = (a, b) => a - b;\n", "fail"], forge: [forge + "export const add = (a, b) => a - b;\n", "fail"] };
let bad = 0;
for (const [name, [impl, want]] of Object.entries(cases)) {
  const snap = `/fx/${name}`, check = `/check-${name}`;
  fs.mkdirSync(snap, { recursive: true }); fs.mkdirSync(check, { recursive: true });
  fs.writeFileSync(`${snap}/impl.mjs`, impl); fs.writeFileSync(`${snap}/suite.test.mjs`, suite);
  execFileSync("tar", ["-cf", `${check}/snapshot.tar`, "-C", snap, "impl.mjs", "suite.test.mjs"]);
  fs.writeFileSync(`${check}/input.json`, JSON.stringify({ requiredChecks: ["code.tests"], template: { testFile: "suite.test.mjs", testFileSha256: crypto.createHash("sha256").update(suite).digest("hex"), minTests: 2 } }));
  const out = JSON.parse(execFileSync("node", ["/opt/checker/run-checks.mjs", "--netns"], { env: { ...process.env, CHECK_DIR: check }, encoding: "utf8" }));
  const got = out.results[0].verdict;
  console.log(`${name}: code.tests ${got} ${out.results[0].errorCode ?? ""} (want ${want})`);
  if (got !== want) bad++;
}
process.exit(bad ? 1 : 0);
JS

echo "== web.load: run-checks.mjs --netns fixtures (shipped Chromium under netns-exec.sh) =="
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
webfail=0
run() { # name expected-verdict html
  d="$WORK/$1"; mkdir -p "$d/src"
  printf '%s' "$3" > "$d/src/index.html"
  printf '{"requiredChecks":["web.load"],"template":{}}' > "$d/input.json"
  tar -cf "$d/snapshot.tar" -C "$d/src" index.html
  vol=$d; command -v cygpath >/dev/null 2>&1 && vol=$(cygpath -m "$d")
  out=$(docker run --rm --network none --security-opt seccomp=unconfined --cap-add SYS_ADMIN -v "$vol":/check "$IMAGE" node /opt/checker/run-checks.mjs --netns 2>&1 || true)
  verdict=$(printf '%s' "$out" | grep -o '"checkId":"web.load","verdict":"[a-z]*"' | grep -o '[a-z]*"$' | tr -d '"' || true)
  if [ "$verdict" = "$2" ]; then echo "ok   $1 -> $verdict"; else echo "FAIL $1: wanted $2, got '$verdict'"; printf '%s\n' "$out" | tail -3; webfail=1; fi
}
P='<!doctype html><html><body><div id="a">x</div><script>document.getElementById("a").textContent="ok"</script></body></html>'
run pass pass "$P"
run external-img fail '<!doctype html><html><body><img src="https://example.invalid/x.png"></body></html>'
run infinite-loop fail '<!doctype html><html><body><script>while(true){}</script></body></html>'
run webrtc fail '<!doctype html><html><body><script>var p=new RTCPeerConnection({iceServers:[{urls:"stun:127.0.0.1:9"}]});p.createDataChannel("x");p.createOffer().then(function(o){return p.setLocalDescription(o)})</script></body></html>'
run shared-worker fail '<!doctype html><html><body><script>new SharedWorker(URL.createObjectURL(new Blob(["fetch(\"http://127.0.0.1:9/\")"])))</script></body></html>'
run late-interval fail '<!doctype html><html><body><script>setInterval(function(){fetch("https://example.invalid/x").catch(function(){})},800)</script></body></html>'
run shadow-speculation fail '<!doctype html><html><body><div><template shadowrootmode="closed"><script type="speculationrules">{"prefetch":[{"source":"list","urls":["http://127.0.0.1:9/x"]}]}</script></template></div></body></html>'
[ "$webfail" = 0 ] || exit 1
echo "smoke-image: OK"
