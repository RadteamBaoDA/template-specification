//! Port of Pi packages/coding-agent/src/core/usage-totals.ts (MIT, see third_party/pi/LICENSE).
//! Add only distinct, host-accepted receipts. Provider billing remains with the host.
use crate::wire::Fault;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageCost {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub total: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_from_provider: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    #[serde(rename = "cacheWrite1h", skip_serializing_if = "Option::is_none")]
    pub cache_write_1h: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_output: Option<u64>,
    pub total_tokens: u64,
    pub cost: UsageCost,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UsageTotals {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cost: f64,
}

pub fn create_usage_totals() -> UsageTotals {
    UsageTotals::default()
}

pub fn add_usage_to_totals(totals: &mut UsageTotals, usage: &Usage) -> Result<(), Fault> {
    *totals = UsageTotals {
        input: add_tokens(totals.input, usage.input)?,
        output: add_tokens(totals.output, usage.output)?,
        cache_read: add_tokens(totals.cache_read, usage.cache_read)?,
        cache_write: add_tokens(totals.cache_write, usage.cache_write)?,
        cost: add_cost(totals.cost, usage.cost.total)?,
    };
    Ok(())
}

/// Preserve token subsets and mark the total as provider-reported only when both parts are.
pub fn combine_usage(first: &Usage, second: &Usage) -> Result<Usage, Fault> {
    Ok(Usage {
        input: add_tokens(first.input, second.input)?,
        output: add_tokens(first.output, second.output)?,
        cache_read: add_tokens(first.cache_read, second.cache_read)?,
        cache_write: add_tokens(first.cache_write, second.cache_write)?,
        cache_write_1h: add_optional_tokens(first.cache_write_1h, second.cache_write_1h)?,
        reasoning: add_optional_tokens(first.reasoning, second.reasoning)?,
        image_output: add_optional_tokens(first.image_output, second.image_output)?,
        total_tokens: add_tokens(first.total_tokens, second.total_tokens)?,
        cost: UsageCost {
            input: add_cost(first.cost.input, second.cost.input)?,
            output: add_cost(first.cost.output, second.cost.output)?,
            cache_read: add_cost(first.cost.cache_read, second.cost.cache_read)?,
            cache_write: add_cost(first.cost.cache_write, second.cost.cache_write)?,
            total: add_cost(first.cost.total, second.cost.total)?,
            total_from_provider: Some(
                first.cost.total_from_provider == Some(true)
                    && second.cost.total_from_provider == Some(true),
            ),
        },
    })
}

fn add_tokens(first: u64, second: u64) -> Result<u64, Fault> {
    first.checked_add(second).ok_or(Fault::Overflow)
}

fn add_optional_tokens(first: Option<u64>, second: Option<u64>) -> Result<Option<u64>, Fault> {
    match (first, second) {
        (None, None) => Ok(None),
        _ => add_tokens(first.unwrap_or(0), second.unwrap_or(0)).map(Some),
    }
}

fn add_cost(first: f64, second: f64) -> Result<f64, Fault> {
    let sum = first + second;
    if !sum.is_finite() {
        return Err(Fault::Overflow);
    }
    Ok(sum)
}
