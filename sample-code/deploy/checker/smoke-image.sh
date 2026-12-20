#!/bin/sh
# Image smoke test for web.load: runs run-checks.mjs --netns INSIDE the built checker image (the shipped Chromium under
# netns-exec.sh's user+net namespace and seccomp filter) on fixtures that must pass / fail. Exit 1 on any mismatch.
#   docker build -f deploy/Dockerfile.checker -t agent-sample-checker:local --build-context achl=../rust-lightweight-agent/benchmarks/achl .
#   sh deploy/checker/smoke-image.sh agent-sample-checker:local
# (the container is run as the sandbox is created: seccomp unconfined + SYS_ADMIN so `unshare -Urn` works; no network is attached)
IMAGE=${1:-agent-sample-checker:local}
WORK=$(mktemp -d) || exit 1
trap 'rm -rf "$WORK"' EXIT
export MSYS_NO_PATHCONV=1
fail=0
run() { # name expected-verdict html
  d="$WORK/$1"; mkdir -p "$d/src"
  printf '%s' "$3" > "$d/src/index.html"
  printf '{"requiredChecks":["web.load"],"template":{}}' > "$d/input.json"
  tar -cf "$d/snapshot.tar" -C "$d/src" index.html
  vol=$d; command -v cygpath >/dev/null 2>&1 && vol=$(cygpath -m "$d")
  out=$(docker run --rm --network none --security-opt seccomp=unconfined --cap-add SYS_ADMIN -v "$vol":/check "$IMAGE" node /opt/checker/run-checks.mjs --netns 2>&1)
  verdict=$(printf '%s' "$out" | grep -o '"checkId":"web.load","verdict":"[a-z]*"' | grep -o '[a-z]*"$' | tr -d '"')
  if [ "$verdict" = "$2" ]; then echo "ok   $1 -> $verdict"; else echo "FAIL $1: wanted $2, got '$verdict'"; printf '%s\n' "$out" | tail -3; fail=1; fi
}
P='<!doctype html><html><body><div id="a">x</div><script>document.getElementById("a").textContent="ok"</script></body></html>'
run pass pass "$P"
run external-img fail '<!doctype html><html><body><img src="https://example.invalid/x.png"></body></html>'
run infinite-loop fail '<!doctype html><html><body><script>while(true){}</script></body></html>'
run webrtc fail '<!doctype html><html><body><script>var p=new RTCPeerConnection({iceServers:[{urls:"stun:127.0.0.1:9"}]});p.createDataChannel("x");p.createOffer().then(function(o){return p.setLocalDescription(o)})</script></body></html>'
run shared-worker fail '<!doctype html><html><body><script>new SharedWorker(URL.createObjectURL(new Blob(["fetch(\"http://127.0.0.1:9/\")"])))</script></body></html>'
run late-interval fail '<!doctype html><html><body><script>setInterval(function(){fetch("https://example.invalid/x").catch(function(){})},800)</script></body></html>'
run shadow-speculation fail '<!doctype html><html><body><div><template shadowrootmode="closed"><script type="speculationrules">{"prefetch":[{"source":"list","urls":["http://127.0.0.1:9/x"]}]}</script></template></div></body></html>'
exit $fail
