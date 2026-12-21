use super::security;
use crate::{achl, agent::skills::Skill, tools::path::clean_path};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub(super) const ROOTS: &[&str] = &[
    "references",
    "templates",
    "assets",
    "scripts",
    "examples",
    "ooxml",
    "domain_guidance",
    "features",
    "routing",
    "container_tools",
];

pub fn authorize_resource(
    root: &Path,
    relative: &Path,
    approved: bool,
) -> Result<PathBuf, String> {
    if !approved {
        return Err("Resource access not approved".into());
    }
    if relative.as_os_str().is_empty() {
        return Err("Empty resource path".into());
    }
    if relative.is_absolute() {
        return Err("Absolute resource path not allowed".into());
    }
    let raw = relative
        .to_str()
        .ok_or("Invalid resource path encoding")?;
    if raw.len() > 512 {
        return Err("Resource path exceeds maximum length".into());
    }
    if raw.chars().any(char::is_control) {
        return Err("Resource path contains control characters".into());
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err("Absolute resource path not allowed".into());
    }
    for comp in relative.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err("Invalid resource path component".into());
        }
    }
    let rel = security::relative(raw)?;
    let root_meta = fs::symlink_metadata(root).map_err(|_| "Missing skill root")?;
    if achl::is_symlink_or_reparse(&root_meta) {
        return Err("Linked skill root".into());
    }
    if !root_meta.is_dir() {
        return Err("Skill root is not a directory".into());
    }
    let candidate =
        achl::walk_and_check_no_links(root, &rel).map_err(|_| "Missing or linked resource")?;
    let canonical_root = fs::canonicalize(root).map_err(|_| "Missing skill root")?;
    let canonical_target =
        fs::canonicalize(&candidate).map_err(|_| "Missing or inaccessible resource")?;
    if canonical_target == canonical_root || !canonical_target.starts_with(&canonical_root) {
        return Err("Resource escapes skill root".into());
    }
    Ok(clean_path(canonical_target))
}

pub(super) fn resolve(
    skill: &Skill,
    path: &str,
    allowed: &[&str],
    limit: u64,
) -> Result<Vec<u8>, String> {
    let path = super::compatibility::resource(skill, path)?;
    let approved = path
        .split_once('/')
        .is_some_and(|(dir, _)| allowed.contains(&dir));
    let _authorized = authorize_resource(&skill.base_dir, Path::new(&path), approved)?;
    security::read(&skill.base_dir, &path, limit)
}
