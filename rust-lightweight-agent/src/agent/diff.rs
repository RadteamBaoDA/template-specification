//! Fuzzy text matching, edit replacement application, and unified diff generation
//! edit application, and unified diff generation (MIT, see third_party/earendil/LICENSE).

use crate::agent::frontmatter::split_bom;
use crate::agent::text::{TextReplacement, apply_replacements_to_original, normalize_to_lf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditOp {
    pub old_text: String,
    pub new_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedEdit {
    pub updated: String,
    pub unified_diff: String,
    pub first_changed_line: Option<usize>,
}

pub fn normalize_for_fuzzy_match(text: &str) -> String {
    let stripped_lines: Vec<String> = text
        .split('\n')
        .map(|line| line.trim_end().to_owned())
        .collect();
    let joined = stripped_lines.join("\n");
    let mut out = String::with_capacity(joined.len());
    for ch in joined.chars() {
        let mapped = match ch {
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => '"',
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}'
            | '\u{2212}' => '-',
            '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => ' ',
            other => other,
        };
        out.push(mapped);
    }
    out
}

pub fn apply_edits_to_original_content(raw: &str, edits: &[EditOp]) -> Result<AppliedEdit, String> {
    if edits.is_empty() {
        return Err("Edit requires at least one replacement.".into());
    }
    let (bom, content) = split_bom(raw);
    let normalized = normalize_to_lf(content);
    let fuzzy_content = normalize_for_fuzzy_match(&normalized);
    let mut use_fuzzy = false;

    let mut matched_ranges: Vec<(usize, usize, String)> = Vec::with_capacity(edits.len());
    for (idx, edit) in edits.iter().enumerate() {
        let old_norm = normalize_to_lf(&edit.old_text);
        let new_norm = normalize_to_lf(&edit.new_text);
        if old_norm.is_empty() {
            return Err(format!("Edit #{idx}: oldText must not be empty."));
        }
        if let Some((start, end)) = find_unique_byte_range(&normalized, &old_norm)? {
            matched_ranges.push((start, end, new_norm.into_owned()));
        } else {
            let fuzzy_old = normalize_for_fuzzy_match(&old_norm);
            let fuzzy_matches = find_all_byte_ranges(&fuzzy_content, &fuzzy_old);
            if fuzzy_matches.is_empty() {
                return Err(format!(
                    "Could not find the exact text in file for edit #{idx}."
                ));
            }
            if fuzzy_matches.len() > 1 {
                return Err(format!(
                    "Found {} occurrences of oldText for edit #{idx}; oldText must be unique.",
                    fuzzy_matches.len()
                ));
            }
            use_fuzzy = true;
            let (fstart, fend) = fuzzy_matches[0];
            matched_ranges.push((fstart, fend, new_norm.into_owned()));
        }
    }

    matched_ranges.sort_by_key(|(start, _, _)| *start);
    for pair in matched_ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(
                "Edits overlap or are nested; merge adjacent changes into one edit.".into(),
            );
        }
    }

    let base_for_utf16: &str = if use_fuzzy {
        &fuzzy_content
    } else {
        normalized.as_ref()
    };

    let mut byte_pos = 0usize;
    let mut utf16_pos = 0usize;
    let mut replacements = Vec::with_capacity(matched_ranges.len());
    for (start, end, new_text) in &matched_ranges {
        utf16_pos += base_for_utf16[byte_pos..*start].encode_utf16().count();
        let match_len = base_for_utf16[*start..*end].encode_utf16().count();
        replacements.push(TextReplacement {
            match_index: utf16_pos,
            match_length: match_len,
            new_text: new_text.clone(),
        });
        byte_pos = *end;
        utf16_pos += match_len;
    }

    let updated_body = if use_fuzzy {
        let mut out = fuzzy_content.clone();
        for (start, end, new_text) in matched_ranges.iter().rev() {
            out.replace_range(*start..*end, new_text);
        }
        out
    } else {
        apply_replacements_to_original(content, &replacements)
            .map_err(|_| "Invalid UTF-16 replacement offset.".to_owned())?
    };

    let old_lf = normalized.as_ref();
    let new_lf_owned = normalize_to_lf(&updated_body);
    let new_lf = new_lf_owned.as_ref();
    if old_lf == new_lf {
        return Err("No changes made to file; replacement produced identical content.".into());
    }

    let (unified_diff, first_changed_line) = build_unified_diff(old_lf, new_lf, 3);
    Ok(AppliedEdit {
        updated: format!("{bom}{updated_body}"),
        unified_diff,
        first_changed_line,
    })
}

fn find_unique_byte_range(haystack: &str, needle: &str) -> Result<Option<(usize, usize)>, String> {
    let matches = find_all_byte_ranges(haystack, needle);
    match matches.len() {
        0 => Ok(None),
        1 => Ok(Some(matches[0])),
        count => Err(format!(
            "Found {count} occurrences of oldText; oldText must be unique."
        )),
    }
}

fn find_all_byte_ranges(haystack: &str, needle: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut offset = 0usize;
    while let Some(pos) = haystack[offset..].find(needle) {
        let start = offset + pos;
        let end = start + needle.len();
        ranges.push((start, end));
        offset = start + needle.chars().next().map_or(1, char::len_utf8);
    }
    ranges
}

pub fn build_unified_diff(
    old_lf: &str,
    new_lf: &str,
    context_lines: usize,
) -> (String, Option<usize>) {
    let old_lines: Vec<&str> = old_lf.split('\n').collect();
    let new_lines: Vec<&str> = new_lf.split('\n').collect();

    let n = old_lines.len();
    let m = new_lines.len();
    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if old_lines[i] == new_lines[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }

    #[derive(Clone, Copy)]
    enum Op<'a> {
        Equal(&'a str, usize, usize),
        Delete(&'a str, usize),
        Insert(&'a str, usize),
    }

    let mut ops = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            ops.push(Op::Equal(old_lines[i], i + 1, j + 1));
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            ops.push(Op::Delete(old_lines[i], i + 1));
            i += 1;
        } else {
            ops.push(Op::Insert(new_lines[j], j + 1));
            j += 1;
        }
    }
    while i < n {
        ops.push(Op::Delete(old_lines[i], i + 1));
        i += 1;
    }
    while j < m {
        ops.push(Op::Insert(new_lines[j], j + 1));
        j += 1;
    }

    let first_changed_line = ops.iter().find_map(|op| match *op {
        Op::Insert(_, line) => Some(line),
        Op::Delete(_, line) => Some(line),
        Op::Equal(..) => None,
    });

    let mut out = String::new();
    let mut idx = 0usize;
    while idx < ops.len() {
        if matches!(ops[idx], Op::Equal(..)) {
            idx += 1;
            continue;
        }
        let hunk_start = idx.saturating_sub(context_lines);
        let mut hunk_end = idx + 1;
        while hunk_end < ops.len() {
            if !matches!(ops[hunk_end], Op::Equal(..)) {
                hunk_end += 1;
                continue;
            }
            let next_change = ops[hunk_end..]
                .iter()
                .position(|op| !matches!(op, Op::Equal(..)));
            if let Some(gap) = next_change
                && gap <= context_lines * 2
            {
                hunk_end += gap + 1;
            } else {
                hunk_end = (hunk_end + context_lines).min(ops.len());
                break;
            }
        }
        let hunk = &ops[hunk_start..hunk_end];
        let old_start = hunk
            .iter()
            .find_map(|op| match *op {
                Op::Equal(_, o, _) | Op::Delete(_, o) => Some(o),
                Op::Insert(..) => None,
            })
            .unwrap_or(1);
        let new_start = hunk
            .iter()
            .find_map(|op| match *op {
                Op::Equal(_, _, nw) | Op::Insert(_, nw) => Some(nw),
                Op::Delete(..) => None,
            })
            .unwrap_or(1);
        let old_count = hunk
            .iter()
            .filter(|op| matches!(op, Op::Equal(..) | Op::Delete(..)))
            .count();
        let new_count = hunk
            .iter()
            .filter(|op| matches!(op, Op::Equal(..) | Op::Insert(..)))
            .count();
        out.push_str(&format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
        ));
        for op in hunk {
            match *op {
                Op::Equal(line, _, _) => {
                    out.push(' ');
                    out.push_str(line);
                    out.push('\n');
                }
                Op::Delete(line, _) => {
                    out.push('-');
                    out.push_str(line);
                    out.push('\n');
                }
                Op::Insert(line, _) => {
                    out.push('+');
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
        idx = hunk_end;
    }

    (out, first_changed_line)
}
