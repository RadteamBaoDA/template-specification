//! Workspace path resolution, jail checks, and glob filtering.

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
        // lstat (does not follow links): a dangling symlink counts as existing.
        while fs::symlink_metadata(probe).is_err() {
            let Some(parent) = probe.parent() else {
                break;
            };
            probe = parent;
        }
        if fs::symlink_metadata(probe).is_ok() {
            // Existing by lstat but unresolvable: a dangling link (writing would create its target),
            // or another failure (permission, loop, over-long path). Both fail closed.
            let canonical_ancestor = match fs::canonicalize(probe) {
                Ok(p) => clean_path(p),
                Err(err) => {
                    let is_link =
                        fs::symlink_metadata(probe).is_ok_and(|m| m.file_type().is_symlink());
                    return Err(if is_link {
                        format!(
                            "Access denied: {} is a symlink whose target cannot be resolved",
                            probe.display()
                        )
                    } else {
                        format!("Access denied: cannot resolve {}: {err}", probe.display())
                    });
                }
            };
            self.ensure_inside(&canonical_ancestor)?;
        }
        // ponytail: check-then-write TOCTOU remains; openat2/O_NOFOLLOW if the sandbox shares the workspace with hostile processes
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

/// Gitignore-syntax glob matcher rooted at `root` (basename match without `/`, anchored with `/`).
/// Used as a plain filter, so it never overrides .gitignore the way walker overrides would.
pub fn glob_filter(root: &Path, glob: &str) -> Result<ignore::gitignore::Gitignore, String> {
    let mut b = ignore::gitignore::GitignoreBuilder::new(root);
    b.add_line(None, glob.trim())
        .map_err(|e| format!("Invalid glob: {e}"))?;
    b.build().map_err(|e| format!("Invalid glob: {e}"))
}
