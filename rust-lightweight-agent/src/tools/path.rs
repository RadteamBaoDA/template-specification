//! Workspace path resolution, jail checks, glob matching, and ignore filtering.

use std::fs;
use std::path::{Component, Path, PathBuf};

/// Strip Windows `\\?\` verbatim prefix when present (preserving UNC shares).
pub fn clean_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

#[derive(Clone, Debug)]
pub struct WorkspaceRoot {
    root: PathBuf,
    jail: bool,
    allowed_read_roots: Vec<PathBuf>,
}

impl WorkspaceRoot {
    pub fn new(root: impl AsRef<Path>, jail: bool) -> Result<Self, String> {
        let canonical =
            clean_path(fs::canonicalize(root.as_ref()).map_err(|err| {
                format!("invalid workspace root {}: {err}", root.as_ref().display())
            })?);
        Ok(Self {
            root: canonical,
            jail,
            allowed_read_roots: Vec::new(),
        })
    }

    pub fn with_read_roots(mut self, roots: impl IntoIterator<Item = PathBuf>) -> Self {
        self.allowed_read_roots = roots
            .into_iter()
            .filter_map(|p| fs::canonicalize(p).ok().map(clean_path))
            .collect();
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_jailed(&self) -> bool {
        self.jail
    }

    pub fn resolve_existing(&self, raw: &str) -> Result<PathBuf, String> {
        let candidate = self.join_raw(raw)?;
        let canonical = clean_path(
            fs::canonicalize(&candidate)
                .map_err(|_| format!("Path not found: {}", candidate.display()))?,
        );
        self.ensure_readable(&canonical)?;
        Ok(canonical)
    }

    /// The path `raw` names, joined onto the root but not resolved. Used to explain a missing file.
    pub fn candidate_path(&self, raw: &str) -> Result<PathBuf, String> {
        self.join_raw(raw)
    }

    pub fn resolve_existing_for_write(&self, raw: &str) -> Result<PathBuf, String> {
        let candidate = self.join_raw(raw)?;
        let canonical = clean_path(
            fs::canonicalize(&candidate)
                .map_err(|_| format!("Path not found: {}", candidate.display()))?,
        );
        self.ensure_inside(&canonical)?;
        Ok(canonical)
    }

    pub fn resolve_for_write(&self, raw: &str) -> Result<PathBuf, String> {
        let candidate = self.join_raw(raw)?;
        let normalized = lexical_normalize(&candidate)?;
        self.ensure_inside(&normalized)?;
        let mut probe = normalized.as_path();
        while !probe.exists() {
            let Some(parent) = probe.parent() else {
                break;
            };
            probe = parent;
        }
        if probe.exists() {
            let canonical_ancestor =
                clean_path(fs::canonicalize(probe).map_err(|err| {
                    format!("failed to inspect parent {}: {err}", probe.display())
                })?);
            self.ensure_inside(&canonical_ancestor)?;
        }
        Ok(normalized)
    }

    pub fn rel_posix(&self, path: &Path) -> String {
        let cleaned = clean_path(path.to_path_buf());
        let rel = cleaned.strip_prefix(&self.root).unwrap_or(&cleaned);
        let text = rel.to_string_lossy().replace('\\', "/");
        if text.is_empty() {
            ".".to_owned()
        } else {
            text
        }
    }

    fn join_raw(&self, raw: &str) -> Result<PathBuf, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Path must not be empty".into());
        }
        if trimmed.contains('\0') {
            return Err("Path contains NUL byte".into());
        }
        let p = Path::new(trimmed);
        if p.is_absolute() {
            Ok(clean_path(p.to_path_buf()))
        } else {
            Ok(self.root.join(p))
        }
    }

    fn ensure_readable(&self, path: &Path) -> Result<(), String> {
        if !self.jail {
            return Ok(());
        }
        let normalized = lexical_normalize(path)?;
        if normalized.starts_with(&self.root)
            || self
                .allowed_read_roots
                .iter()
                .any(|allowed| normalized.starts_with(allowed))
        {
            return Ok(());
        }
        Err(format!(
            "Access denied: {} is outside workspace root",
            path.display()
        ))
    }

    fn ensure_inside(&self, path: &Path) -> Result<(), String> {
        if !self.jail {
            return Ok(());
        }
        let normalized = lexical_normalize(path)?;
        if !normalized.starts_with(&self.root) {
            return Err(format!(
                "Access denied: {} is outside workspace root",
                path.display()
            ));
        }
        Ok(())
    }
}

fn lexical_normalize(path: &Path) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return Err("Path traverses above root".into());
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    Ok(clean_path(out))
}

pub fn glob_matches(pattern: &str, rel_path: &str) -> bool {
    let norm_pat = pattern.trim().replace('\\', "/");
    let norm_path = rel_path.trim().replace('\\', "/");
    if norm_pat.is_empty() {
        return false;
    }
    if !norm_pat.contains('/') {
        let name = norm_path.rsplit('/').next().unwrap_or(&norm_path);
        return match_chars(
            &norm_pat.chars().collect::<Vec<_>>(),
            &name.chars().collect::<Vec<_>>(),
        ) || match_chars(
            &norm_pat.chars().collect::<Vec<_>>(),
            &norm_path.chars().collect::<Vec<_>>(),
        );
    }
    match_chars(
        &norm_pat.chars().collect::<Vec<_>>(),
        &norm_path.chars().collect::<Vec<_>>(),
    )
}

fn match_chars(pat: &[char], text: &[char]) -> bool {
    if pat.is_empty() {
        return text.is_empty();
    }
    if pat.len() >= 2 && pat[0] == '*' && pat[1] == '*' {
        let mut next = &pat[2..];
        if next.first() == Some(&'/') {
            next = &next[1..];
        }
        if match_chars(next, text) {
            return true;
        }
        for i in 0..text.len() {
            if match_chars(next, &text[i + 1..]) {
                return true;
            }
        }
        return false;
    }
    match pat[0] {
        '*' => {
            if match_chars(&pat[1..], text) {
                return true;
            }
            if !text.is_empty() && text[0] != '/' {
                return match_chars(pat, &text[1..]);
            }
            false
        }
        '?' => !text.is_empty() && text[0] != '/' && match_chars(&pat[1..], &text[1..]),
        '[' => {
            let Some(close) = pat[1..].iter().position(|&c| c == ']') else {
                return !text.is_empty() && text[0] == '[' && match_chars(&pat[1..], &text[1..]);
            };
            if text.is_empty() || text[0] == '/' {
                return false;
            }
            let class = &pat[1..1 + close];
            let rest_pat = &pat[2 + close..];
            let (negated, chars) = if class.first() == Some(&'!') || class.first() == Some(&'^') {
                (true, &class[1..])
            } else {
                (false, class)
            };
            let hit = class_contains(chars, text[0]);
            if hit != negated {
                match_chars(rest_pat, &text[1..])
            } else {
                false
            }
        }
        c => !text.is_empty() && text[0] == c && match_chars(&pat[1..], &text[1..]),
    }
}

fn class_contains(class: &[char], ch: char) -> bool {
    let mut i = 0;
    while i < class.len() {
        if i + 2 < class.len() && class[i + 1] == '-' {
            if ch >= class[i] && ch <= class[i + 2] {
                return true;
            }
            i += 3;
        } else {
            if class[i] == ch {
                return true;
            }
            i += 1;
        }
    }
    false
}

#[derive(Clone, Default)]
pub struct GitIgnore {
    rules: Vec<GitIgnoreRule>,
}

#[derive(Clone)]
struct GitIgnoreRule {
    negated: bool,
    dir_only: bool,
    pattern: String,
}

impl GitIgnore {
    pub fn load_dir(&mut self, dir: &Path, root: &Path) {
        let rel = dir
            .strip_prefix(root)
            .unwrap_or(dir)
            .to_string_lossy()
            .replace('\\', "/");
        let prefix = if rel.is_empty() || rel == "." {
            String::new()
        } else {
            format!("{rel}/")
        };
        for filename in [".gitignore", ".ignore"] {
            let path = dir.join(filename);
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
                let cleaned = pat.trim_end_matches('/');
                let full = if prefix.is_empty() {
                    cleaned.to_owned()
                } else {
                    format!("{prefix}{cleaned}")
                };
                self.rules.push(GitIgnoreRule {
                    negated,
                    dir_only,
                    pattern: full,
                });
            }
        }
    }

    pub fn is_ignored(&self, rel_posix: &str, is_dir: bool) -> bool {
        let mut ignored = false;
        let name = rel_posix.rsplit('/').next().unwrap_or(rel_posix);
        for rule in &self.rules {
            if rule.dir_only && !is_dir {
                continue;
            }
            let matched = if rule.pattern.contains('/') {
                glob_matches(&rule.pattern, rel_posix)
            } else {
                glob_matches(&rule.pattern, name)
                    || glob_matches(&rule.pattern, rel_path_fallback(rel_posix))
            };
            if matched {
                ignored = !rule.negated;
            }
        }
        ignored
    }
}

fn rel_path_fallback(rel_posix: &str) -> &str {
    rel_posix
}
