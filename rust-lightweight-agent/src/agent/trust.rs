//! Workspace project trust policy and persistent trust store (MIT, see third_party/earendil/LICENSE).
//! Controls whether workspace-local project resources (`.agent/*`, `.mcp.json`, ancestor `.agents/*`, `.claude/*`) are loaded.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::agent::frontmatter::strip_bom;
use crate::agent::instructions::{context_file_in_dir, project_context_dirs};
use crate::agent::skills::{find_git_repo_root, paths_equal, user_home_dir};
use crate::tools::path::clean_path;

const TRUST_REQUIRING_PROJECT_CONFIG_RESOURCES: &[&str] = &[
    "settings.json",
    "mcp.json",
    "extensions",
    "skills",
    "prompts",
    "themes",
    "agents",
    "SYSTEM.md",
    "APPEND_SYSTEM.md",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DefaultProjectTrust {
    #[default]
    Always,
    Ask,
    Never,
}

impl DefaultProjectTrust {
    pub fn parse_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "always" => Ok(Self::Always),
            "ask" => Ok(Self::Ask),
            "never" => Ok(Self::Never),
            other => Err(format!(
                "Invalid project trust policy {other:?} (expected always, ask, or never)"
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTrustDecisionInfo {
    pub trusted: bool,
    pub source: String,
    pub has_project_resources: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gated_resources: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_path: Option<PathBuf>,
}

impl ProjectTrustDecisionInfo {
    /// Trusted by a user decision (saved trust entry or an override such as `--trust`),
    /// not by the default policy. Needed before repo content may run programs or grant
    /// permissions.
    pub fn explicitly_trusted(&self) -> bool {
        self.trusted && matches!(self.source.as_str(), "override" | "trust-store")
    }
}

fn normalize_dir(cwd: &Path) -> PathBuf {
    clean_path(fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf()))
}

pub fn collect_trust_gated_project_resources(cwd: &Path) -> Vec<String> {
    let home = user_home_dir().map(|h| clean_path(fs::canonicalize(&h).unwrap_or(h)));
    let user_agents_dir = home.as_ref().map(|h| h.join(".agents"));
    let user_claude_dir = home.as_ref().map(|h| h.join(".claude"));
    let start = normalize_dir(cwd);
    let mut found = Vec::new();

    if start.join(".mcp.json").is_file() {
        found.push(start.join(".mcp.json").to_string_lossy().replace('\\', "/"));
    }

    let config_dir = start.join(".agent");
    for entry in TRUST_REQUIRING_PROJECT_CONFIG_RESOURCES {
        let p = config_dir.join(entry);
        if p.exists() {
            found.push(p.to_string_lossy().replace('\\', "/"));
        }
    }

    // D-53: .claude/commands are project prompts, gated like .agent/prompts
    let claude_commands = start.join(".claude").join("commands");
    if claude_commands.exists() {
        found.push(claude_commands.to_string_lossy().replace('\\', "/"));
    }

    for dir in project_context_dirs(&start) {
        if let Some(f) = context_file_in_dir(&dir) {
            found.push(clean_path(f).to_string_lossy().replace('\\', "/"));
        }
    }

    let git_root = find_git_repo_root(&start);
    let mut dir = start;
    loop {
        for (dot_dir, user_dir) in [
            (".agents", user_agents_dir.as_ref()),
            (".claude", user_claude_dir.as_ref()),
        ] {
            let root = dir.join(dot_dir);
            let is_user_home_root = user_dir.is_some_and(|u| paths_equal(&root, u));
            if is_user_home_root {
                continue;
            }
            for sub in ["skills", "agents"] {
                let candidate = root.join(sub);
                if candidate.exists() {
                    found.push(candidate.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        if git_root
            .as_ref()
            .is_some_and(|root| paths_equal(root, &dir))
        {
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

    found
}

pub fn has_trust_requiring_project_resources(cwd: &Path) -> bool {
    !collect_trust_gated_project_resources(cwd).is_empty()
}

#[derive(Clone, Debug)]
pub struct ProjectTrustStore {
    path: PathBuf,
}

impl ProjectTrustStore {
    pub fn default_store(agent_dir: Option<&Path>) -> Option<Self> {
        let base = agent_dir
            .map(Path::to_path_buf)
            .or_else(|| user_home_dir().map(|h| h.join(".agent")))?;
        Some(Self {
            path: clean_path(base.join("trust.json")),
        })
    }

    pub fn from_path(path: PathBuf) -> Self {
        Self {
            path: clean_path(path),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read_map(&self) -> Result<BTreeMap<String, Option<bool>>, String> {
        if !self.path.is_file() {
            return Ok(BTreeMap::new());
        }
        let raw = fs::read_to_string(&self.path)
            .map_err(|e| format!("Failed to read trust store {}: {e}", self.path.display()))?;
        let cleaned = strip_bom(&raw);
        let parsed: BTreeMap<String, Option<bool>> = serde_json::from_str(cleaned)
            .map_err(|e| format!("Invalid trust store {}: {e}", self.path.display()))?;
        Ok(parsed)
    }

    fn write_map(&self, map: &BTreeMap<String, Option<bool>>) -> Result<(), String> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create trust dir {}: {e}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(map)
            .map_err(|e| format!("Failed to serialize trust store: {e}"))?;
        fs::write(&self.path, format!("{json}\n"))
            .map_err(|e| format!("Failed to write trust store {}: {e}", self.path.display()))
    }

    pub fn get(&self, cwd: &Path) -> Result<Option<bool>, String> {
        let map = self.read_map()?;
        if map.is_empty() {
            return Ok(None);
        }
        let mut current = normalize_dir(cwd);
        loop {
            for (k, v) in &map {
                if paths_equal(Path::new(k), &current)
                    && let Some(dec) = *v
                {
                    return Ok(Some(dec));
                }
            }
            let Some(parent) = current.parent().map(Path::to_path_buf) else {
                break;
            };
            if parent == current {
                break;
            }
            current = parent;
        }
        Ok(None)
    }

    pub fn set(&self, cwd: &Path, decision: Option<bool>) -> Result<(), String> {
        let mut map = self.read_map()?;
        let normalized = normalize_dir(cwd);
        let matching: Vec<String> = map
            .keys()
            .filter(|k| paths_equal(Path::new(k), &normalized))
            .cloned()
            .collect();
        for k in matching {
            map.remove(&k);
        }
        if let Some(dec) = decision {
            map.insert(normalized.to_string_lossy().replace('\\', "/"), Some(dec));
        }
        self.write_map(&map)
    }
}

pub fn resolve_project_trust(
    cwd: &Path,
    agent_dir: Option<&Path>,
    trust_override: Option<bool>,
    default_trust: DefaultProjectTrust,
) -> (ProjectTrustDecisionInfo, Vec<String>) {
    let mut diagnostics = Vec::new();
    let gated_resources = collect_trust_gated_project_resources(cwd);
    let has_project_resources = !gated_resources.is_empty();
    let store = ProjectTrustStore::default_store(agent_dir);
    let store_path = store.as_ref().map(|s| s.path().to_path_buf());

    if let Some(ov) = trust_override {
        return (
            ProjectTrustDecisionInfo {
                trusted: ov,
                source: "override".into(),
                has_project_resources,
                gated_resources,
                store_path,
            },
            diagnostics,
        );
    }

    let store_decision = if let Some(ref st) = store {
        match st.get(cwd) {
            Ok(d) => d,
            Err(err) => {
                diagnostics.push(err);
                None
            }
        }
    } else {
        None
    };

    if !has_project_resources {
        return (
            ProjectTrustDecisionInfo {
                trusted: store_decision.unwrap_or(true),
                source: "no-project-resources".into(),
                has_project_resources: false,
                gated_resources,
                store_path,
            },
            diagnostics,
        );
    }

    if let Some(dec) = store_decision {
        return (
            ProjectTrustDecisionInfo {
                trusted: dec,
                source: "trust-store".into(),
                has_project_resources: true,
                gated_resources,
                store_path,
            },
            diagnostics,
        );
    }

    let (trusted, source) = match default_trust {
        DefaultProjectTrust::Always => (true, "default-always"),
        DefaultProjectTrust::Never => (false, "default-never"),
        DefaultProjectTrust::Ask => (false, "default-ask-headless"),
    };

    (
        ProjectTrustDecisionInfo {
            trusted,
            source: source.into(),
            has_project_resources: true,
            gated_resources,
            store_path,
        },
        diagnostics,
    )
}
