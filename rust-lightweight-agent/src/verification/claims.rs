//! Claim segmentation and evidence matching.
use super::{
    consistency::fact,
    numeric::{VALUE, scalar},
};
use regex::Regex;
use std::sync::LazyLock;
// Check the quoted line, not just its substring. A quote that omits "not"
// or substitutes another entity cannot substantiate the claim.
pub(super) fn grounded(claim: &str, quote: &str, source: &str, task: bool) -> bool {
    static VALUES: LazyLock<Regex> = LazyLock::new(|| Regex::new(VALUE).unwrap());
    static NEG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(?:no|not|never|cannot|prohibited|denied|không|cấm|chưa)\b").unwrap()
    });
    static COMMAND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:read|verify|check|compare|confirm|review|calculate|đọc|kiểm tra|xác nhận)\b",
        )
        .unwrap()
    });
    let claim = claim.to_lowercase();
    let quote = quote.to_lowercase();
    let source = source.to_lowercase();
    if task && COMMAND.is_match(quote.trim()) && !quote.contains(':') {
        return false;
    }
    let Some(offset) = source.find(&quote) else {
        return false;
    };
    let start = source[..offset].rfind(['\n', ';']).map_or(0, |i| i + 1);
    let end = offset + quote.len();
    let end = source[end..]
        .find(['\n', ';'])
        .map_or(source.len(), |n| end + n);
    let line = &source[start..end];
    if task && COMMAND.is_match(line.trim()) && !line.contains(':') {
        return false;
    }
    static EXCEPTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(?:unless|except|subject to|provided that|trừ khi|ngoại trừ)\b").unwrap()
    });
    if EXCEPTION.is_match(line) && !EXCEPTION.is_match(&claim) {
        return false;
    }
    if NEG.is_match(&claim) != NEG.is_match(line) {
        return false;
    }
    if let Some((_, field, (n, unit))) = fact(&claim) {
        if !quote.contains(field) {
            return false;
        }
        if !VALUES
            .find_iter(&quote)
            .any(|v| scalar(v.as_str()) == Some((n, unit)))
        {
            return false;
        }
        if let Some((_, other, value)) = fact(line)
            && (other != field || value != (n, unit))
        {
            return false;
        }
        return true;
    }

    if claim.starts_with('{') {
        return quote.contains(&claim);
    }
    let values = VALUES
        .find_iter(&quote)
        .filter_map(|v| scalar(v.as_str()))
        .collect::<std::collections::BTreeSet<_>>();
    if VALUES
        .find_iter(&claim)
        .any(|v| scalar(v.as_str()).is_none_or(|n| !values.contains(&n)))
    {
        return false;
    }
    // Keep actor, action and object in order. A shared bag of words does
    // not imply the same direction of payment or obligation.
    let words = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty() && !matches!(*word, "the" | "a" | "an"))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let tokens = words(&claim);
    !tokens.is_empty() && words(&quote).windows(tokens.len()).any(|w| w == tokens)
}

pub(super) fn atomic(text: &str) -> Vec<&str> {
    static JOIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\s+(?:and|but|và|nhưng)\s+").unwrap());
    segments(text)
        .into_iter()
        .flat_map(|s| {
            if !s.starts_with('{') && (s.matches(':').count() > 1 || s.matches(" is ").count() > 1)
            {
                JOIN.split(s).collect::<Vec<_>>()
            } else {
                vec![s]
            }
        })
        .collect()
}

pub(super) fn segments(text: &str) -> Vec<&str> {
    text.split(['\n', ';'])
        .flat_map(|line| line.split(". "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}
