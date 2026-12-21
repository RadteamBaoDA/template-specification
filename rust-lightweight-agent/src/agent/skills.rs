//! Agent Skills discovery, validation, and prompt formatting (MIT, see third_party/earendil/LICENSE).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::agent::frontmatter::{parse_frontmatter, strip_frontmatter};
use crate::agent::interactions::{CommandRule, command_rule, has_unsafe_char};
use crate::agent::subagents::normalize_agent_tool;
use crate::tools::path::clean_path;

pub const MAX_SKILL_NAME_LEN: usize = 64;
pub const MAX_SKILL_DESC_LEN: usize = 1024;
pub const MAX_COMPATIBILITY_LEN: usize = 500;
const IGNORE_FILES: &[&str] = &[".gitignore", ".ignore", ".fdignore"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub file_path: PathBuf,
    pub base_dir: PathBuf,
    pub source: String,
    pub disable_model_invocation: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_tools: Vec<String>,
    /// Model the user's `/skill:name` run switches to (D-63); `inherit` keeps the current one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Temporary grants a user-typed `/skill:name` run gets from `allowed-tools` (D-62).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillGrants {
    pub tools: BTreeSet<String>,
    pub commands: Vec<(String, CommandRule)>,
    pub list: bool,
    pub load: bool,
    pub file: bool,
    pub execute: bool,
}

pub use crate::skills::resolver::authorize_resource;

/// Turn a skill's `allowed-tools` entries into run grants. Anything that would grant more
/// than declared (bare shell, path-scoped forms, wildcards) or that is unknown is dropped
/// with a diagnostic message.
pub fn skill_grants(skill: &Skill) -> (SkillGrants, Vec<String>) {
    let mut grants = SkillGrants::default();
    let mut diags = Vec::new();
    for entry in &skill.allowed_tools {
        let mut ignore = |reason: &str| {
            diags.push(format!(
                "skill {}: allowed-tools entry {entry} ignored ({reason})",
                skill.name
            ));
        };
        let Some((head, rest)) = entry.split_once('(') else {
            match normalize_agent_tool(entry) {
                Some(t) if matches!(t.as_str(), "bash" | "powershell") => {
                    ignore("bare shell tool would allow every command");
                }
                Some(t) => {
                    match t.as_str() {
                        "skill_search" | "skill_list_resources" => grants.list = true,
                        "skill_load" => grants.load = true,
                        "skill_read_reference" | "skill_copy_template" | "skill_validate_output" => {
                            grants.file = true;
                        }
                        "skill_run_script" => grants.execute = true,
                        _ => {}
                    }
                    grants.tools.insert(t);
                }
                None => ignore("unknown tool"),
            }
            continue;
        };
        let shell = match head.trim().to_ascii_lowercase().as_str() {
            "bash" => "bash",
            "powershell" => "powershell",
            _ => {
                ignore("scoped form is only supported for Bash and PowerShell");
                continue;
            }
        };
        let Some(inner) = rest.strip_suffix(')') else {
            ignore("malformed entry");
            continue;
        };
        let inner = inner.trim();
        let inner = inner.strip_suffix(":*").unwrap_or(inner).trim();
        if inner.is_empty() || inner.contains('*') {
            ignore("wildcard would allow more than a listed command");
            continue;
        }
        if has_unsafe_char(inner) {
            ignore("shell metacharacters");
            continue;
        }
        grants
            .commands
            .push((shell.to_owned(), command_rule(inner)));
    }
    (grants, diags)
}

/// Split on whitespace and commas outside parentheses, so `Bash(git diff:*)` stays one entry.
fn split_allowed_tools(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && (c.is_whitespace() || c == ',') {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticKind {
    Warning,
    Collision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDiagnostic {
    pub kind: DiagnosticKind,
    pub message: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadSkillsResult {
    pub skills: Vec<Skill>,
    pub diagnostics: Vec<ResourceDiagnostic>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillReadTool {
    Read,
    Bash,
    Indirect,
}

pub fn validate_skill_name(name: &str) -> Vec<String> {
    let mut errors = Vec::new();
    if name.len() > MAX_SKILL_NAME_LEN {
        errors.push(format!(
            "name exceeds {MAX_SKILL_NAME_LEN} characters ({})",
            name.len()
        ));
    }
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        errors.push(
            "name contains invalid characters (must be lowercase a-z, 0-9, hyphens only)".into(),
        );
    }
    if name.starts_with('-') || name.ends_with('-') {
        errors.push("name must not start or end with a hyphen".into());
    }
    if name.contains("--") {
        errors.push("name must not contain consecutive hyphens".into());
    }
    errors
}

pub fn validate_skill_description(description: Option<&str>) -> Vec<String> {
    let mut errors = Vec::new();
    match description {
        Some(desc) if !desc.trim().is_empty() => {
            if desc.len() > MAX_SKILL_DESC_LEN {
                errors.push(format!(
                    "description exceeds {MAX_SKILL_DESC_LEN} characters ({})",
                    desc.len()
                ));
            }
        }
        _ => errors.push("description is required".into()),
    }
    errors
}

pub fn validate_compatibility(compatibility: Option<&str>) -> Vec<String> {
    let mut errors = Vec::new();
    if let Some(comp) = compatibility
        && comp.len() > MAX_COMPATIBILITY_LEN
    {
        errors.push(format!(
            "compatibility exceeds {MAX_COMPATIBILITY_LEN} characters ({})",
            comp.len()
        ));
    }
    errors
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillDiscoveryMode {
    Workspace,
    Agents,
}

pub fn load_skills_from_dir(dir: &Path, source: &str) -> LoadSkillsResult {
    load_skills_from_dir_with_mode(dir, source, SkillDiscoveryMode::Workspace)
}

pub fn load_skills_from_dir_with_mode(
    dir: &Path,
    source: &str,
    mode: SkillDiscoveryMode,
) -> LoadSkillsResult {
    let mut ig = IgnoreRules::default();
    load_skills_from_dir_internal(dir, source, mode, true, &mut ig)
}

pub fn find_git_repo_root(start_dir: &Path) -> Option<PathBuf> {
    let mut dir =
        clean_path(fs::canonicalize(start_dir).unwrap_or_else(|_| start_dir.to_path_buf()));
    loop {
        if dir.join(".git").exists() {
            return Some(dir);
        }
        let parent = dir.parent()?.to_path_buf();
        if parent == dir {
            return None;
        }
        dir = parent;
    }
}

/// `start_dir` and its ancestors up to the git repo root (or the filesystem root when there is none).
pub fn collect_ancestor_dirs(start_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let resolved_start =
        clean_path(fs::canonicalize(start_dir).unwrap_or_else(|_| start_dir.to_path_buf()));
    let git_repo_root = find_git_repo_root(&resolved_start);

    let mut dir = resolved_start;
    loop {
        dirs.push(dir.clone());
        if git_repo_root.as_ref().is_some_and(|root| root == &dir) {
            break;
        }
        let Some(parent) = dir.parent().map(Path::to_path_buf) else {
            break;
        };
        if parent == dir {
            break;
        }
        dir = parent;
    }

    dirs
}

pub fn collect_ancestor_agents_skill_dirs(start_dir: &Path) -> Vec<PathBuf> {
    collect_ancestor_dirs(start_dir)
        .into_iter()
        .map(|dir| dir.join(".agents").join("skills"))
        .collect()
}

pub fn load_skills(
    cwd: &Path,
    agent_dir: Option<&Path>,
    skill_paths: &[PathBuf],
    include_defaults: bool,
) -> LoadSkillsResult {
    let mut skill_map: BTreeMap<String, Skill> = BTreeMap::new();
    let mut seen_names_lower: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut seen_real_paths = HashSet::new();
    let mut all_diagnostics = Vec::new();
    let mut collisions = Vec::new();

    let mut results = Vec::new();
    if include_defaults {
        let user_agents_skills_dir = user_home_dir().map(|h| h.join(".agents").join("skills"));

        // 1. Project .agent/skills (highest precedence among auto-discovered skills)
        results.push(load_skills_from_dir_with_mode(
            &cwd.join(".agent").join("skills"),
            "project",
            SkillDiscoveryMode::Workspace,
        ));

        // 2. Project .agents/skills walking ancestors from cwd up to git repo root
        for dir in collect_ancestor_agents_skill_dirs(cwd) {
            if user_agents_skills_dir
                .as_ref()
                .is_some_and(|u| paths_equal(&dir, u))
            {
                continue;
            }
            results.push(load_skills_from_dir_with_mode(
                &dir,
                "project",
                SkillDiscoveryMode::Agents,
            ));
        }

        // 3 & 4. User skills (~/.agent/skills + ~/.agents/skills, or isolated --agent-dir/skills).
        // The agent's own skills dir is labelled "agent": only those may pre-approve tools (D-66).
        if let Some(agent_dir) = agent_dir {
            results.push(load_skills_from_dir_with_mode(
                &agent_dir.join("skills"),
                "agent",
                SkillDiscoveryMode::Workspace,
            ));
        } else if let Some(home) = user_home_dir() {
            results.push(load_skills_from_dir_with_mode(
                &home.join(".agent").join("skills"),
                "agent",
                SkillDiscoveryMode::Workspace,
            ));
            if let Some(ref user_agents_dir) = user_agents_skills_dir {
                results.push(load_skills_from_dir_with_mode(
                    user_agents_dir,
                    "user",
                    SkillDiscoveryMode::Agents,
                ));
            }
        }

        // Add provider roots last so existing agent and Claude precedence stays stable.
        for provider in [".claude", ".codex", ".opencode"] {
            let user_root = user_home_dir().map(|h| h.join(provider).join("skills"));
            for dir in collect_ancestor_dirs(cwd) {
                let root = dir.join(provider).join("skills");
                if user_root
                    .as_ref()
                    .is_some_and(|home| paths_equal(&root, home))
                {
                    continue;
                }
                results.push(load_skills_from_dir_with_mode(
                    &root,
                    "project",
                    SkillDiscoveryMode::Agents,
                ));
            }
            if agent_dir.is_none()
                && let Some(home) = user_root
            {
                results.push(load_skills_from_dir_with_mode(
                    &home,
                    "user",
                    SkillDiscoveryMode::Agents,
                ));
            }
        }
    }

    for raw in skill_paths {
        let resolved = if raw.is_absolute() {
            raw.clone()
        } else {
            cwd.join(raw)
        };
        if !resolved.exists() {
            all_diagnostics.push(ResourceDiagnostic {
                kind: DiagnosticKind::Warning,
                message: "skill path does not exist".into(),
                path: resolved,
            });
            continue;
        }
        if resolved.is_dir() {
            results.push(load_skills_from_dir_with_mode(
                &resolved,
                "path",
                SkillDiscoveryMode::Workspace,
            ));
        } else if resolved.is_file() && resolved.extension().and_then(|e| e.to_str()) == Some("md")
        {
            let (skill, diags) = load_skill_from_file(&resolved, "path");
            results.push(LoadSkillsResult {
                skills: skill.into_iter().collect(),
                diagnostics: diags,
            });
        } else {
            all_diagnostics.push(ResourceDiagnostic {
                kind: DiagnosticKind::Warning,
                message: "skill path is not a markdown file".into(),
                path: resolved,
            });
        }
    }

    for result in results {
        all_diagnostics.extend(result.diagnostics);
        for skill in result.skills {
            let key = canonical_key(&skill.file_path);
            if !seen_real_paths.insert(key) {
                continue;
            }
            let lower_name = skill.name.to_ascii_lowercase();
            if let Some(existing_path) = seen_names_lower.get(&lower_name) {
                collisions.push(ResourceDiagnostic {
                    kind: DiagnosticKind::Collision,
                    message: format!(
                        "name \"{}\" collision (kept {}, skipped {})",
                        skill.name,
                        existing_path.display(),
                        skill.file_path.display()
                    ),
                    path: skill.file_path,
                });
            } else {
                seen_names_lower.insert(lower_name, skill.file_path.clone());
                skill_map.insert(skill.name.clone(), skill);
            }
        }
    }

    all_diagnostics.extend(collisions);
    LoadSkillsResult {
        skills: skill_map.into_values().collect(),
        diagnostics: all_diagnostics,
    }
}

/// Total description budget (chars) for the skills prompt section (D-40).
pub const MAX_SKILL_DESCRIPTIONS_CHARS: usize = 8_000;

/// Skills the model can see, in order, with a flag per skill: `true` when its description
/// is omitted. Once the running description total would exceed the budget, that skill and
/// every later one lose their description.
fn description_omit_flags(skills: &[Skill]) -> Vec<(&Skill, bool)> {
    let mut total = 0usize;
    let mut over = false;
    skills
        .iter()
        .filter(|s| !s.disable_model_invocation)
        .map(|s| {
            if !over {
                total += s.description.chars().count();
                over = total > MAX_SKILL_DESCRIPTIONS_CHARS;
            }
            (s, over)
        })
        .collect()
}

/// Number of model-visible skills whose description is dropped from the prompt (D-40).
pub fn skills_over_budget(skills: &[Skill]) -> usize {
    description_omit_flags(skills)
        .iter()
        .filter(|(_, omit)| *omit)
        .count()
}

pub fn format_skills_for_prompt(skills: &[Skill], read_tool: SkillReadTool) -> String {
    let visible = description_omit_flags(skills);
    if visible.is_empty() {
        return String::new();
    }

    let read_hint = match read_tool {
        SkillReadTool::Read => {
            "Use the read tool to load a skill's file when the task matches its description."
        }
        SkillReadTool::Bash => {
            "Use bash to load a skill's file when the task matches its description."
        }
        SkillReadTool::Indirect => "Load a skill's file when the task matches its description.",
    };

    let mut lines = vec![
        "\n\nThe following skills provide specialized instructions for specific tasks.".to_owned(),
        read_hint.to_owned(),
        "Resolve relative paths against the skill's directory (parent of SKILL.md). Use absolute paths in tool calls.".to_owned(),
        String::new(),
        "<available_skills>".to_owned(),
    ];

    for (skill, omit_description) in visible {
        let loc = skill.file_path.to_string_lossy().replace('\\', "/");
        lines.push("  <skill>".into());
        lines.push(format!("    <name>{}</name>", escape_xml(&skill.name)));
        if !omit_description {
            lines.push(format!(
                "    <description>{}</description>",
                escape_xml(&skill.description)
            ));
        }
        lines.push(format!("    <location>{}</location>", escape_xml(&loc)));
        lines.push("  </skill>".into());
    }
    lines.push("</available_skills>".into());
    lines.join("\n")
}

pub fn expand_skill_command(input: &str, skills: &[Skill]) -> Result<Option<String>, String> {
    let trimmed = input.trim();
    let Some(rest) = trimmed.strip_prefix("/skill:") else {
        return Ok(None);
    };
    let (name, args) = match rest.split_once(char::is_whitespace) {
        Some((n, a)) => (n.trim(), a.trim()),
        None => (rest.trim(), ""),
    };
    let Some(skill) = skills.iter().find(|s| s.name == name) else {
        return Ok(None);
    };
    let raw = fs::read_to_string(&skill.file_path)
        .map_err(|err| format!("failed to read skill {}: {err}", skill.file_path.display()))?;
    let body = strip_frontmatter(&raw);
    let loc = skill.file_path.to_string_lossy().replace('\\', "/");
    let base = skill.base_dir.to_string_lossy().replace('\\', "/");
    let block = format!(
        "<skill name=\"{}\" location=\"{}\">\nReferences are relative to {}.\n\n{}\n</skill>",
        escape_xml(&skill.name),
        escape_xml(&loc),
        base,
        body
    );
    if args.is_empty() {
        Ok(Some(block))
    } else {
        Ok(Some(format!("{block}\n\n{args}")))
    }
}

fn load_skills_from_dir_internal(
    dir: &Path,
    source: &str,
    mode: SkillDiscoveryMode,
    is_root: bool,
    ig: &mut IgnoreRules,
) -> LoadSkillsResult {
    let mut skills = Vec::new();
    let mut diagnostics = Vec::new();
    if !dir.is_dir() {
        return LoadSkillsResult::default();
    }
    ig.add_dir(dir);

    let Ok(entries) = fs::read_dir(dir) else {
        return LoadSkillsResult::default();
    };
    let mut collected: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    collected.sort();

    let skill_md = dir.join("SKILL.md");
    if skill_md.is_file() {
        if !ig.ignores(&skill_md, false) {
            let (skill, diags) = load_skill_from_file(&skill_md, source);
            if let Some(skill) = skill {
                skills.push(skill);
            }
            diagnostics.extend(diags);
        }
        return LoadSkillsResult {
            skills,
            diagnostics,
        };
    }

    for entry in collected {
        let Some(name) = entry.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let Ok(meta) = fs::metadata(&entry) else {
            continue;
        };
        let is_dir = meta.is_dir();
        if ig.ignores(&entry, is_dir) {
            continue;
        }
        if is_dir {
            let sub = load_skills_from_dir_internal(&entry, source, mode, false, ig);
            skills.extend(sub.skills);
            diagnostics.extend(sub.diagnostics);
        } else if meta.is_file()
            && name.ends_with(".md")
            && ((mode == SkillDiscoveryMode::Workspace && is_root)
                || (mode == SkillDiscoveryMode::Agents && !is_root))
        {
            let (skill, diags) = load_skill_from_file(&entry, source);
            if let Some(skill) = skill {
                skills.push(skill);
            }
            diagnostics.extend(diags);
        }
    }

    LoadSkillsResult {
        skills,
        diagnostics,
    }
}

fn load_skill_from_file(
    file_path: &Path,
    source: &str,
) -> (Option<Skill>, Vec<ResourceDiagnostic>) {
    let mut diagnostics = Vec::new();
    let is_declared = file_path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md");
    let raw = match fs::read_to_string(file_path) {
        Ok(text) => text,
        Err(err) => {
            diagnostics.push(ResourceDiagnostic {
                kind: DiagnosticKind::Warning,
                message: format!("failed to read skill file: {err}"),
                path: file_path.to_path_buf(),
            });
            return (None, diagnostics);
        }
    };

    let parsed = match parse_frontmatter(&raw) {
        Ok(p) => p,
        Err(err) => {
            if is_declared {
                diagnostics.push(ResourceDiagnostic {
                    kind: DiagnosticKind::Warning,
                    message: err,
                    path: file_path.to_path_buf(),
                });
            }
            return (None, diagnostics);
        }
    };

    let description = parsed.fields.get("description").and_then(|v| v.as_str());
    let has_description = description.is_some_and(|d| !d.trim().is_empty());
    if !is_declared && !has_description {
        return (None, diagnostics);
    }

    for err in validate_skill_description(description) {
        diagnostics.push(ResourceDiagnostic {
            kind: DiagnosticKind::Warning,
            message: err,
            path: file_path.to_path_buf(),
        });
    }

    let clean_file =
        clean_path(fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf()));
    let base_dir = clean_path(
        clean_file
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf(),
    );
    let parent_name = base_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("skill");
    let explicit_name = parsed
        .fields
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    let name = explicit_name.unwrap_or(parent_name).to_owned();

    if is_declared
        && let Some(front_name) = explicit_name
        && front_name != parent_name
    {
        diagnostics.push(ResourceDiagnostic {
            kind: DiagnosticKind::Warning,
            message: format!(
                "name \"{front_name}\" does not match parent directory \"{parent_name}\""
            ),
            path: clean_file.clone(),
        });
    }

    for err in validate_skill_name(&name) {
        diagnostics.push(ResourceDiagnostic {
            kind: DiagnosticKind::Warning,
            message: err,
            path: clean_file.clone(),
        });
    }

    let compatibility = parsed
        .fields
        .get("compatibility")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    for err in validate_compatibility(compatibility.as_deref()) {
        diagnostics.push(ResourceDiagnostic {
            kind: DiagnosticKind::Warning,
            message: err,
            path: clean_file.clone(),
        });
    }

    if !has_description {
        return (None, diagnostics);
    }

    let disable_model_invocation = parsed
        .fields
        .get("disable-model-invocation")
        .and_then(|v| v.as_bool())
        == Some(true);

    let license = parsed
        .fields
        .get("license")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let mut metadata = BTreeMap::new();
    if let Some(obj) = parsed.fields.get("metadata").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            let text = match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            metadata.insert(k.clone(), text);
        }
    }

    let allowed_tools = match parsed.fields.get("allowed-tools") {
        Some(serde_json::Value::String(s)) => split_allowed_tools(s),
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(ToOwned::to_owned))
            .collect(),
        _ => Vec::new(),
    };
    let model = parsed
        .fields
        .get("model")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    (
        Some(Skill {
            name,
            description: description.unwrap_or_default().to_owned(),
            file_path: clean_file,
            base_dir,
            source: source.to_owned(),
            disable_model_invocation,
            license,
            compatibility,
            metadata,
            allowed_tools,
            model,
        }),
        diagnostics,
    )
}

pub(crate) fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(crate) fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub(crate) fn canonical_key(path: &Path) -> String {
    let resolved = clean_path(fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()));
    let text = resolved.to_string_lossy();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

pub(crate) fn paths_equal(a: &Path, b: &Path) -> bool {
    canonical_key(a) == canonical_key(b)
}

/// Per-directory ignore files, outermost first; the last decisive match wins.
#[derive(Default)]
struct IgnoreRules {
    dirs: Vec<(PathBuf, ignore::gitignore::Gitignore)>,
}

impl IgnoreRules {
    fn add_dir(&mut self, dir: &Path) {
        let mut builder = ignore::gitignore::GitignoreBuilder::new(dir);
        for name in IGNORE_FILES {
            let path = dir.join(name);
            if path.is_file() {
                let _ = builder.add(path);
            }
        }
        if let Ok(gi) = builder.build() {
            self.dirs.push((dir.to_path_buf(), gi));
        }
    }

    fn ignores(&self, path: &Path, is_dir: bool) -> bool {
        let mut ignored = false;
        for (dir, gi) in &self.dirs {
            if !path.starts_with(dir) {
                continue;
            }
            match gi.matched(path, is_dir) {
                ignore::Match::Ignore(_) => ignored = true,
                ignore::Match::Whitelist(_) => ignored = false,
                ignore::Match::None => {}
            }
        }
        ignored
    }
}
