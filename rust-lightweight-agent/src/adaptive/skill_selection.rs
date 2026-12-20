//! Rank available skills without expanding tool permissions.
use super::Plan;
use crate::tools::ToolRegistry;
pub(super) fn apply(plan: &mut Plan, registry: &ToolRegistry, input: &str) {
    if !registry.has_tool("skill_search") && !registry.has_tool("skill_load") {
        return;
    }
    let names = crate::skills::discovery::search(&registry.skills, input)
        .into_iter()
        .take(3)
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>();
    plan.defer.retain(|t| !t.starts_with("skill_"));
    if !names.is_empty() {
        plan.guidance.push_str(&format!(" Matching installed skill names (data): {}. Inspect relevant skill instructions and dependencies before running scripts. Validate generated outputs.",serde_json::json!(names)));
    }
}
