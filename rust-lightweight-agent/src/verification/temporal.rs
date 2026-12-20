//! Calendar validation and explicit temporal comparisons.
use super::numeric::holds;
use regex::Regex;
use std::sync::LazyLock;
use time::{Date, Month};
pub(super) fn date(text: &str) -> Option<Date> {
    let (year, rest) = text.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    Date::from_calendar_date(
        year.parse().ok()?,
        Month::try_from(month.parse::<u8>().ok()?).ok()?,
        day.parse().ok()?,
    )
    .ok()
}

pub(super) fn compare(claim: &str) -> Option<&'static str> {
    static ISO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{4}-\d{2}-\d{2}\b").unwrap());
    static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(\d{4}-q[1-4])\s*(before|after|trước|sau|>=|<=|>|<|=)\s*(\d{4}-q[1-4])\b")
            .unwrap()
    });
    if ISO.find_iter(claim).any(|m| date(m.as_str()).is_none()) {
        return Some("INVALID_DATE");
    }
    for c in PERIOD.captures_iter(claim) {
        if !holds(c[1].cmp(&c[3]), &c[2]) {
            return Some("TEMPORAL_CONTRADICTION");
        }
    }
    static DATES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\b(\d{4}-\d{2}-\d{2})\s*(before|after|trước|sau|>=|<=|>|<|=)\s*(\d{4}-\d{2}-\d{2})\b",
        )
        .unwrap()
    });
    for c in DATES.captures_iter(claim) {
        let (Some(a), Some(b)) = (date(&c[1]), date(&c[3])) else {
            return Some("INVALID_DATE");
        };
        if !holds(a.cmp(&b), &c[2]) {
            return Some("TEMPORAL_CONTRADICTION");
        }
    }

    None
}
