//! Edit replacement application (replacer chain, byte-exact splice) and unified diff generation
//! (MIT, see third_party/earendil/LICENSE).

use crate::agent::frontmatter::split_bom;
use crate::agent::text::normalize_to_lf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditOp {
    pub old_text: String,
    pub new_text: String,
    pub replace_all: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedEdit {
    pub updated: String,
    pub unified_diff: String,
    pub first_changed_line: Option<usize>,
}

const ERR_NOT_FOUND: &str = "Could not find oldText in the file. It must match exactly, including whitespace, indentation, and line endings.";
const ERR_MULTIPLE: &str = "Found multiple matches for oldText. Provide more surrounding context to make the match unique, or set replaceAll.";
const ERR_IDENTICAL: &str = "No changes to apply: oldText and newText are identical.";
const ERR_EMPTY: &str =
    "oldText cannot be empty when editing an existing file. Use write for a full-file replacement.";
const ERR_DISPROPORTIONATE: &str = "Refusing replacement because the matched span is much larger than oldText. Provide a more precise oldText.";

type Replacer = for<'a> fn(&'a str, &'a str) -> Vec<&'a str>;

/// Opencode-style chain subset: each replacer yields candidate substrings of the body.
const REPLACERS: [Replacer; 5] = [
    simple,
    line_trimmed,
    whitespace_normalized,
    indentation_flexible,
    trimmed_boundary,
];

fn simple<'a>(_body: &'a str, find: &'a str) -> Vec<&'a str> {
    vec![find]
}

/// Byte ranges of each line, excluding its `\n` / `\r\n` terminator.
fn line_spans(body: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = 0;
    for (i, b) in body.bytes().enumerate() {
        if b == b'\n' {
            let end = if i > start && body.as_bytes()[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            spans.push((start, end));
            start = i + 1;
        }
    }
    spans.push((start, body.len()));
    spans
}

fn line_trimmed<'a>(body: &'a str, find: &'a str) -> Vec<&'a str> {
    let lines = line_spans(body);
    let mut search: Vec<&str> = find.split('\n').collect();
    let trailing_newline = search.last() == Some(&"");
    if trailing_newline {
        search.pop();
    }
    let mut out = Vec::new();
    if search.is_empty() || search.len() > lines.len() {
        return out;
    }
    for i in 0..=lines.len() - search.len() {
        let ok = search
            .iter()
            .enumerate()
            .all(|(j, s)| body[lines[i + j].0..lines[i + j].1].trim() == s.trim());
        if ok {
            let start = lines[i].0;
            let mut end = lines[i + search.len() - 1].1;
            if trailing_newline {
                if body[end..].starts_with("\r\n") {
                    end += 2;
                } else if body[end..].starts_with('\n') {
                    end += 1;
                }
            }
            out.push(&body[start..end]);
        }
    }
    out
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Find `words` separated by one-or-more whitespace chars, anywhere inside `line`.
fn find_word_run<'a>(line: &'a str, words: &[&str]) -> Option<&'a str> {
    for (start, _) in line.char_indices() {
        let mut pos = start;
        let mut ok = true;
        for (k, w) in words.iter().enumerate() {
            if k > 0 {
                let rest = &line[pos..];
                let trimmed = rest.trim_start();
                if trimmed.len() == rest.len() {
                    ok = false;
                    break;
                }
                pos += rest.len() - trimmed.len();
            }
            if !line[pos..].starts_with(w) {
                ok = false;
                break;
            }
            pos += w.len();
        }
        if ok {
            return Some(&line[start..pos]);
        }
    }
    None
}

fn whitespace_normalized<'a>(body: &'a str, find: &'a str) -> Vec<&'a str> {
    let norm_find = collapse_ws(find);
    let mut out = Vec::new();
    if norm_find.is_empty() {
        return out;
    }
    let lines = line_spans(body);
    let words: Vec<&str> = find.split_whitespace().collect();
    for &(s, e) in &lines {
        let line = &body[s..e];
        let norm = collapse_ws(line);
        if norm == norm_find {
            out.push(line);
        } else if norm.contains(&norm_find)
            && let Some(m) = find_word_run(line, &words)
        {
            out.push(m);
        }
    }
    let n = find.split('\n').count();
    if n > 1 && n <= lines.len() {
        for i in 0..=lines.len() - n {
            let block = &body[lines[i].0..lines[i + n - 1].1];
            if collapse_ws(block) == norm_find {
                out.push(block);
            }
        }
    }
    out
}

fn remove_indentation(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let min_indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.chars().take_while(|c| c.is_whitespace()).count())
        .min();
    let Some(min_indent) = min_indent else {
        return text.to_owned();
    };
    lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                *l
            } else {
                match l.char_indices().nth(min_indent) {
                    Some((i, _)) => &l[i..],
                    None => "",
                }
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn indentation_flexible<'a>(body: &'a str, find: &'a str) -> Vec<&'a str> {
    let norm_find = remove_indentation(find);
    let lines = line_spans(body);
    let n = find.split('\n').count();
    let mut out = Vec::new();
    if n > lines.len() {
        return out;
    }
    for i in 0..=lines.len() - n {
        let block = &body[lines[i].0..lines[i + n - 1].1];
        if remove_indentation(block) == norm_find {
            out.push(block);
        }
    }
    out
}

fn trimmed_boundary<'a>(body: &'a str, find: &'a str) -> Vec<&'a str> {
    let trimmed = find.trim();
    let mut out = Vec::new();
    if trimmed == find {
        return out;
    }
    if body.contains(trimmed) {
        out.push(trimmed);
    }
    let lines = line_spans(body);
    let n = find.split('\n').count();
    if n <= lines.len() {
        for i in 0..=lines.len() - n {
            let block = &body[lines[i].0..lines[i + n - 1].1];
            if block.trim() == trimmed {
                out.push(block);
            }
        }
    }
    out
}

fn is_disproportionate(span: &str, old: &str) -> bool {
    let old_lines = old.split('\n').count();
    let span_lines = span.split('\n').count();
    if span_lines >= (old_lines + 3).max(old_lines * 2) {
        return true;
    }
    if old_lines == 1 {
        return false;
    }
    let old_len = old.trim().chars().count();
    span.trim().chars().count() > (old_len + 500).max(old_len * 4)
}

/// Group `(candidate_index, start, end)` hits into sites: overlapping spans are one place.
/// Each site yields its span from the lowest candidate index (earliest start on ties).
fn site_spans(mut hits: Vec<(usize, usize, usize)>) -> Vec<(usize, usize)> {
    hits.sort_by_key(|&(_, s, e)| (s, e));
    // (representative span, its candidate index, site end)
    let mut sites: Vec<((usize, usize), usize, usize)> = Vec::new();
    for (c, s, e) in hits {
        match sites.last_mut() {
            Some((rep, rep_c, end)) if s < *end => {
                if c < *rep_c {
                    *rep = (s, e);
                    *rep_c = c;
                }
                *end = (*end).max(e);
            }
            _ => sites.push(((s, e), c, e)),
        }
    }
    sites.into_iter().map(|(rep, _, _)| rep).collect()
}

/// Resolve one edit to byte spans of `body` (all occurrences when `replace_all`).
/// Within a replacer, candidates that overlap form one site; several sites are ambiguous
/// (`replace_all` edits every site).
fn locate(body: &str, old: &str, replace_all: bool) -> Result<Vec<(usize, usize)>, &'static str> {
    let mut found = false;
    for replacer in REPLACERS {
        let mut hits = Vec::new();
        for (cand_idx, cand) in replacer(body, old).into_iter().enumerate() {
            let mut any = false;
            for (i, m) in body.match_indices(cand) {
                any = true;
                hits.push((cand_idx, i, i + m.len()));
            }
            if !any {
                continue;
            }
            found = true;
            if is_disproportionate(cand, old) {
                return Err(ERR_DISPROPORTIONATE);
            }
        }
        if hits.is_empty() {
            continue;
        }
        let sites = site_spans(hits);
        if sites.len() == 1 || replace_all {
            return Ok(sites);
        }
        return Err(ERR_MULTIPLE);
    }
    Err(if found { ERR_MULTIPLE } else { ERR_NOT_FOUND })
}

pub fn apply_edits_to_original_content(raw: &str, edits: &[EditOp]) -> Result<AppliedEdit, String> {
    if edits.is_empty() {
        return Err("Edit requires at least one replacement.".into());
    }
    let (bom, body) = split_bom(raw);
    let crlf = body.contains("\r\n");
    let to_file_endings = |t: &str| {
        let lf = normalize_to_lf(t);
        if crlf {
            lf.replace('\n', "\r\n")
        } else {
            lf.into_owned()
        }
    };

    // (start, end, edit index, replacement)
    let mut spans: Vec<(usize, usize, usize, String)> = Vec::new();
    for (idx, edit) in edits.iter().enumerate() {
        let prefix = if edits.len() > 1 {
            format!("edits[{idx}]: ")
        } else {
            String::new()
        };
        if edit.old_text.is_empty() {
            return Err(format!("{prefix}{ERR_EMPTY}"));
        }
        if edit.old_text == edit.new_text {
            return Err(format!("{prefix}{ERR_IDENTICAL}"));
        }
        let old = to_file_endings(&edit.old_text);
        let new = to_file_endings(&edit.new_text);
        let found = locate(body, &old, edit.replace_all).map_err(|e| format!("{prefix}{e}"))?;
        for (s, e) in found {
            spans.push((s, e, idx, new.clone()));
        }
    }

    spans.sort_by_key(|(s, e, ..)| (*s, *e));
    for pair in spans.windows(2) {
        if pair[0].1 > pair[1].0 {
            let (a, b) = (pair[0].2.min(pair[1].2), pair[0].2.max(pair[1].2));
            return Err(format!(
                "edits[{a}] and edits[{b}] overlap. Merge them into one edit."
            ));
        }
    }

    let mut updated_body = String::with_capacity(body.len());
    let mut pos = 0;
    for (s, e, _, new) in &spans {
        updated_body.push_str(&body[pos..*s]);
        updated_body.push_str(new);
        pos = *e;
    }
    updated_body.push_str(&body[pos..]);

    let (unified_diff, first_changed_line) =
        build_unified_diff(&normalize_to_lf(body), &normalize_to_lf(&updated_body), 3);
    Ok(AppliedEdit {
        updated: format!("{bom}{updated_body}"),
        unified_diff,
        first_changed_line,
    })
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

    #[derive(Clone, Copy)]
    enum Op<'a> {
        Equal(&'a str, usize, usize),
        Delete(&'a str, usize),
        Insert(&'a str, usize),
    }

    // Common prefix/suffix are Equal without LCS; the LCS runs only on the middle.
    let prefix = old_lines
        .iter()
        .zip(&new_lines)
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = old_lines[prefix..]
        .iter()
        .rev()
        .zip(new_lines[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_mid = &old_lines[prefix..n - suffix];
    let new_mid = &new_lines[prefix..m - suffix];
    let (mn, mm) = (old_mid.len(), new_mid.len());

    let mut ops = Vec::with_capacity(n.max(m));
    for (k, line) in old_lines[..prefix].iter().enumerate() {
        ops.push(Op::Equal(line, k + 1, k + 1));
    }
    if mn * mm <= 4_000_000 {
        let mut lcs = vec![vec![0usize; mm + 1]; mn + 1];
        for i in (0..mn).rev() {
            for j in (0..mm).rev() {
                lcs[i][j] = if old_mid[i] == new_mid[j] {
                    lcs[i + 1][j + 1] + 1
                } else {
                    lcs[i + 1][j].max(lcs[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < mn && j < mm {
            let (old_no, new_no) = (prefix + i + 1, prefix + j + 1);
            if old_mid[i] == new_mid[j] {
                ops.push(Op::Equal(old_mid[i], old_no, new_no));
                i += 1;
                j += 1;
            } else if lcs[i + 1][j] >= lcs[i][j + 1] {
                ops.push(Op::Delete(old_mid[i], old_no));
                i += 1;
            } else {
                ops.push(Op::Insert(new_mid[j], new_no));
                j += 1;
            }
        }
        while i < mn {
            ops.push(Op::Delete(old_mid[i], prefix + i + 1));
            i += 1;
        }
        while j < mm {
            ops.push(Op::Insert(new_mid[j], prefix + j + 1));
            j += 1;
        }
    } else {
        // Too large for an LCS table: one hunk replacing the whole middle.
        for (i, line) in old_mid.iter().enumerate() {
            ops.push(Op::Delete(line, prefix + i + 1));
        }
        for (j, line) in new_mid.iter().enumerate() {
            ops.push(Op::Insert(line, prefix + j + 1));
        }
    }
    for (k, line) in old_lines.iter().enumerate().take(n).skip(n - suffix) {
        ops.push(Op::Equal(line, k + 1, k + m + 1 - n));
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
