"""Host-side tests only: a no-op `fcntl` so harness2 imports on Windows. Never used in the container."""
import os
import sys
import types


def install():
    if os.name == "posix" or "fcntl" in sys.modules:
        return
    mod = types.ModuleType("fcntl")
    mod.LOCK_EX = 2
    mod.LOCK_UN = 8
    mod.flock = lambda fd, op: None
    sys.modules["fcntl"] = mod
