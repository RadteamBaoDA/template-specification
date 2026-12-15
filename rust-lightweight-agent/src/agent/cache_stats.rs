//! Prompt cache statistics and waste tracking (MIT, see third_party/earendil/LICENSE).
//! Tracks prompt cache hit rate, missed tokens, idle TTL gaps, and cache waste cost.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::types::{Message, UserContent};
use crate::agent::usage::Usage;

pub const CACHE_TTL_MS: u64 = 5 * 60 * 1000;
const NOISE_FLOOR_TOKENS: u64 = 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheMiss {
    pub missed_tokens: u64,
    pub missed_cost: f64,
    pub idle_ms: u64,
    pub model_changed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheWasteTotals {
    pub missed_tokens: u64,
    pub missed_cost: f64,
    pub miss_count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStatsSummary {
    pub totals: CacheWasteTotals,
    pub total_input: u64,
    pub total_cache_read: u64,
    pub total_cache_write: u64,
    pub cache_hit_rate: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_miss: Option<CacheMiss>,
}

#[derive(Clone, Debug)]
struct PreviousRequest {
    prompt_tokens: u64,
    model_key: String,
    timestamp: u64,
    reported_cache: bool,
}

fn assistant_model_key(metadata: &crate::agent::types::Fields) -> String {
    let provider = metadata
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let model = metadata
        .get("responseModel")
        .or_else(|| metadata.get("model"))
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    format!("{provider}/{model}")
}

fn detect_miss(
    prev: Option<&PreviousRequest>,
    usage: &Usage,
    model_key: &str,
    timestamp: u64,
    default_cache_read_per_m: f64,
) -> Option<CacheMiss> {
    let prev = prev?;
    let prompt_tokens = usage.input + usage.cache_read + usage.cache_write;
    if prompt_tokens == 0 || (usage.cache_read + usage.cache_write == 0 && !prev.reported_cache) {
        return None;
    }
    let missed_tokens = prev
        .prompt_tokens
        .min(prompt_tokens)
        .saturating_sub(usage.cache_read);
    if missed_tokens <= NOISE_FLOOR_TOKENS {
        return None;
    }

    let paid_tokens = usage.input + usage.cache_write;
    let paid_per_token = if paid_tokens > 0 {
        (usage.cost.input + usage.cost.cache_write) / paid_tokens as f64
    } else {
        0.0
    };
    let read_per_token = if usage.cache_read > 0 {
        usage.cost.cache_read / usage.cache_read as f64
    } else {
        default_cache_read_per_m / 1_000_000.0
    };

    Some(CacheMiss {
        missed_tokens,
        missed_cost: (missed_tokens as f64) * (paid_per_token - read_per_token).max(0.0),
        idle_ms: timestamp.saturating_sub(prev.timestamp),
        model_changed: model_key != prev.model_key,
    })
}

fn is_compaction_summary_message(msg: &Message) -> bool {
    match msg {
        Message::User {
            content: UserContent::Text(text),
            ..
        } => text.trim_start().starts_with("<compaction_summary"),
        _ => false,
    }
}

pub fn compute_cache_stats(
    messages: &[Message],
    compaction_indices: &BTreeSet<usize>,
    default_cache_read_per_m: f64,
) -> CacheStatsSummary {
    let mut prev: Option<PreviousRequest> = None;
    let mut summary = CacheStatsSummary::default();

    for (idx, msg) in messages.iter().enumerate() {
        if compaction_indices.contains(&idx) || is_compaction_summary_message(msg) {
            prev = None;
            continue;
        }
        let Message::Assistant { metadata, .. } = msg else {
            continue;
        };
        let Some(raw_usage) = metadata.get("usage") else {
            continue;
        };
        let Ok(usage) = serde_json::from_value::<Usage>(raw_usage.clone()) else {
            continue;
        };

        summary.total_input += usage.input;
        summary.total_cache_read += usage.cache_read;
        summary.total_cache_write += usage.cache_write;

        let model_key = assistant_model_key(metadata);
        let timestamp = metadata
            .get("timestamp")
            .and_then(Value::as_u64)
            .unwrap_or(0);

        if let Some(miss) = detect_miss(
            prev.as_ref(),
            &usage,
            &model_key,
            timestamp,
            default_cache_read_per_m,
        ) {
            summary.totals.missed_tokens += miss.missed_tokens;
            summary.totals.missed_cost += miss.missed_cost;
            summary.totals.miss_count += 1;
            summary.last_miss = Some(miss);
        }

        let prompt_tokens = usage.input + usage.cache_read + usage.cache_write;
        if prompt_tokens > 0 {
            let reported = prev.as_ref().is_some_and(|p| p.reported_cache)
                || usage.cache_read + usage.cache_write > 0;
            prev = Some(PreviousRequest {
                prompt_tokens,
                model_key,
                timestamp,
                reported_cache: reported,
            });
        }
    }

    let denom = summary.total_input + summary.total_cache_read + summary.total_cache_write;
    if denom > 0 {
        summary.cache_hit_rate =
            ((summary.total_cache_read as f64 / denom as f64) * 1000.0).round() / 10.0;
    }

    summary
}
