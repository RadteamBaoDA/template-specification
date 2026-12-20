//! Only evaluate explicit comparisons and labelled scalar facts. Ambiguous prose goes to review.
use regex::Regex;
use rust_decimal::Decimal;
use std::{cmp::Ordering, sync::LazyLock};
use time::{Date, Month};

fn date(text: &str) -> Option<Date> {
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

fn scalar(text: &str) -> Option<(Decimal, &str)> {
    static VALUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(-?\d+(?:[.,]\d+)?)\s*(million|billion|triệu|tỷ)?\s*(%|usd|eur|vnd|days?|ngày)?$",
        )
        .unwrap()
    });
    let m = VALUE.captures(text.trim())?;
    let raw = &m[1];
    if raw.split_once(',').is_some_and(|(_, tail)| tail.len() == 3) {
        return None;
    }
    let n = Decimal::from_str_exact(&raw.replace(',', ".")).ok()?;
    let factor = match m.get(2).map(|s| s.as_str()) {
        Some("million" | "triệu") => 1_000_000,
        Some("billion" | "tỷ") => 1_000_000_000,
        _ => 1,
    };
    let unit = match m.get(3).map(|s| s.as_str()) {
        Some("days" | "day" | "ngày") => "days",
        Some(u) => u,
        _ => "",
    };
    Some((n.checked_mul(Decimal::from(factor))?, unit))
}

fn holds(order: Ordering, op: &str) -> bool {
    match op {
        ">" | "exceeds" | "above" | "vượt" | "lớn hơn" | "after" | "sau" => order.is_gt(),
        "<" | "below" | "less than" | "nhỏ hơn" | "before" | "trước" => order.is_lt(),
        ">=" | "≥" => !order.is_lt(),
        "<=" | "≤" => !order.is_gt(),
        _ => order.is_eq(),
    }
}

fn compare(claim: &str) -> Option<&'static str> {
    static DATES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\b(\d{4}-\d{2}-\d{2})\s*(before|after|trước|sau|>=|<=|>|<|=)\s*(\d{4}-\d{2}-\d{2})\b",
        )
        .unwrap()
    });
    static NUM: LazyLock<Regex> = LazyLock::new(|| {
        let value = r"-?\d+(?:[.,]\d+)?(?:\s*(?:million|billion|triệu|tỷ))?(?:\s*(?:%|usd|eur|vnd|days?|ngày))?";
        Regex::new(&format!(r"({value})\s*(>=|<=|≥|≤|>|<|=|exceeds|above|below|less than|vượt|lớn hơn|nhỏ hơn)\s*({value})")).unwrap()
    });
    for c in DATES.captures_iter(claim) {
        let (Some(a), Some(b)) = (date(&c[1]), date(&c[3])) else {
            return Some("INVALID_DATE");
        };
        if !holds(a.cmp(&b), &c[2]) {
            return Some("TEMPORAL_CONTRADICTION");
        }
    }
    for c in NUM.captures_iter(claim) {
        let span = c.get(0)?;
        let prefix = claim[..span.start()].trim_end();
        let suffix = claim[span.end()..].trim_start();
        if prefix.ends_with(['+', '-', '/', '*', '.', ','])
            || suffix.starts_with(['+', '-', '/', '*'])
            || prefix.ends_with("not")
            || prefix.ends_with("không")
        {
            continue;
        }
        let (Some((a, left)), Some((b, right))) = (scalar(&c[1]), scalar(&c[3])) else {
            continue;
        };
        if left != right {
            return Some("UNIT_MISMATCH");
        }
        if !holds(a.cmp(&b), &c[2]) {
            return Some("NUMERIC_CONTRADICTION");
        }
    }
    None
}

// A dated entry is an explicit effective version: YYYY-MM-DD | field: value.
fn fact(line: &str) -> Option<(Option<Date>, &str, (Decimal, &str))> {
    let (effective, body) = match line.split_once('|') {
        Some((d, body)) => (Some(date(d.trim())?), body),
        None => (None, line),
    };
    let (field, value) = body.split_once(':')?;
    let field = field.trim();
    if field.is_empty() || field.len() > 96 {
        return None;
    }
    Some((effective, field, scalar(value.trim_end_matches('.'))?))
}

pub(super) fn contradiction(claim: &str, sources: &[String]) -> Option<&'static str> {
    let claim = claim.to_lowercase();
    if let Some(code) = compare(&claim) {
        return Some(code);
    }
    let (as_of, key, value) = fact(&claim)?;
    let mut entries = Vec::new();
    for source in sources {
        for line in source.lines() {
            let body = line
                .split_once(": ")
                .filter(|(n, _)| n.parse::<usize>().is_ok())
                .map_or(line, |(_, s)| s);
            let body = body.to_lowercase();
            if let Some((effective, name, (n, unit))) = fact(&body)
                && name == key
                && as_of.is_none_or(|cutoff| effective.is_none_or(|d| d <= cutoff))
            {
                entries.push((effective, (n, unit.to_owned())));
            }
        }
    }
    let latest = entries.iter().map(|(d, _)| *d).max()?;
    let mut current = entries.iter().filter(|(d, _)| d.is_none() || *d == latest);
    let (_, expected) = current.next()?;
    if current.any(|(_, v)| v != expected) {
        return Some("SOURCE_CONFLICT");
    }
    if expected.1 != value.1 {
        return Some("UNIT_MISMATCH");
    }
    if expected.0 != value.0 {
        if entries
            .iter()
            .any(|(d, (n, u))| *d < latest && *n == value.0 && u == value.1)
        {
            return Some("SUPERSEDED_EVIDENCE");
        }
        return Some("FACT_MISMATCH");
    }
    None
}
