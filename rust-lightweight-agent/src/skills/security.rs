use crate::{achl, tools::path::WorkspaceRoot};
use std::path::{Path, PathBuf};
pub(super) fn relative(raw: &str) -> Result<String, String> {
    let path = achl::validate_relative_path(raw).map_err(|_| "Invalid resource path")?;
    if path
        .split('/')
        .any(|part| part.starts_with('.') || part.chars().any(char::is_control))
        || path.len() > 512
    {
        return Err("Hidden or invalid resource".into());
    }
    Ok(path)
}
pub(super) fn read(root: &Path, path: &str, max: u64) -> Result<Vec<u8>, String> {
    if achl::is_symlink_or_reparse(&std::fs::symlink_metadata(root).map_err(|_| "Missing root")?) {
        return Err("Linked root".into());
    }
    let file = achl::walk_and_check_no_links(root, &relative(path)?)
        .map_err(|_| "Missing or linked resource")?;
    achl::read_regular_bounded(&file, max).map_err(|_| "Invalid or oversized resource".into())
}
pub(super) fn target(ws: &WorkspaceRoot, name: &str) -> Result<PathBuf, String> {
    if relative(name)?.contains('/') || name.trim() != name {
        return Err("Expected a single workspace filename".into());
    }
    let p = ws.resolve_for_write(name)?;
    if p.parent() != Some(ws.root()) || p.try_exists().map_err(|_| "Output inaccessible")? {
        return Err("Output must be a new workspace file".into());
    }
    Ok(p)
}
