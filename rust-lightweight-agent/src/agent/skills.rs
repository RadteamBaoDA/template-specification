//! Agent Skills discovery, validation, and prompt formatting (MIT, see third_party/earendil/LICENSE).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::agent::frontmatter::{parse_frontmatter, strip_frontmatter};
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
    load_skills_from_dir_internal(dir, source, mode, true, &mut ig, dir)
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

pub fn collect_ancestor_agents_skill_dirs(start_dir: &Path) -> Vec<PathBuf> {
    let mut skill_dirs = Vec::new();
    let resolved_start =
        clean_path(fs::canonicalize(start_dir).unwrap_or_else(|_| start_dir.to_path_buf()));
    let git_repo_root = find_git_repo_root(&resolved_start);

    let mut dir = resolved_start;
    loop {
        skill_dirs.push(dir.join(".agents").join("skills"));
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

    skill_dirs
}

pub fn load_skills(
    cwd: &Path,
    agent_dir: Option<&Path>,
    skill_paths: &[PathBuf],
    include_defaults: bool,
) -> LoadSkillsResult {
    let mut skill_map: BTreeMap<String, Skill> = BTreeMap::new();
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

        // 3 & 4. User skills (~/.agent/skills + ~/.agents/skills, or isolated --agent-dir/skills)
        if let Some(agent_dir) = agent_dir {
            results.push(load_skills_from_dir_with_mode(
                &agent_dir.join("skills"),
                "user",
                SkillDiscoveryMode::Workspace,
            ));
        } else if let Some(home) = user_home_dir() {
            results.push(load_skills_from_dir_with_mode(
                &home.join(".agent").join("skills"),
                "user",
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
            if let Some(existing) = skill_map.get(&skill.name) {
                collisions.push(ResourceDiagnostic {
                    kind: DiagnosticKind::Collision,
                    message: format!(
                        "name \"{}\" collision (kept {}, skipped {})",
                        skill.name,
                        existing.file_path.display(),
                        skill.file_path.display()
                    ),
                    path: skill.file_path,
                });
            } else {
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

pub fn format_skills_for_prompt(skills: &[Skill], read_tool: SkillReadTool) -> String {
    let visible: Vec<&Skill> = skills
        .iter()
        .filter(|s| !s.disable_model_invocation)
        .collect();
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

    for skill in visible {
        let loc = skill.file_path.to_string_lossy().replace('\\', "/");
        lines.push("  <skill>".into());
        lines.push(format!("    <name>{}</name>", escape_xml(&skill.name)));
        lines.push(format!(
            "    <description>{}</description>",
            escape_xml(&skill.description)
        ));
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
    root: &Path,
) -> LoadSkillsResult {
    let mut skills = Vec::new();
    let mut diagnostics = Vec::new();
    if !dir.is_dir() {
        return LoadSkillsResult::default();
    }
    ig.add_dir(dir, root);

    let Ok(entries) = fs::read_dir(dir) else {
        return LoadSkillsResult::default();
    };
    let mut collected: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    collected.sort();

    let skill_md = dir.join("SKILL.md");
    if skill_md.is_file() {
        let rel = rel_posix(root, &skill_md);
        if !ig.ignores(&rel, false) {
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
        let rel = rel_posix(root, &entry);
        if ig.ignores(&rel, is_dir) {
            continue;
        }
        if is_dir {
            let sub = load_skills_from_dir_internal(&entry, source, mode, false, ig, root);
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
        Some(serde_json::Value::String(s)) => s.split_whitespace().map(ToOwned::to_owned).collect(),
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(ToOwned::to_owned))
            .collect(),
        _ => Vec::new(),
    };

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

fn rel_posix(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[derive(Default)]
struct IgnoreRules {
    rules: Vec<IgnoreRule>,
}

struct IgnoreRule {
    negated: bool,
    pattern: String,
    dir_only: bool,
}

impl IgnoreRules {
    fn add_dir(&mut self, dir: &Path, root: &Path) {
        let rel = rel_posix(root, dir);
        let prefix = if rel.is_empty() || rel == "." {
            String::new()
        } else {
            format!("{rel}/")
        };
        for name in IGNORE_FILES {
            let path = dir.join(name);
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || (trimmed.starts_with('#') && !trimmed.starts_with("\\#")) {
                    continue;
                }
                let (negated, mut pat) = if let Some(rest) = trimmed.strip_prefix('!') {
                    (true, rest)
                } else if let Some(rest) = trimmed.strip_prefix("\\!") {
                    (false, rest)
                } else {
                    (false, trimmed)
                };
                if let Some(rest) = pat.strip_prefix('/') {
                    pat = rest;
                }
                let dir_only = pat.ends_with('/');
                let pat_clean = pat.trim_end_matches('/');
                let full = if prefix.is_empty() {
                    pat_clean.to_owned()
                } else {
                    format!("{prefix}{pat_clean}")
                };
                self.rules.push(IgnoreRule {
                    negated,
                    pattern: full,
                    dir_only,
                });
            }
        }
    }

    fn ignores(&self, rel_path: &str, is_dir: bool) -> bool {
        let mut ignored = false;
        let file_name = rel_path.rsplit('/').next().unwrap_or(rel_path);
        for rule in &self.rules {
            if rule.dir_only && !is_dir {
                continue;
            }
            let matched = if rule.pattern.contains('/') {
                simple_glob_match(&rule.pattern, rel_path)
            } else {
                simple_glob_match(&rule.pattern, file_name)
                    || simple_glob_match(&rule.pattern, rel_path)
            };
            if matched {
                ignored = !rule.negated;
            }
        }
        ignored
    }
}

pub(crate) fn simple_glob_match(pattern: &str, text: &str) -> bool {
    glob_match_chars(
        &pattern.chars().collect::<Vec<_>>(),
        &text.chars().collect::<Vec<_>>(),
    )
}

fn glob_match_chars(pat: &[char], text: &[char]) -> bool {
    if pat.is_empty() {
        return text.is_empty();
    }
    if pat.len() >= 2 && pat[0] == '*' && pat[1] == '*' {
        let mut next_pat = &pat[2..];
        if next_pat.first() == Some(&'/') {
            next_pat = &next_pat[1..];
        }
        if glob_match_chars(next_pat, text) {
            return true;
        }
        for idx in 0..text.len() {
            if glob_match_chars(next_pat, &text[idx + 1..]) {
                return true;
            }
        }
        return false;
    }
    match pat[0] {
        '*' => {
            if glob_match_chars(&pat[1..], text) {
                return true;
            }
            if !text.is_empty() && text[0] != '/' {
                return glob_match_chars(pat, &text[1..]);
            }
            false
        }
        '?' => !text.is_empty() && text[0] != '/' && glob_match_chars(&pat[1..], &text[1..]),
        c => !text.is_empty() && text[0] == c && glob_match_chars(&pat[1..], &text[1..]),
    }
}
