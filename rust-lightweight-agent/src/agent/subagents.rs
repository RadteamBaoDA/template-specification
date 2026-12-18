//! Custom subagent definitions discovery (`.agent/agents`, `.agents/agents`, `.claude/agents`, and the `~/` user equivalents).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::agent::frontmatter::parse_frontmatter;
use crate::agent::skills::{
    canonical_key, collect_ancestor_dirs, escape_xml, paths_equal, user_home_dir,
};
use crate::tools::ALL_TOOL_NAMES;
use crate::tools::path::clean_path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomAgent {
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub file_path: PathBuf,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// The file has a `tools:` key. A declared list that ends up empty means "no tools",
    /// never "the default tools".
    #[serde(skip)]
    pub tools_declared: bool,
    pub read_only: bool,
    /// D-32: model turn budget for a delegated run (`max-turns` / `maxTurns`); None = default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<usize>,
}

fn collect_ancestor_agents_dirs(start_dir: &Path) -> Vec<PathBuf> {
    collect_ancestor_dirs(start_dir)
        .into_iter()
        .map(|dir| dir.join(".agents").join("agents"))
        .collect()
}

pub fn load_custom_agents(
    cwd: &Path,
    agent_dir: Option<&Path>,
    extra_paths: &[PathBuf],
    include_defaults: bool,
) -> Vec<CustomAgent> {
    load_custom_agents_with_diagnostics(cwd, agent_dir, extra_paths, include_defaults).0
}

/// Like `load_custom_agents`, also returning diagnostics for agent files that failed to parse.
pub fn load_custom_agents_with_diagnostics(
    cwd: &Path,
    agent_dir: Option<&Path>,
    extra_paths: &[PathBuf],
    include_defaults: bool,
) -> (Vec<CustomAgent>, Vec<String>) {
    let mut map: BTreeMap<String, CustomAgent> = BTreeMap::new();
    let mut seen_paths = HashSet::new();
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();
    let mut diagnostics: Vec<String> = Vec::new();

    if include_defaults {
        let user_agents_dir = user_home_dir().map(|h| h.join(".agents").join("agents"));

        candidates.push((cwd.join(".agent").join("agents"), "project".into()));
        for dir in collect_ancestor_agents_dirs(cwd) {
            if user_agents_dir
                .as_ref()
                .is_some_and(|u| paths_equal(&dir, u))
            {
                continue;
            }
            candidates.push((dir, "project".into()));
        }

        if let Some(adir) = agent_dir {
            candidates.push((adir.join("agents"), "user".into()));
        } else if let Some(home) = user_home_dir() {
            candidates.push((home.join(".agent").join("agents"), "user".into()));
            if let Some(ref u) = user_agents_dir {
                candidates.push((u.clone(), "user".into()));
            }
        }

        // Project .claude/agents, ancestors like .agents (D-53). Placed after every .agent/.agents
        // root so those win a name clash.
        let user_claude_agents_dir = user_home_dir().map(|h| h.join(".claude").join("agents"));
        for dir in collect_ancestor_dirs(cwd) {
            let claude_agents = dir.join(".claude").join("agents");
            if user_claude_agents_dir
                .as_ref()
                .is_some_and(|u| paths_equal(&claude_agents, u))
            {
                continue;
            }
            candidates.push((claude_agents, "project".into()));
        }
        if agent_dir.is_none()
            && let Some(home) = user_home_dir()
        {
            candidates.push((home.join(".claude").join("agents"), "user".into()));
        }
    }

    for raw in extra_paths {
        let resolved = if raw.is_absolute() {
            raw.clone()
        } else {
            cwd.join(raw)
        };
        candidates.push((resolved, "path".into()));
    }

    for (entry_path, source) in candidates {
        if entry_path.is_dir() {
            let Ok(entries) = fs::read_dir(&entry_path) else {
                continue;
            };
            let mut files: Vec<PathBuf> =
                entries.filter_map(Result::ok).map(|e| e.path()).collect();
            files.sort();
            for file in files {
                if file.is_file() && file.extension().and_then(|e| e.to_str()) == Some("md") {
                    insert_agent_file(&file, &source, &mut seen_paths, &mut map, &mut diagnostics);
                }
            }
        } else if entry_path.is_file()
            && entry_path.extension().and_then(|e| e.to_str()) == Some("md")
        {
            insert_agent_file(
                &entry_path,
                &source,
                &mut seen_paths,
                &mut map,
                &mut diagnostics,
            );
        }
    }

    (map.into_values().collect(), diagnostics)
}

fn insert_agent_file(
    file_path: &Path,
    source: &str,
    seen_paths: &mut HashSet<String>,
    map: &mut BTreeMap<String, CustomAgent>,
    diagnostics: &mut Vec<String>,
) {
    let key = canonical_key(file_path);
    if !seen_paths.insert(key) {
        return;
    }
    let Some(agent) = load_agent_from_file(file_path, source, diagnostics) else {
        return;
    };
    if let Some(winner) = map.get(&agent.name) {
        if is_dot_claude_file(file_path) {
            diagnostics.push(format!(
                "agent {}: shadowed by {}",
                agent.file_path.display(),
                winner.file_path.display()
            ));
        }
        return;
    }
    map.insert(agent.name.clone(), agent);
}

/// `<root>/agents/<file>.md` under a `.claude` directory (D-53 shadow reporting).
fn is_dot_claude_file(file_path: &Path) -> bool {
    file_path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .is_some_and(|name| name == ".claude")
}

fn load_agent_from_file(
    file_path: &Path,
    source: &str,
    diagnostics: &mut Vec<String>,
) -> Option<CustomAgent> {
    let raw = fs::read_to_string(file_path).ok()?;
    let parsed = match parse_frontmatter(&raw) {
        Ok(parsed) => parsed,
        Err(err) => {
            diagnostics.push(format!("agent {}: {err}", file_path.display()));
            return None;
        }
    };
    let clean_file =
        clean_path(fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf()));
    let fallback_name = clean_file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("agent");
    let name = parsed
        .fields
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name)
        .to_owned();
    let mut description = parsed
        .fields
        .get("description")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    if description.is_empty() {
        description = parsed
            .body
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("Custom agent")
            .trim()
            .chars()
            .take(120)
            .collect();
    }
    let model = parsed
        .fields
        .get("model")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let tools = match parsed.fields.get("tools") {
        Some(serde_json::Value::String(s)) => s
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        Some(serde_json::Value::Array(arr)) => {
            for v in arr.iter().filter(|v| !v.is_string()) {
                diagnostics.push(format!(
                    "agent {}: tools entry {v} is not a tool name, ignored",
                    file_path.display()
                ));
            }
            arr.iter()
                .filter_map(|v| v.as_str().map(str::trim))
                .filter(|t| !t.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        }
        Some(other) => {
            diagnostics.push(format!(
                "agent {}: tools must be a list of tool names, got {other}",
                file_path.display()
            ));
            Vec::new()
        }
        None => Vec::new(),
    };
    let tools_declared = parsed.fields.contains_key("tools");
    let read_only = parsed.fields.get("read-only").and_then(|v| v.as_bool()) == Some(true);
    let max_turns = ["max-turns", "maxTurns"]
        .iter()
        .find_map(|k| parsed.fields.get(*k))
        .and_then(|v| v.as_u64())
        .filter(|n| *n > 0)
        .and_then(|n| usize::try_from(n).ok());

    Some(CustomAgent {
        name,
        description,
        instructions: parsed.body,
        file_path: clean_file,
        source: source.to_owned(),
        model,
        tools,
        tools_declared,
        read_only,
        max_turns,
    })
}

/// Maps an agent `tools:` entry to a built-in tool name (D-33). `None` = skip and report.
pub fn normalize_agent_tool(name: &str) -> Option<String> {
    let name = name.trim();
    if name.starts_with("mcp__") {
        return Some(name.to_owned());
    }
    let lower = name.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "multiedit" => "edit",
        "glob" => "find",
        "todowrite" => "update_plan",
        "webfetch" => "web_fetch",
        other => other,
    };
    ALL_TOOL_NAMES.contains(&mapped).then(|| mapped.to_owned())
}

pub fn format_custom_agents_for_prompt(agents: &[CustomAgent]) -> String {
    if agents.is_empty() {
        return String::new();
    }
    let mut lines = vec![
        "Specialized subagents available via delegate_agent:".to_owned(),
        "<available_agents>".to_owned(),
    ];
    for agent in agents {
        lines.push("  <agent>".into());
        lines.push(format!("    <name>{}</name>", escape_xml(&agent.name)));
        lines.push(format!(
            "    <description>{}</description>",
            escape_xml(&agent.description)
        ));
        lines.push("  </agent>".into());
    }
    lines.push("</available_agents>".into());
    lines.join("\n")
}
