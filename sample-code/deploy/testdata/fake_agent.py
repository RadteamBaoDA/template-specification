"""Fake rust-lightweight-agent for bridge tests: echoes one JSON line per stdin line."""
import json, os, sys

print(json.dumps({"type": "event", "event": {"type": "started", "env": sorted(os.environ)}}), flush=True)
for line in sys.stdin:
    msg = json.loads(line)
    if msg.get("type") == "prompt":
        i = msg["id"]
        print(json.dumps({"type": "response", "command": "prompt", "success": True, "id": i, "data": {"disposition": "started"}}), flush=True)
        if msg.get("message") == "fail":
            print(json.dumps({"type": "event", "promptId": i, "event": {"type": "turn_error"}}), flush=True)
        print(json.dumps({"type": "event", "promptId": i, "event": {"type": "agent_end", "messages": []}}), flush=True)
    else:
        print(json.dumps({"type": "response", "command": msg.get("type"), "success": True, "id": msg.get("id")}), flush=True)
