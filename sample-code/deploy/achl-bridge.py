#!/usr/bin/env python3
"""ACHL sandbox bridge: TLS line-JSON control channel between the BE and the Rust agent child.

Stdlib only. Never logs frame contents, tokens or grants. One connection at a time.
"""
import argparse, base64, collections, hashlib, hmac, io, json, math, os, shlex, socket, ssl
import stat, subprocess, sys, tarfile, tempfile, threading, time

RPC_ALLOWED = {"prompt", "get_state", "get_context_breakdown", "abort"}
SNAPSHOT_CAP = 50 * 1024 * 1024
CHUNK_RAW = 192 * 1024  # base64 -> 256 KiB
FRAME_LIMIT = 1024 * 1024
BUFFER_CAP = 64 * 1024 * 1024  # ponytail: replay buffer in memory; oldest lines dropped past cap -> replay_gap
# Editor: file tools only (spec D-6). auto-edit allows write/edit without an interactive prompt (bridge refuses
# interaction_response); --untrusted/--no-mcp stop the uploaded workspace from loading .mcp.json, agents or skills.
EDITOR_FLAGS = ["run", "--rpc", "--tools", "read,write,edit,ls,find,grep", "--cwd", "/workspace",
                "--permission-mode", "auto-edit", "--untrusted", "--no-mcp"]
SECRET_DIR = "/home/agent/.achl-secret"  # agent-owned 0700, outside /achl (agent-owned, created at image build time); holds the one-shot env.json
ENV_KEYS = {"achl": ("ACHL_GRANT",), "editor": ("OPENAI_BASE_URL", "OPENAI_API_KEY", "AGENT_MODEL")}


class Refused(Exception):
    pass


def build_snapshot(directory, workspace):
    """Tar of directory; symlinks, non-regular files and paths outside workspace are refused."""
    ws = os.path.realpath(workspace)
    if os.path.islink(directory):
        raise Refused("symlink_refused")
    real = os.path.realpath(directory)
    if real != ws and not real.startswith(ws + os.sep):
        raise Refused("outside_workspace")
    total = 0
    for root, dirs, files in os.walk(real, followlinks=False):
        for n in dirs + files:
            p = os.path.join(root, n)
            st = os.lstat(p)
            if stat.S_ISLNK(st.st_mode):
                raise Refused("symlink_refused")
            if stat.S_ISREG(st.st_mode):
                total += st.st_size
            elif not stat.S_ISDIR(st.st_mode):
                raise Refused("special_file_refused")
        if total > SNAPSHOT_CAP:
            raise Refused("too_large")

    def flt(ti):  # re-check at add time: refuses a link swapped in after the walk
        if ti.issym() or ti.islnk() or not (ti.isreg() or ti.isdir()):
            raise Refused("symlink_refused")
        ti.uid = ti.gid = 0
        ti.uname = ti.gname = ""
        return ti

    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tf:
        tf.add(real, arcname=".", filter=flt)
    data = buf.getvalue()
    if len(data) > SNAPSHOT_CAP:
        raise Refused("too_large")
    return data


class Bridge:
    def __init__(self, token, achl_dir, workspace, agent_cmd, secret_dir=SECRET_DIR):
        self.token = token
        self.achl_dir = achl_dir
        self.secret_dir = secret_dir
        self.workspace = workspace
        self.agent_cmd = agent_cmd  # list or None (production)
        self.lock = threading.Lock()
        self.child = None
        self.lease = None
        self.seq = 0
        self.buf = collections.deque()  # (seq, bytes_line)
        self.buf_bytes = 0
        self.first_seq = 1
        self.conn = None  # live connection file
        self.conn_sock = None

    # --- output to the connected BE (call with lock held) ---
    def _send(self, f, obj):
        f.write((json.dumps(obj, separators=(",", ":")) + "\n").encode())
        f.flush()

    def _emit(self, kind, **kw):
        with self.lock:
            self.seq += 1
            frame = {"seq": self.seq, "kind": kind, **kw}
            line = (json.dumps(frame, separators=(",", ":")) + "\n").encode()
            self.buf.append((self.seq, line))
            self.buf_bytes += len(line)
            while self.buf_bytes > BUFFER_CAP and len(self.buf) > 1:
                s, l = self.buf.popleft()
                self.buf_bytes -= len(l)
                self.first_seq = s + 1
            if self.conn:
                try:
                    self.conn.write(line)
                    self.conn.flush()
                except Exception:
                    self._drop_conn()

    def _drop_conn(self):
        c, s = self.conn, self.conn_sock
        self.conn = self.conn_sock = None
        for x in (c, s):
            try:
                x and x.close()
            except Exception:
                pass

    def _reply(self, f, obj):
        with self.lock:
            if self.conn is f:
                self._send(f, obj)

    # --- child ---
    def _pump(self, child):
        for raw in child.stdout:
            self._emit("stdout", line=raw.decode("utf-8", "replace").rstrip("\r\n"))
        self._emit("exit", code=child.wait())

    def _kill_child(self):
        c = self.child
        if c and c.poll() is None:
            c.terminate()
            try:
                c.wait(3)
            except subprocess.TimeoutExpired:
                c.kill()

    def _lease_watch(self, child, expires):
        while child.poll() is None:
            if time.time() >= expires:
                self._kill_child()
                return
            time.sleep(0.1)

    def command(self, mode):
        if self.agent_cmd:
            return list(self.agent_cmd)
        if mode == "achl":
            asg, pkg = os.path.join(self.achl_dir, "assignment.json"), os.path.join(self.achl_dir, "package")
            if not (os.path.isfile(asg) and os.path.isdir(pkg)):
                raise Refused("assignment_missing")
            return ["rust-lightweight-agent", "run", "--rpc", "--achl-assignment", asg, "--achl-package", pkg,
                    "--cwd", "/workspace"]  # ACHL mode rejects any other flag; the binary itself forces no-MCP/untrusted
        return ["rust-lightweight-agent"] + EDITOR_FLAGS

    def launch(self, mode, expires):
        if mode not in ENV_KEYS:
            raise Refused("bad_mode")
        if self.child is not None:
            raise Refused("already_launched")
        if isinstance(expires, bool) or not isinstance(expires, (int, float)) or not math.isfinite(expires) or expires <= time.time():
            raise Refused("bad_lease")
        env_path = os.path.join(self.secret_dir, "env.json")
        try:
            with open(env_path, "r", encoding="utf-8") as fh:
                raw = json.load(fh)
        except Exception:
            raise Refused("env_missing")
        finally:
            try:
                os.remove(env_path)
            except OSError:
                pass
        env = {"PATH": os.environ.get("PATH", "/usr/local/bin:/usr/bin:/bin"), "HOME": os.environ.get("HOME", "/home/agent")}
        for k in ENV_KEYS[mode]:
            if isinstance(raw.get(k), str):
                env[k] = raw[k]
        cmd = self.command(mode)
        self.child = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                      env=env, cwd=self.workspace if os.path.isdir(self.workspace) else None)
        self.lease = expires
        threading.Thread(target=self._pump, args=(self.child,), daemon=True).start()
        threading.Thread(target=self._lease_watch, args=(self.child, float(expires)), daemon=True).start()

    def rpc(self, command):
        t = command.get("type") if isinstance(command, dict) else None
        if t not in RPC_ALLOWED:
            return {"kind": "refused", "type": t if isinstance(t, str) else None}
        if self.child is None or self.child.poll() is not None:
            return {"kind": "error", "code": "not_running"}
        try:
            self.child.stdin.write((json.dumps(command, separators=(",", ":")) + "\n").encode())
            self.child.stdin.flush()
        except OSError:
            return {"kind": "error", "code": "not_running"}
        return None

    def snapshot(self, f, directory):
        try:
            data = build_snapshot(directory, self.workspace)
        except Refused as e:
            self._reply(f, {"kind": "error", "code": str(e)})
            return
        except OSError:
            self._reply(f, {"kind": "error", "code": "snapshot_failed"})
            return
        for i, off in enumerate(range(0, len(data), CHUNK_RAW)):
            self._reply(f, {"kind": "snapshot_chunk", "index": i, "data": base64.b64encode(data[off:off + CHUNK_RAW]).decode()})
        self._reply(f, {"kind": "snapshot_end", "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)})

    # --- connection ---
    def handle(self, sock):
        f = sock.makefile("rwb", buffering=0)
        sock.settimeout(10)
        try:
            first = json.loads(f.readline(FRAME_LIMIT) or b"null")
        except Exception:
            return sock.close()
        if not (isinstance(first, dict) and first.get("op") == "auth" and isinstance(first.get("token"), str)
                and hmac.compare_digest(first["token"].encode(), self.token.encode())):
            return sock.close()
        sock.settimeout(None)
        resume = first.get("resumeAfter", 0)
        resume = resume if isinstance(resume, int) else 0
        with self.lock:
            self._drop_conn()  # one connection at a time: newest wins
            self._send(f, {"kind": "auth_ok"})  # client counts the session as up only after this frame
            if resume + 1 < self.first_seq:
                self._send(f, {"kind": "error", "code": "replay_gap"})
                sock.close()
                return
            self.conn, self.conn_sock = f, sock
            try:
                for s, line in self.buf:
                    if s > resume:
                        f.write(line)
                f.flush()
            except Exception:
                self._drop_conn()
                return
        try:
            while True:
                line = f.readline(FRAME_LIMIT)
                if not line or not line.endswith(b"\n"):
                    break
                self._dispatch(f, json.loads(line))
        except Exception:
            pass
        finally:
            with self.lock:
                if self.conn is f:
                    self._drop_conn()

    def _dispatch(self, f, m):
        op = m.get("op") if isinstance(m, dict) else None
        if op == "launch":
            try:
                self.launch(m.get("mode"), m.get("leaseExpiresAt"))
            except Refused as e:
                self._reply(f, {"kind": "error", "code": str(e)})
        elif op == "rpc":
            r = self.rpc(m.get("command"))
            if r:
                self._reply(f, r)
        elif op == "snapshot":
            self.snapshot(f, m.get("dir") if isinstance(m.get("dir"), str) else "")
        elif op == "kill":
            self._kill_child()


def agent_cmd_override(environ):
    """Test hook: honoured only when ACHL_BRIDGE_TEST=1 (the image never sets it)."""
    cmd = environ.get("ACHL_BRIDGE_AGENT_CMD")
    return shlex.split(cmd) if cmd and environ.get("ACHL_BRIDGE_TEST") == "1" else None


def self_test():
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(os.path.join(d, "out"))
        with open(os.path.join(d, "out", "a.txt"), "w") as fh:
            fh.write("x")
        with tarfile.open(fileobj=io.BytesIO(build_snapshot(os.path.join(d, "out"), d))) as tf:
            assert "./a.txt" in tf.getnames()
    assert Bridge("t", "/nonexistent", "/workspace", None).rpc({"type": "shutdown"})["kind"] == "refused"
    print("ok")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--listen", default="0.0.0.0:8080")
    ap.add_argument("--tls-cert")
    ap.add_argument("--tls-key")
    ap.add_argument("--token-file")
    ap.add_argument("--achl-dir", default="/achl")
    ap.add_argument("--workspace", default="/workspace")
    ap.add_argument("--secret-dir", default=SECRET_DIR)
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    with open(a.token_file) as fh:
        token = fh.read().strip()
    br = Bridge(token, a.achl_dir, a.workspace, agent_cmd_override(os.environ), a.secret_dir)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.load_cert_chain(a.tls_cert, a.tls_key)
    host, _, port = a.listen.rpartition(":")
    srv = socket.create_server((host, int(port)))
    print("listening %d" % srv.getsockname()[1], flush=True)
    while True:
        s, _ = srv.accept()
        try:
            s.settimeout(10)
            s = ctx.wrap_socket(s, server_side=True)
        except Exception:
            s.close()
            continue
        threading.Thread(target=br.handle, args=(s,), daemon=True).start()


if __name__ == "__main__":
    main()
