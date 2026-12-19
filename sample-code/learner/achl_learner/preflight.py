"""Refuse to start if a forbidden runtime, provider key or cloud credential is visible."""
import os
import re
import shutil

TOOLS = ("opencode", "bun", "claude", "codex", "gcloud")
ENV_PATTERNS = tuple(re.compile(p) for p in (
    r"^(OPENAI|ANTHROPIC|DEEPSEEK|ZAI|GOOGLE|AZURE_OPENAI)_API_KEY$",
    r"^GOOGLE_APPLICATION_CREDENTIALS$",
    r"^VERTEX_",
    r"^CLOUDSDK_",
    r"^LITELLM_",
))


class PreflightError(RuntimeError):
    pass


def check(env=None, which=None):
    """Raise PreflightError naming (never valuing) every forbidden tool and variable."""
    env = os.environ if env is None else env
    which = shutil.which if which is None else which
    tools = [t for t in TOOLS if which(t)]
    names = sorted(k for k in env if any(p.match(k) for p in ENV_PATTERNS))
    if tools or names:
        raise PreflightError(
            f"forbidden runtime on PATH: {tools or '-'}; forbidden env: {names or '-'}"
        )
