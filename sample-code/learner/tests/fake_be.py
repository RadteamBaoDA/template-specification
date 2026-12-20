"""Scripted stand-in for the BE internal API (Task 12 routes). Records every request."""
import base64
import io
import json
import tarfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse


def tar_b64(files):
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tar:
        for rel, text in files.items():
            data = text.encode("utf-8")
            info = tarfile.TarInfo(rel)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    return base64.b64encode(buf.getvalue()).decode("ascii")


class FakeBE:
    def __init__(self, token="test-token", study=None, triggers=None, fixtures=None,
                 fail_codes=None, tree_files=None, errors=None, fixer=None, refuse_keys=None):
        self.refuse_keys = refuse_keys or {}  # studyKey -> status that create_study answers
        self.fixer = fixer  # fixer(packageDraft) -> True: a candidate package that cures its fixture
        self.errors = errors or {}
        self.token = token
        self.study = study
        self.triggers_list = triggers or []
        self.fixtures = fixtures or []
        self.fail_codes = fail_codes or {}
        self.tree_files = tree_files or {"systemprompt.md": "edited prompt\n"}
        self.requests = []
        self.patches = []
        self.rollout_bodies = []
        self.candidates = []
        self.evaluations = []
        self._server = None

    def start(self):
        fake = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def _body(self):
                n = int(self.headers.get("Content-Length") or 0)
                return json.loads(self.rfile.read(n) or b"null") if n else None

            def _send(self, status, payload):
                raw = json.dumps(payload).encode("utf-8")
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

            def _route(self, method):
                url = urlparse(self.path)
                body = self._body()
                fake.requests.append((method, url.path))
                if self.headers.get("Authorization") != f"Bearer {fake.token}":
                    return self._send(401, {"error": "unauthorized"})
                if url.path in fake.errors:
                    err = fake.errors[url.path]  # status, or (status, payload)
                    return self._send(*(err if isinstance(err, tuple) else (err, {"error": "scripted"})))
                if method == "GET" and url.path == "/internal/achl/triggers":
                    return self._send(200, fake.triggers_list)
                if method == "POST" and url.path == "/internal/achl/studies":
                    if body["studyKey"] in fake.refuse_keys:
                        return self._send(fake.refuse_keys[body["studyKey"]], {"error": "scripted"})
                    return self._send(200, fake.study)
                if method == "PATCH" and url.path.startswith("/internal/achl/studies/"):
                    fake.patches.append(body["status"])
                    return self._send(200, {"ok": True})
                if method == "GET" and url.path == "/internal/achl/fixtures":
                    split = parse_qs(url.query).get("split", [""])[0]
                    rows = [f for f in fake.fixtures if f["split"] == split]
                    return self._send(200, rows)
                if method == "POST" and url.path == "/internal/achl/rollouts":
                    fid = body["fixtureId"]
                    fake.rollout_bodies.append(body)
                    code = fake.fail_codes.get(fid, "OK")
                    if fake.fixer and body.get("packageDraft") and fake.fixer(body["packageDraft"]):
                        code = "OK"
                    digest = (body.get("releaseDigest") or
                              "sha256:cand-" + ("lesson" if body["packageDraft"].get("lesson") else "plain"))
                    reply = {"verdicts": [], "code": code, "metrics": None, "chargeUsd": 0.01,
                             "packageDigest": digest}
                    if not fid.startswith("h"):  # holdout replies carry no task content
                        reply.update({"usage": {}, "deliverables": {"answer.txt": "Total: 1.00\n"},
                                      "trajectory": "[ACTION] run\n[OBSERVATION] ok\n"})
                    return self._send(200, reply)
                if method == "POST" and url.path == "/internal/achl/editor-sessions":
                    return self._send(200, {"treeTarB64": tar_b64(fake.tree_files),
                                            "text": "<notes>edit</notes>", "chargeUsd": 0.02})
                if method == "POST" and url.path == "/internal/achl/evaluations":
                    fake.evaluations.append(body)
                    return self._send(200, {"id": body["evaluationId"]})
                if method == "POST" and url.path == "/internal/achl/candidates":
                    fake.candidates.append(body)
                    return self._send(200, {"digest": "sha256:x", "status": "review",
                                            "riskClass": "R2"})
                return self._send(404, {"error": "not found"})

            def do_GET(self):
                self._route("GET")

            def do_POST(self):
                self._route("POST")

            def do_PATCH(self):
                self._route("PATCH")

        self._server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self._server.serve_forever, daemon=True).start()
        return f"http://127.0.0.1:{self._server.server_address[1]}"

    def stop(self):
        if self._server is not None:
            self._server.shutdown()
            self._server.server_close()
