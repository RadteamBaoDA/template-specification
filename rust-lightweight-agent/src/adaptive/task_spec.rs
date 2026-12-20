//! Public task description. Proposed rules remain run-local.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskSpec {
    pub primary_domain: String,
    pub secondary_domains: Vec<String>,
    pub intent: String,
    pub complexity: String,
    pub inputs: Vec<String>,
    pub deliverables: Vec<String>,
    pub required_capabilities: Vec<String>,
    pub verification: Vec<String>,
}

/// Compiled before solving. Sources and rule arguments stay off the event wire.
pub(crate) struct TaskContract {
    pub required_sources: std::collections::BTreeSet<String>,
    pub review: bool,
    pub programs: Vec<crate::verification::rules::Program>,
}
