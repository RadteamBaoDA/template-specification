import pathlib
import sys

import pytest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

from achl_learner import preflight  # noqa: E402


def _no_tools(name):
    return None


def test_preflight_rejects_tools_and_keys():
    preflight.check(env={"PATH": "/usr/bin", "HOME": "/root"}, which=_no_tools)

    with pytest.raises(preflight.PreflightError, match="opencode"):
        preflight.check(env={}, which=lambda t: "/x" if t == "opencode" else None)

    for bad in ("OPENAI_API_KEY", "AZURE_OPENAI_API_KEY", "GOOGLE_APPLICATION_CREDENTIALS",
                "VERTEX_PROJECT", "CLOUDSDK_CORE_PROJECT", "LITELLM_MASTER_KEY",
                "ZAI_API_KEY"):
        with pytest.raises(preflight.PreflightError, match=bad):
            preflight.check(env={bad: "redacted"}, which=_no_tools)
