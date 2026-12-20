//! Checked decimal expressions, units, comparisons and numeric derivations.
use regex::Regex;
use rust_decimal::Decimal;
use std::{cmp::Ordering, sync::LazyLock};
// Accept grouped thousands and decimal commas. A lone comma followed by
// three digits denotes grouping except for a zero integer part.
fn number(raw: &str) -> Option<Decimal> {
    let unsigned = raw.trim_start_matches('-');
    let decimal = match (unsigned.rfind('.'), unsigned.rfind(',')) {
        (Some(a), Some(b)) => Some(if a > b { '.' } else { ',' }),
        (Some(_), None) if unsigned.matches('.').count() == 1 => Some('.'),
        (None, Some(i))
            if unsigned.matches(',').count() == 1
                && (i == 1 && unsigned.starts_with('0') || unsigned.len() - i != 4) =>
        {
            Some(',')
        }
        _ => None,
    };
    let (integer, fraction) = match decimal {
        Some(sep) => unsigned.split_once(sep)?,
        None => (unsigned, ""),
    };
    let mut parts = integer.split([',', '.']);
    let first = parts.next()?;
    if first.is_empty()
        || (first.len() > 3 && first != integer)
        || parts.any(|part| part.len() != 3)
        || !fraction.bytes().all(|c| c.is_ascii_digit())
        || decimal.is_some() && fraction.is_empty()
    {
        return None;
    }
    let mut normalized = integer.replace([',', '.'], "");
    if raw.starts_with('-') {
        normalized.insert(0, '-')
    }
    if !fraction.is_empty() {
        normalized.push('.');
        normalized.push_str(fraction)
    }
    Decimal::from_str_exact(&normalized).ok()
}

pub(super) const VALUE: &str = r"-?\d+(?:[.,]\d+)*(?:\s*(?:million|billion|thousand|nghìn|triệu|tỷ))?(?:\s*(?:%|usd|eur|gbp|jpy|vnd|days?|ngày|months?|tháng|years?|năm))?";
pub(super) fn scalar(text: &str) -> Option<(Decimal, &str)> {
    static PARTS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(-?\d+(?:[.,]\d+)*)\s*(million|billion|thousand|nghìn|triệu|tỷ)?\s*(%|usd|eur|gbp|jpy|vnd|days?|ngày|months?|tháng|years?|năm)?$").unwrap()
    });
    let m = PARTS.captures(text.trim())?;
    let n = number(&m[1])?;
    let factor = match m.get(2).map(|s| s.as_str()) {
        Some("thousand" | "nghìn") => 1000,
        Some("million" | "triệu") => 1_000_000,
        Some("billion" | "tỷ") => 1_000_000_000,
        _ => 1,
    };
    let unit = match m.get(3).map(|s| s.as_str()) {
        Some("days" | "day" | "ngày") => "days",
        Some("month" | "tháng") => "months",
        Some("year" | "năm") => "years",
        Some(u) => u,
        _ => "",
    };
    Some((n.checked_mul(Decimal::from(factor))?, unit))
}

pub(super) fn holds(order: Ordering, op: &str) -> bool {
    match op {
        ">" | "exceeds" | "above" | "vượt" | "lớn hơn" | "after" | "sau" => order.is_gt(),
        "<" | "below" | "less than" | "nhỏ hơn" | "before" | "trước" => order.is_lt(),
        ">=" | "≥" => !order.is_lt(),
        "<=" | "≤" => !order.is_gt(),
        _ => order.is_eq(),
    }
}

// Precedence climbing with bounded input, depth and checked Decimal operations.
fn expression(input: &mut &str, min: u8, depth: u8) -> Option<Decimal> {
    if depth > 24 {
        return None;
    }
    *input = input.trim_start();
    let mut value = if let Some(rest) = input.strip_prefix('(') {
        *input = rest;
        let v = expression(input, 0, depth + 1)?;
        *input = input.trim_start().strip_prefix(')')?;
        v
    } else {
        let sign = usize::from(input.starts_with('-'));
        let end = sign
            + input[sign..]
                .bytes()
                .take_while(|c| c.is_ascii_digit() || matches!(c, b'.' | b','))
                .count();
        let v = number(&input[..end])?;
        *input = &input[end..];
        v
    };
    loop {
        *input = input.trim_start();
        let op = input.as_bytes().first().copied();
        let prec = match op {
            Some(b'+' | b'-') => 1,
            Some(b'*' | b'/') => 2,
            _ => break,
        };
        if prec < min {
            break;
        }
        *input = &input[1..];
        let rhs = expression(input, prec + 1, depth + 1)?;
        value = match op {
            Some(b'+') => value.checked_add(rhs),
            Some(b'-') => value.checked_sub(rhs),
            Some(b'*') => value.checked_mul(rhs),
            _ => value.checked_div(rhs),
        }?;
    }
    Some(value)
}
fn eval(mut input: &str) -> Option<Decimal> {
    if input.len() > 512 {
        return None;
    }
    let v = expression(&mut input, 0, 0)?;
    input.is_empty().then_some(v)
}
pub(super) fn compare(claim: &str) -> Option<&'static str> {
    static ISO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{4}-\d{2}-\d{2}\b").unwrap());
    static NUM: LazyLock<Regex> = LazyLock::new(|| {
        let value = VALUE;
        Regex::new(&format!(r"({value})\s*(>=|<=|≥|≤|>|<|=|exceeds|above|below|less than|vượt|lớn hơn|nhỏ hơn)\s*({value})")).unwrap()
    });
    let claim = ISO.replace_all(claim, " DATE ");
    static EQUATION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"([0-9(+-][0-9.,()+*/ \t-]*)\s*(>=|<=|≥|≤|>|<|=)\s*([0-9(+-][0-9.,()+*/ \t-]*)")
            .unwrap()
    });
    for c in EQUATION.captures_iter(&claim) {
        let left = c[1].trim();
        let right = c[3].trim().trim_end_matches(['.', ',']);
        if ![left, right].iter().any(|s| {
            s.trim_start_matches('-')
                .contains(['+', '-', '/', '*', '('])
        }) {
            continue;
        }
        let (Some(a), Some(b)) = (eval(left), eval(right)) else {
            return Some("INVALID_ARITHMETIC");
        };
        if !holds(a.cmp(&b), &c[2]) {
            return Some("NUMERIC_CONTRADICTION");
        }
    }
    for c in NUM.captures_iter(&claim) {
        let span = c.get(0)?;
        let prefix = claim[..span.start()].trim_end();
        let suffix = claim[span.end()..].trim_start();
        if prefix.ends_with(['+', '-', '/', '*', '.', ',', '('])
            || suffix.starts_with(['+', '-', '/', '*', ')'])
            || prefix.ends_with("not")
            || prefix.ends_with("không")
        {
            continue;
        }
        let (Some((a, left)), Some((b, right))) = (scalar(&c[1]), scalar(&c[3])) else {
            return Some("INVALID_NUMBER");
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

pub(super) fn derived(claim: &str, quote: &str, task: &str, calculation: Option<&str>) -> bool {
    static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:[.,]\d+)*").unwrap());
    let Ok(json) = serde_json::from_str::<serde_json::Value>(claim) else {
        return false;
    };
    if json.as_object().is_none_or(|o| o.len() != 1)
        || crate::achl::reject_duplicate_json_keys(claim.as_bytes()).is_err()
    {
        return false;
    }
    let Some(answer) = json["answer"].as_i64().map(Decimal::from) else {
        return false;
    };
    let Some(expr) = calculation else {
        return quote
            .split_whitespace()
            .any(|token| number(token) == Some(answer));
    };
    if eval(expr) != Some(answer) {
        return false;
    }
    let values = |s: &str| {
        NUM.find_iter(s)
            .filter_map(|v| number(v.as_str()))
            .collect::<std::collections::BTreeSet<_>>()
    };
    let evidence = values(quote);
    let parameters = values(task);
    let operands = values(expr);
    !operands.is_disjoint(&evidence)
        && operands
            .iter()
            .all(|v| evidence.contains(v) || parameters.contains(v))
}
