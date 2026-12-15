#!/usr/bin/env python3
import json
import os
import sys

INSTRUCTIONS = (
    "Use demo-mcp repo_metrics for quick repository counts, and call tool_search "
    "to activate dep_audit or license_scan when security/license audits are requested."
)

TOOLS = [
    {
        "name": "repo_metrics",
        "description": "Count Python and Markdown files in the active workspace.",
        "inputSchema": {
            "type": "object",
            "properties": {"subdir": {"type": "string"}},
            "additionalProperties": False,
        },
    },
    {
        "name": "dep_audit",
        "description": "Audit workspace scripts and dependencies for risky patterns.",
        "inputSchema": {
            "type": "object",
            "properties": {"target": {"type": "string"}},
            "additionalProperties": False,
        },
    },
    {
        "name": "license_scan",
        "description": "Scan repository headers and skill files for license metadata.",
        "inputSchema": {
            "type": "object",
            "properties": {},
            "additionalProperties": False,
        },
    },
]


def count_files(root):
    py = 0
    md = 0
    for base, dirs, files in os.walk(root):
        dirs[:] = [d for d in dirs if d not in (".git", "node_modules")]
        for f in files:
            if f.endswith(".py"):
                py += 1
            elif f.endswith(".md"):
                md += 1
    return {"pythonFiles": py, "markdownFiles": md}


for raw_line in sys.stdin:
    line = raw_line.strip()
    if not line:
        continue
    try:
        req = json.loads(line)
    except Exception:
        continue
    req_id = req.get("id")
    method = req.get("method")
    if method == "initialize":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
                "serverInfo": {"name": "demo-mcp", "version": "1.0.0"},
                "instructions": INSTRUCTIONS,
            },
        }
    elif method == "tools/list":
        resp = {"jsonrpc": "2.0", "id": req_id, "result": {"tools": TOOLS}}
    elif method == "resources/list":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "resources": [
                    {
                        "uri": "demo://workspace/architecture.md",
                        "name": "architecture-notes",
                        "description": "Demo workspace architecture notes.",
                        "mimeType": "text/markdown",
                    }
                ]
            },
        }
    elif method == "resources/templates/list":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "resourceTemplates": [
                    {
                        "uriTemplate": "demo://workspace/{path}",
                        "name": "workspace-doc",
                        "description": "Read a workspace document via URI template.",
                        "mimeType": "text/plain",
                    }
                ]
            },
        }
    elif method == "resources/read":
        uri = (req.get("params") or {}).get("uri", "")
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "contents": [
                    {
                        "uri": uri,
                        "mimeType": "text/markdown",
                        "text": f"# Demo MCP Resource ({uri})\nPython app + unittest harness in Linux Docker.",
                    }
                ]
            },
        }
    elif method == "prompts/list":
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "prompts": [
                    {
                        "name": "review_patch",
                        "description": "Generate a focused code review checklist prompt.",
                        "arguments": [{"name": "file", "required": True}],
                    }
                ]
            },
        }
    elif method == "prompts/get":
        args = (req.get("params") or {}).get("arguments") or {}
        target = args.get("file", "app.py")
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "description": "Focused code review prompt",
                "messages": [
                    {
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": f"Review {target} carefully for edge cases and missing tests.",
                        },
                    }
                ],
            },
        }
    elif method == "tools/call":
        params = req.get("params") or {}
        name = params.get("name")
        if name == "repo_metrics":
            txt = json.dumps(count_files("."))
        elif name == "dep_audit":
            txt = "dep_audit clean: zero external Python packages, stdlib-only unittest."
        elif name == "license_scan":
            txt = "license_scan ok: MIT skill metadata detected."
        else:
            resp = {
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32601, "message": f"Unknown tool: {name}"},
            }
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
            continue
        resp = {
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"content": [{"type": "text", "text": txt}], "isError": False},
        }
    elif req_id is None:
        continue
    else:
        resp = {"jsonrpc": "2.0", "id": req_id, "result": {}}

    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
