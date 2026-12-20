use crate::{
    adaptive::{Plan, activity::AdaptiveActivity},
    agent::types::{Block, Message, StopReason},
};
pub(crate) fn rank(
    root: &std::path::Path,
    plan: &Plan,
    activity: &AdaptiveActivity,
    msg: &Message,
) -> Option<(bool, usize, usize)> {
    if activity.draft.is_some() {
        return super::promotion::eligible(plan, activity, msg, root).then_some((true, 0, 0));
    }
    let Message::Assistant {
        content,
        stop_reason: StopReason::Stop,
        ..
    } = msg
    else {
        return None;
    };
    if content
        .iter()
        .any(|b| matches!(b, Block::ToolCall(_) | Block::Image { .. }))
    {
        return None;
    }
    let text = content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>();
    if text.trim().is_empty() || text.len() > 16000 {
        return None;
    }
    let (valid, passed, coverage) = activity.review.rank(&text);
    Some((
        valid && plan.check(content, activity.read_value).is_ok(),
        passed,
        coverage,
    ))
}
