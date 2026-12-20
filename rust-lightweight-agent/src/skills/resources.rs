use super::{resolver::ROOTS, security};
use crate::{achl, agent::skills::Skill};
use std::{fs, io::Write, path::Path};
pub(super) fn list(skill: &Skill) -> Result<Vec<String>, String> {
    let root = &skill.base_dir;
    if achl::is_symlink_or_reparse(&fs::symlink_metadata(root).map_err(|_| "Missing skill root")?) {
        return Err("Linked skill root".into());
    }
    let mut files = vec![];
    let mut count = 0;
    let mut dirs = ROOTS.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    while let Some(dir) = dirs.pop() {
        let path = root.join(&dir);
        if !path.try_exists().map_err(|_| "Resource inaccessible")? {
            continue;
        }
        achl::walk_and_check_no_links(root, &dir).map_err(|_| "Linked resource directory")?;
        for file in fs::read_dir(path).map_err(|_| "Resource directory inaccessible")? {
            count += 1;
            if count > 1024 {
                return Err("Skill resource limit".into());
            }
            let entry = file.map_err(|_| "Resource inaccessible")?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Invalid filename")?;
            if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "__pycache__") {
                continue;
            }
            let rel = security::relative(&format!("{dir}/{name}"))?;
            let ty = entry.file_type().map_err(|_| "Resource inaccessible")?;
            if ty.is_dir() {
                dirs.push(rel)
            } else if ty.is_file() {
                files.push(rel)
            }
        }
    }
    files.sort();
    Ok(files)
}
pub(super) fn publish(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = fs::File::create_new(target).map_err(|_| "Cannot create output")?;
    if file.write_all(bytes).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(target);
        return Err("Output write failed".into());
    }
    Ok(())
}
