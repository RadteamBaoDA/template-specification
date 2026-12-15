#!/usr/bin/env bash
# Claude Code arm of the CA experiment (SPEC-CWIKI-001-CA §8.3, Appendix H).
# Usage: ANTHROPIC_API_KEY=... run.sh <repo copy with human docs removed> <empty workspace dir> [model]
# Needs: claude (pinned version, checked with 2.1.331), gitnexus on PATH with the repo indexed, python.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$1; WS=$2; MODEL=${3:-claude-haiku-5-5}
: "${ANTHROPIC_API_KEY:?set ANTHROPIC_API_KEY (and ANTHROPIC_BASE_URL for a gateway)}"

mkdir -p "$WS/out/wiki" "$WS/.claude-config" "$WS/.home"
[ -d "$WS/src" ] || { cp -r "$REPO" "$WS/src"; rm -rf "$WS/src/.git"; }
python -I "$HERE/render.py" "$HERE/pages.json" "$WS"

round() {  # $1 = log name, $2 = prompt, rest = extra flags
  local log=$1 prompt=$2; shift 2
  (cd "$WS" && HOME="$WS/.home" USERPROFILE="$WS/.home" CLAUDE_CONFIG_DIR="$WS/.claude-config" \
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 DISABLE_AUTOUPDATER=1 DISABLE_TELEMETRY=1 \
    DISABLE_ERROR_REPORTING=1 CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY=1 MCP_TIMEOUT=30000 \
    claude -p "$prompt" \
      --setting-sources "" \
      --settings "$HERE/claude-settings.json" \
      --plugin-dir "$HERE/../cw-wiki" \
      --strict-mcp-config --mcp-config "$HERE/mcp.json" \
      --tools "Read,Glob,Grep,Edit,Write,Task" \
      --permission-mode dontAsk \
      --append-system-prompt-file "$WS/.cw/orchestrator.md" \
      --model "$MODEL" --max-turns 60 \
      --output-format stream-json --verbose "$@" </dev/null > "$WS/$log.jsonl")
  python -I -c "import json,sys
r=[json.loads(l) for l in open(sys.argv[1],encoding='utf-8') if '\"type\":\"result\"' in l][-1]
print(r['session_id']); print(r['subtype'], r.get('num_turns'), r.get('total_cost_usd'), file=sys.stderr)" "$WS/$log.jsonl"
}

SID=$(round round-0 "Generate the wiki described in your instructions.")
for i in 1 2 3; do   # continuation rounds (Appendix G.1)
  missing=$(python -I -c "import json,sys,os
p=json.load(open(sys.argv[1]))['pages']
print(' '.join(x['key']+'.md' for x in p if not os.path.exists(os.path.join(sys.argv[2],x['key']+'.md'))))" "$HERE/pages.json" "$WS/out/wiki")
  [ -z "$missing" ] && [ -f "$WS/out/wiki/manifest.json" ] && break
  SID=$(round "round-$i" "No interactive user. Decide yourself and continue. Missing: ${missing:-manifest.json}. Call the page writer for each missing page, then write manifest.json, then stop." --resume "$SID")
done
ls -1 "$WS/out/wiki"
