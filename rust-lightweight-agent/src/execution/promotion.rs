//! A proposal is never applied here. The normal host rechecks the draft, permissions and hooks.
use crate::{
    adaptive::{Plan, activity::AdaptiveActivity},
    agent::types::{Block, Message, StopReason},
};
use std::path::Path;
pub(crate) fn eligible(
    plan: &Plan,
    activity: &AdaptiveActivity,
    msg: &Message,
    root: &Path,
) -> bool {
    let Message::Assistant {
        content,
        stop_reason: StopReason::ToolUse,
        ..
    } = msg
    else {
        return false;
    };
    let [Block::ToolCall(call)] = content.as_slice() else {
        return false;
    };
    let Some(name) = call.arguments.get("path").and_then(|v| v.as_str()) else {
        return false;
    };
    let Some(text) = call.arguments.get("content").and_then(|v| v.as_str()) else {
        return false;
    };
    let Some(draft) = activity.draft.as_ref() else {
        return false;
    };
    if call.name != "write"
        || call.arguments.len() != 2
        || text.len() > 65536
        || activity.repair_target.as_deref().is_some_and(|s| s != name)
        || !draft.get(name).is_some_and(|bytes| {
            activity.written.get(name) == Some(&crate::achl::sha256_hex(bytes))
                && bytes != text.as_bytes()
        })
    {
        return false;
    }
    let mut files = draft.clone();
    files.insert(name.into(), text.as_bytes().to_vec());
    plan.verify(root, &files).is_ok()
}
