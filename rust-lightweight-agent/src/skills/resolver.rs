use super::security;
use crate::agent::skills::Skill;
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
pub(super) fn resolve(
    skill: &Skill,
    path: &str,
    allowed: &[&str],
    limit: u64,
) -> Result<Vec<u8>, String> {
    let path = super::compatibility::resource(skill, path)?;
    if !path
        .split_once('/')
        .is_some_and(|(dir, _)| allowed.contains(&dir))
    {
        return Err("Resource outside approved directories".into());
    }
    security::read(&skill.base_dir, &path, limit)
}
