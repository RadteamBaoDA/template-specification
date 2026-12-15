//! Port of Pi packages/coding-agent/src/core/resource-loader.ts context file discovery
//! (`AGENTS.override.md`, `AGENTS.md`, `CLAUDE.md`) (MIT, see third_party/pi/LICENSE).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::pi::frontmatter::strip_bom;
use crate::tools::path::clean_path;

pub const CONTEXT_FILENAMES: &[&str] = &[
    "AGENTS.override.md",
    "AGENTS.md",
    "AGENTS.MD",
    "CLAUDE.md",
    "CLAUDE.MD",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextFile {
    pub path: PathBuf,
    pub content: String,
}

pub fn load_context_file_from_dir(dir: &Path) -> Option<ContextFile> {
    for filename in CONTEXT_FILENAMES {
        let candidate = dir.join(filename);
        let Ok(meta) = fs::metadata(&candidate) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&candidate) else {
            continue;
        };
        return Some(ContextFile {
            path: clean_path(candidate),
            content: strip_bom(&raw).to_owned(),
        });
    }
    None
}

pub fn load_project_context_files(cwd: &Path, agent_dir: Option<&Path>) -> Vec<ContextFile> {
    let resolved_cwd = canonical_or_abs(cwd);
    let mut result = Vec::new();
    let mut seen_keys = HashSet::new();

    if let Some(agent_dir) = agent_dir {
        let resolved_agent = canonical_or_abs(agent_dir);
        if let Some(global) = load_context_file_from_dir(&resolved_agent) {
            seen_keys.insert(path_key(&global.path));
            result.push(global);
        }
    }

    let mut ancestors = Vec::new();
    let mut current: Option<&Path> = Some(resolved_cwd.as_path());
    while let Some(dir) = current {
        if let Some(file) = load_context_file_from_dir(dir) {
            let key = path_key(&file.path);
            if seen_keys.insert(key) {
                ancestors.push(file);
            }
        }
        current = dir.parent();
    }
    ancestors.reverse();
    result.extend(ancestors);
    result
}

fn canonical_or_abs(path: &Path) -> PathBuf {
    fs::canonicalize(path)
        .map(clean_path)
        .unwrap_or_else(|_| clean_path(path.to_path_buf()))
}

fn path_key(path: &Path) -> String {
    let canonical = canonical_or_abs(path);
    let text = canonical.to_string_lossy();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}
