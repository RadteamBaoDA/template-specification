//! Workspace instruction file discovery
//! (`AGENTS.override.md`, `AGENTS.md`, `CLAUDE.md`) (MIT, see third_party/earendil/LICENSE).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::agent::frontmatter::strip_bom;
use crate::agent::skills::find_git_repo_root;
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
    /// D-58: found in cwd..git root (trust-gated); false for the agent_dir file.
    pub project: bool,
    /// D-60: original byte length when the content was cut to `MAX_CONTEXT_FILE_BYTES`.
    pub truncated_from: Option<usize>,
}

pub const MAX_CONTEXT_FILE_BYTES: usize = 65_536;

/// First instruction file name present in `dir` (no read).
pub fn context_file_in_dir(dir: &Path) -> Option<PathBuf> {
    CONTEXT_FILENAMES
        .iter()
        .map(|f| dir.join(f))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file()))
}

/// Reads at most `MAX_CONTEXT_FILE_BYTES` (plus a BOM and one partial char), so a huge
/// file in an untrusted repo cannot exhaust memory. Non-UTF-8 files are skipped.
fn read_capped(path: &Path) -> Option<(String, Option<usize>)> {
    use std::io::Read;
    let total = fs::metadata(path).ok()?.len() as usize;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take((MAX_CONTEXT_FILE_BYTES + 6) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(t) => t,
        // A char cut by the read limit is fine; invalid bytes are not.
        Err(e) if e.error_len().is_none() && bytes.len() < total => {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    let body = strip_bom(text);
    let body_total = total - (text.len() - body.len());
    let text = body;
    if body_total <= MAX_CONTEXT_FILE_BYTES {
        return Some((text.to_owned(), None));
    }
    let mut end = MAX_CONTEXT_FILE_BYTES.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let shown = path.to_string_lossy().replace('\\', "/");
    let marker =
        format!("[truncated: {shown} is {body_total} bytes, limit {MAX_CONTEXT_FILE_BYTES}]");
    Some((format!("{}\n{marker}", &text[..end]), Some(body_total)))
}

pub fn load_context_file_from_dir(dir: &Path) -> Option<ContextFile> {
    CONTEXT_FILENAMES.iter().find_map(|f| {
        let path = clean_path(dir.join(f));
        if !fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            return None;
        }
        let (content, truncated_from) = read_capped(&path)?;
        Some(ContextFile {
            path,
            content,
            project: false,
            truncated_from,
        })
    })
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
    for dir in project_context_dirs(&resolved_cwd) {
        if let Some(mut file) = load_context_file_from_dir(&dir) {
            file.project = true;
            let key = path_key(&file.path);
            if seen_keys.insert(key) {
                ancestors.push(file);
            }
        }
    }
    ancestors.reverse();
    result.extend(ancestors);
    result
}

/// D-59: cwd and its ancestors up to the git root; only cwd when there is no git repo.
pub fn project_context_dirs(cwd: &Path) -> Vec<PathBuf> {
    let start = canonical_or_abs(cwd);
    let Some(root) = find_git_repo_root(&start) else {
        return vec![start];
    };
    let mut dirs = Vec::new();
    let mut current: Option<&Path> = Some(start.as_path());
    while let Some(dir) = current {
        dirs.push(dir.to_path_buf());
        if path_key(dir) == path_key(&root) {
            break;
        }
        current = dir.parent();
    }
    dirs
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agent-instr-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn walk_stops_at_git_root() {
        let t = tmp("gitroot");
        let repo = t.join("repo");
        let sub = repo.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(t.join("AGENTS.md"), "above").unwrap();
        fs::write(repo.join("AGENTS.md"), "root").unwrap();
        fs::write(sub.join("AGENTS.md"), "leaf").unwrap();
        let got: Vec<_> = load_project_context_files(&sub, None)
            .into_iter()
            .map(|f| f.content)
            .collect();
        assert_eq!(got, vec!["root", "leaf"]);
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn no_git_reads_only_cwd() {
        let t = tmp("nogit");
        let sub = t.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(t.join("AGENTS.md"), "parent").unwrap();
        fs::write(sub.join("AGENTS.md"), "leaf").unwrap();
        let files = load_project_context_files(&sub, None);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content, "leaf");
        assert!(files[0].project);
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn long_file_is_cut_at_char_boundary_with_marker() {
        let t = tmp("trunc");
        // 'a' * (limit - 1) then a 3-byte char straddling the limit
        let body = format!("{}\u{20ac}tail", "a".repeat(MAX_CONTEXT_FILE_BYTES - 1));
        fs::write(t.join("AGENTS.md"), &body).unwrap();
        let f = load_project_context_files(&t, None).remove(0);
        assert_eq!(f.truncated_from, Some(body.len()));
        let (head, marker) = f.content.rsplit_once('\n').unwrap();
        assert_eq!(head.len(), MAX_CONTEXT_FILE_BYTES - 1);
        assert!(marker.starts_with("[truncated: "));
        assert!(marker.contains('/') && !marker.contains('\\'));
        assert!(marker.ends_with(&format!("is {} bytes, limit 65536]", body.len())));
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn huge_file_with_bom_reads_only_the_cap() {
        let t = tmp("huge");
        let mut body = vec![0xEF, 0xBB, 0xBF];
        body.extend(std::iter::repeat_n(b'x', MAX_CONTEXT_FILE_BYTES * 4));
        fs::write(t.join("AGENTS.md"), &body).unwrap();
        let f = load_project_context_files(&t, None).remove(0);
        assert_eq!(f.truncated_from, Some(MAX_CONTEXT_FILE_BYTES * 4));
        assert!(f.content.starts_with('x'));
        assert!(f.content.len() < MAX_CONTEXT_FILE_BYTES + 200);
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn invalid_utf8_falls_back_to_next_name() {
        let t = tmp("utf8");
        fs::write(t.join("AGENTS.md"), [0xFF, 0xFE, b'a']).unwrap();
        fs::write(t.join("CLAUDE.md"), "claude").unwrap();
        let f = load_project_context_files(&t, None).remove(0);
        assert_eq!(f.content, "claude");
        let _ = fs::remove_dir_all(&t);
    }
}
