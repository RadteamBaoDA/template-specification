//! Validate the host's token count against the model role pinned for this call.
use crate::wire::Fault;
use serde::{Deserialize, Serialize};

const MIN_CONTEXT_WINDOW: u32 = 16_384;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RoleKind {
    Planner,
    Writer,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrozenRole {
    pub kind: RoleKind,
    pub model_id: String,
    pub revision: Option<String>,
    pub tokenizer: String,
    pub locality: String,
    pub window: u32,
    pub price_version: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Budget {
    pub role: FrozenRole,
    pub role_in: u32,
    pub role_out: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackedContext {
    pub role: FrozenRole,
    pub tokens: u64,
}

pub fn input_cap(window: u32, role_in: u32, role_out: u32) -> Result<u32, Fault> {
    if window < MIN_CONTEXT_WINDOW {
        return Err(Fault::Limit);
    }
    let reserved_out = u64::from(role_out.min(window / 4));
    let usable = 9 * u64::from(window) / 10 - reserved_out;
    let capped = usable.min(u64::from(role_in));
    u32::try_from(capped).map_err(|_| Fault::Overflow)
}

impl Budget {
    /// An overflow asks the host to split or fail the unit. The host owns packing.
    pub fn validate(&self, packed: &PackedContext) -> Result<(), Fault> {
        if [
            &self.role.model_id,
            &self.role.tokenizer,
            &self.role.locality,
            &self.role.price_version,
        ]
        .iter()
        .any(|field| field.trim().is_empty())
        {
            return Err(Fault::Invalid);
        }
        if packed.role != self.role {
            return Err(Fault::Stale);
        }
        let cap = input_cap(self.role.window, self.role_in, self.role_out)?;
        if packed.tokens > u64::from(cap) {
            return Err(Fault::Overflow);
        }
        Ok(())
    }
}
