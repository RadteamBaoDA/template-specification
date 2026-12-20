import base64, hashlib, importlib.util, io, json, os, shutil, socket, ssl, subprocess, sys, tarfile, tempfile, time, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
CERTS = os.path.join(HERE, "..", "tests", "fixtures", "certs")
BRIDGE = os.path.join(HERE, "achl-bridge.py")
FAKE = os.path.join(HERE, "testdata", "fake_agent.py")
TOKEN = "tok-test"


class Client:
    def __init__(self, port, token=TOKEN, resume=0, auth=True):
        ctx = ssl.create_default_context(cafile=os.path.join(CERTS, "ca1.pem"))
        self.s = ctx.wrap_socket(socket.create_connection(("127.0.0.1", port), timeout=5), server_hostname="localhost")
        self.f = self.s.makefile("rwb")
        if auth:
            self.send({"op": "auth", "token": token, "resumeAfter": resume})

    def send(self, o):
        self.f.write((json.dumps(o) + "\n").encode())
        self.f.flush()

    def recv(self):
        line = self.f.readline()
        return json.loads(line) if line else None

    def until(self, pred, n=50):
        for _ in range(n):
            m = self.recv()
            if m is None or pred(m):
                return m
        return None


class BridgeTest(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp()
        self.achl = os.path.join(self.d, "achl")
        self.ws = os.path.join(self.d, "workspace")
        self.secret = os.path.join(self.d, "secret")
        os.makedirs(self.achl)
        os.makedirs(self.secret)
        os.makedirs(os.path.join(self.ws, "out"))
        with open(os.path.join(self.d, "token"), "w") as f:
            f.write(TOKEN)
        env = dict(os.environ, ACHL_BRIDGE_TEST="1", ACHL_BRIDGE_AGENT_CMD=f'"{sys.executable}" "{FAKE}"')
        self.p = subprocess.Popen(
            [sys.executable, BRIDGE, "--listen", "127.0.0.1:0", "--tls-cert", os.path.join(CERTS, "server.pem"),
             "--tls-key", os.path.join(CERTS, "server.key"), "--token-file", os.path.join(self.d, "token"),
             "--achl-dir", self.achl, "--workspace", self.ws, "--secret-dir", self.secret],
            stdout=subprocess.PIPE, env=env)
        self.port = int(self.p.stdout.readline().split()[1])

    def tearDown(self):
        self.p.kill()
        self.p.wait()
        self.p.stdout.close()
        shutil.rmtree(self.d, ignore_errors=True)

    def env_file(self):
        path = os.path.join(self.secret, "env.json")
        with open(path, "w") as f:
            json.dump({"ACHL_GRANT": "g-secret", "OTHER": "no"}, f)
        return path

    def launch(self, c, lease=None):
        c.send({"op": "launch", "mode": "achl", "leaseExpiresAt": lease or time.time() + 60})

    def test_wrong_token_closed(self):
        c = Client(self.port, token="bad")
        self.assertIsNone(c.recv())

    def test_auth_ok_first_frame(self):
        self.assertEqual(Client(self.port).recv(), {"kind": "auth_ok"})

    def test_shutdown_refused(self):
        self.env_file()
        c = Client(self.port)
        self.launch(c)
        c.send({"op": "rpc", "command": {"type": "shutdown"}})
        m = c.until(lambda m: m.get("kind") == "refused")
        self.assertEqual(m, {"kind": "refused", "type": "shutdown"})

    def test_seq_contiguous_and_env_scrubbed(self):
        path = self.env_file()
        c = Client(self.port)
        self.launch(c)
        c.send({"op": "rpc", "command": {"type": "prompt", "id": "p1", "message": "hi"}})
        got = [c.until(lambda m: "seq" in m) for _ in range(3)]
        self.assertEqual([m["seq"] for m in got], [1, 2, 3])
        started = json.loads(got[0]["line"])["event"]["env"]
        self.assertIn("ACHL_GRANT", started)
        self.assertNotIn("OTHER", started)
        self.assertFalse(os.path.exists(path))  # env file deleted after launch

    def test_reconnect_replays_only_missing(self):
        self.env_file()
        c = Client(self.port)
        self.launch(c)
        c.send({"op": "rpc", "command": {"type": "get_state", "id": "a"}})
        c.until(lambda m: m.get("seq") == 2)
        c.s.close()
        c2 = Client(self.port, resume=1)
        m = c2.until(lambda m: "seq" in m)
        self.assertEqual(m["seq"], 2)

    def test_snapshot_ok_and_symlink_refused(self):
        with open(os.path.join(self.ws, "out", "a.txt"), "w") as f:
            f.write("hello")
        c = Client(self.port)
        self.assertEqual(c.recv(), {"kind": "auth_ok"})
        c.send({"op": "snapshot", "dir": os.path.join(self.ws, "out")})
        chunks = []
        while True:
            m = c.recv()
            if m["kind"] == "snapshot_chunk":
                chunks.append(base64.b64decode(m["data"]))
            else:
                break
        data = b"".join(chunks)
        self.assertEqual(m["kind"], "snapshot_end")
        self.assertEqual(m["sha256"], hashlib.sha256(data).hexdigest())
        self.assertIn("./a.txt", tarfile.open(fileobj=io.BytesIO(data)).getnames())
        # outside workspace
        c.send({"op": "snapshot", "dir": self.d})
        self.assertEqual(c.recv(), {"kind": "error", "code": "outside_workspace"})
        try:
            os.symlink(os.path.join(self.d, "token"), os.path.join(self.ws, "out", "link"))
        except OSError:
            self.skipTest("symlinks unavailable")
        c.send({"op": "snapshot", "dir": os.path.join(self.ws, "out")})
        self.assertEqual(c.recv(), {"kind": "error", "code": "symlink_refused"})

    def test_lease_expiry_kills_child(self):
        self.env_file()
        c = Client(self.port)
        self.launch(c, lease=time.time() + 1)
        m = c.until(lambda m: m.get("kind") == "exit")
        self.assertIsNotNone(m)

    def test_bad_lease_refused_before_env_read(self):
        path = self.env_file()
        for bad in (time.time() - 5, "x", None, float("inf"), True):
            c = Client(self.port)
            c.recv()  # auth_ok
            c.send({"op": "launch", "mode": "achl", "leaseExpiresAt": bad})
            self.assertEqual(c.recv(), {"kind": "error", "code": "bad_lease"})
            c.s.close()
        self.assertTrue(os.path.exists(path))  # env.json untouched, no child

    def test_self_test(self):
        self.assertEqual(subprocess.run([sys.executable, BRIDGE, "--self-test"]).returncode, 0)


def load_bridge():
    spec = importlib.util.spec_from_file_location("achl_bridge", BRIDGE)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


class CommandLineTest(unittest.TestCase):
    def test_editor_flags(self):
        b = load_bridge()
        cmd = b.Bridge("t", "/achl", "/workspace", None).command("editor")
        self.assertEqual(cmd[cmd.index("--permission-mode") + 1], "auto-edit")
        self.assertNotIn("ask", cmd)
        self.assertNotIn("--project-trust", cmd)
        self.assertIn("--untrusted", cmd)
        self.assertIn("--no-mcp", cmd)
        self.assertEqual(cmd[cmd.index("--tools") + 1], "read,write,edit,ls,find,grep")

    def test_achl_argv_is_exact_allowlist(self):
        b = load_bridge()
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "package"))
            open(os.path.join(d, "assignment.json"), "w").close()
            cmd = b.Bridge("t", d, "/workspace", None).command("achl")
        self.assertEqual(cmd, ["rust-lightweight-agent", "run", "--rpc",
                               "--achl-assignment", os.path.join(d, "assignment.json"),
                               "--achl-package", os.path.join(d, "package"), "--cwd", "/workspace"])

    def _real_bin(self):
        p = os.environ.get("ACHL_RUST_BIN") or "D:/Project/AIProject/template-specification/rust-lightweight-agent/target/debug/rust-lightweight-agent.exe"
        if not os.path.isfile(p):
            self.skipTest("real rust-lightweight-agent binary not available")
        return p

    def _not_forbidden(self, argv):
        r = subprocess.run([self._real_bin()] + argv[1:], capture_output=True, text=True, timeout=30, stdin=subprocess.DEVNULL,
                           env={k: v for k, v in os.environ.items() if not k.startswith(("OPENAI_", "AGENT_"))})
        self.assertNotIn("forbidden in ACHL mode", r.stdout + r.stderr)
        self.assertNotIn("unknown flag", (r.stdout + r.stderr).lower())

    def test_real_binary_accepts_achl_argv(self):
        b = load_bridge()
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "package"))
            open(os.path.join(d, "assignment.json"), "w").close()
            self._not_forbidden(b.Bridge("t", d, "/workspace", None).command("achl"))

    def test_real_binary_accepts_editor_argv(self):
        b = load_bridge()
        self._not_forbidden(b.Bridge("t", "/nonexistent", "/workspace", None).command("editor"))

    def test_agent_cmd_hook_needs_test_flag(self):
        b = load_bridge()
        self.assertIsNone(b.agent_cmd_override({"ACHL_BRIDGE_AGENT_CMD": "evil"}))
        self.assertEqual(b.agent_cmd_override({"ACHL_BRIDGE_AGENT_CMD": "a b", "ACHL_BRIDGE_TEST": "1"}), ["a", "b"])


if __name__ == "__main__":
    unittest.main()
