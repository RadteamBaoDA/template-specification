"""BeProposer: [H] Proposer whose sessions run as BE editor sessions on the learning slot."""
import base64
import fnmatch
import io
import shutil
import tarfile
from pathlib import Path

from harness2.core.proposer import Proposer, ProposerError, Reply

from .adapter import LEAK_GLOBS
from .beclient import BeError


def _tar_b64(context_dir):
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tar:
        root = Path(context_dir)
        if root.is_dir():
            for p in sorted(root.rglob("*")):
                rel = p.relative_to(root).as_posix()
                if any(fnmatch.fnmatch(p.name, g) or fnmatch.fnmatch(rel, g) for g in LEAK_GLOBS):
                    raise ValueError(f"context holds a leak-glob file: {rel}")
                if p.is_file():
                    tar.add(p, arcname=rel, recursive=False)
    return base64.b64encode(buf.getvalue()).decode("ascii")


MAX_MEMBERS = 2000
MAX_BYTES = 8 * 1024 * 1024  # matches the BE JSON limit


def _untar(b64, dest):
    shutil.rmtree(dest, ignore_errors=True)
    dest.mkdir(parents=True)
    with tarfile.open(fileobj=io.BytesIO(base64.b64decode(b64, validate=True)), mode="r:") as tar:
        members = tar.getmembers()
        if (len(members) > MAX_MEMBERS or sum(m.size for m in members) > MAX_BYTES
                or any(m.issym() or m.islnk() for m in members)):
            raise ProposerError("BE editor tree rejected (size cap or link member)", attempts=1)
        tar.extractall(dest, filter="data")
    return dest


class BeProposer(Proposer):
    def __init__(self, spec, *, be, study_id):
        super().__init__(spec)
        self.be = be
        self.study_id = study_id

    def call(self, mission, context_dir, label, *, system="", timeout=None,
             max_attempts=None, harvest=None):
        # `harvest` is ignored: the BE returns the edited tree directly.
        text_mission = f"{system}\n\n{mission}" if system else mission
        try:
            resp = self.be.editor_session(self.study_id, text_mission, _tar_b64(context_dir))
        except BeError as exc:
            raise ProposerError(f"[{label}] BE editor session refused ({exc.status})",
                                attempts=1) from None
        except (OSError, ValueError):  # URLError, timeouts, leak-glob hit (no path in message)
            raise ProposerError(f"[{label}] BE editor session failed", attempts=1) from None
        cost = float(resp.get("chargeUsd") or 0.0)
        text = resp.get("text") or ""
        if label.startswith(("select.", "experience.")):
            reply = Reply(label, text, ok=True, cost_usd=cost, attempts=1, channel="be/editor")
        else:
            workspace = None
            if resp.get("treeTarB64"):
                try:
                    workspace = _untar(resp["treeTarB64"], Path(context_dir) / "harness")
                except (tarfile.TarError, ValueError):
                    raise ProposerError(f"[{label}] BE editor tree unreadable", attempts=1) from None
            reply = Reply(label, text, ok=True, cost_usd=cost, attempts=1, channel="be/editor",
                          workspace=workspace)
        self._calls.append(reply)
        return reply
