use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    ops::Range,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    agent::text::{TextReplacement, apply_replacements_to_original, normalize_to_lf},
    wire::Fault,
};

const MAX_SECTIONS: usize = 20;
const MAX_PATCH_FILES: usize = 20;
const MAX_PATCH_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
/// A one-based inclusive range in the original source.
pub struct LineRange {
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub path: String,
    pub base_hash: String,
    pub lines: LineRange,
    pub old_text: String,
    pub replacement: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub ordinal: u32,
    pub body: String,
    pub evidence_handles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Candidate {
    Document { sections: Vec<Section> },
    Patch { edits: Vec<Edit>, untested: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Text,
    Binary,
    Link,
}

/// Source metadata and bytes from the trusted job adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEntry {
    pub path: String,
    pub kind: EntryKind,
    pub bytes: Vec<u8>,
    pub redacted_lines: Vec<LineRange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchedFile<'a> {
    pub path: &'a str,
    pub original: &'a str,
    pub proposed: String,
}

pub fn check_path(path: &str, allowed: &[String]) -> Result<(), Fault> {
    check_allowed_path(path, &validate_paths(allowed.iter().map(String::as_str))?)
}

fn check_allowed_path(path: &str, validated: &BTreeSet<&str>) -> Result<(), Fault> {
    if !is_canonical_path(path) {
        return Err(Fault::Invalid);
    }
    if !validated.contains(path) {
        return Err(Fault::Denied);
    }
    Ok(())
}

fn is_canonical_path(path: &str) -> bool {
    !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|component| !matches!(component, "" | "." | ".."))
}

fn validate_paths<'a>(
    paths: impl IntoIterator<Item = &'a str>,
) -> Result<BTreeSet<&'a str>, Fault> {
    let mut files = BTreeSet::new();
    let mut spelling = BTreeMap::new();
    for path in paths {
        if !is_canonical_path(path) || !files.insert(path) {
            return Err(Fault::Invalid);
        }
        for end in path
            .match_indices('/')
            .map(|(index, _)| index)
            .chain(std::iter::once(path.len()))
        {
            let prefix = &path[..end];
            let is_file = end == path.len();
            let folded: String = prefix
                .chars()
                .flat_map(char::to_uppercase)
                .flat_map(char::to_lowercase)
                .collect();
            if let Some(seen) = spelling.insert(folded, (prefix, is_file))
                && seen != (prefix, is_file)
            {
                return Err(Fault::Invalid);
            }
        }
    }
    Ok(files)
}

/// Confirm citations against the evidence handles issued for the current job.
pub fn propose_document(
    sections: Vec<Section>,
    bound_evidence: &BTreeSet<String>,
) -> Result<Candidate, Fault> {
    if sections.len() > MAX_SECTIONS {
        return Err(Fault::Limit);
    }
    if sections.is_empty() {
        return Err(Fault::Invalid);
    }
    for (index, section) in sections.iter().enumerate() {
        if section.ordinal as usize != index + 1
            || section.body.trim().is_empty()
            || section.evidence_handles.is_empty()
        {
            return Err(Fault::Invalid);
        }
        if section
            .evidence_handles
            .iter()
            .any(|handle| handle.is_empty() || !bound_evidence.contains(handle))
        {
            return Err(Fault::Denied);
        }
    }
    Ok(Candidate::Document { sections })
}

/// Propose exact, in-memory edits and require the trusted adapter to measure their combined diff.
pub fn propose_patch(
    edits: Vec<Edit>,
    sources: &[SourceEntry],
    allowed: &[String],
    validate_diff_size: impl FnOnce(&[PatchedFile<'_>]) -> Result<usize, Fault>,
) -> Result<Candidate, Fault> {
    if edits.is_empty() {
        return Err(Fault::Invalid);
    }
    let candidate = Candidate::Patch {
        edits,
        untested: true,
    };
    serde_json::to_writer(ProposalBudget(MAX_PATCH_BYTES), &candidate).map_err(|err| {
        if err.is_io() {
            Fault::Limit
        } else {
            Fault::Invalid
        }
    })?;

    let Candidate::Patch { edits, .. } = &candidate else {
        unreachable!();
    };
    let allowed = validate_paths(allowed.iter().map(String::as_str))?;
    let mut by_path: BTreeMap<&str, Vec<&Edit>> = BTreeMap::new();
    for edit in edits {
        check_allowed_path(&edit.path, &allowed)?;
        by_path.entry(edit.path.as_str()).or_default().push(edit);
    }
    if by_path.len() > MAX_PATCH_FILES {
        return Err(Fault::Limit);
    }
    validate_paths(sources.iter().map(|source| source.path.as_str()))?;
    let sources: BTreeMap<_, _> = sources
        .iter()
        .map(|source| (source.path.as_str(), source))
        .collect();
    let files: Vec<_> = by_path
        .into_iter()
        .map(|(path, edits)| {
            let source = sources.get(path).ok_or(Fault::Denied)?;
            prepare_file(source, edits)
        })
        .collect::<Result<_, _>>()?;
    if validate_diff_size(&files)? > MAX_PATCH_BYTES {
        return Err(Fault::Limit);
    }
    Ok(candidate)
}

struct ProposalBudget(usize);

impl Write for ProposalBudget {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or_else(|| io::Error::other("patch proposal exceeds byte limit"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn prepare_file<'a>(source: &'a SourceEntry, edits: Vec<&Edit>) -> Result<PatchedFile<'a>, Fault> {
    if source.kind != EntryKind::Text || source.bytes.contains(&0) {
        return Err(Fault::Denied);
    }
    let original = std::str::from_utf8(&source.bytes).map_err(|_| Fault::Denied)?;
    let base_hash: String = Sha256::digest(&source.bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let normalized = normalize_to_lf(original);
    let mut boundaries = vec![0];
    for line in normalized.split_inclusive('\n') {
        boundaries.push(boundaries.last().unwrap() + line.len());
    }
    for span in &source.redacted_lines {
        line_bytes(&boundaries, *span)?;
    }

    let mut matched = Vec::new();
    for edit in edits {
        if edit.base_hash != base_hash {
            return Err(Fault::Stale);
        }
        let line_bytes = line_bytes(&boundaries, edit.lines)?;
        if source
            .redacted_lines
            .iter()
            .any(|span| span.start <= edit.lines.end && edit.lines.start <= span.end)
        {
            return Err(Fault::Denied);
        }
        let old_text = normalize_to_lf(&edit.old_text);
        let new_text = normalize_to_lf(&edit.replacement);
        if old_text.is_empty() || new_text == old_text || new_text.contains('\0') {
            return Err(Fault::Invalid);
        }
        let window = &normalized[line_bytes.clone()];
        let offset = exact_unique_match(window, &old_text)?;
        let start = line_bytes.start + offset;
        matched.push((start..start + old_text.len(), new_text.into_owned()));
    }
    matched.sort_unstable_by_key(|(range, _)| range.start);

    let mut position = 0;
    let mut utf16 = 0;
    let mut replacements = Vec::with_capacity(matched.len());
    for (range, new_text) in matched {
        if range.start < position {
            return Err(Fault::Invalid);
        }
        utf16 += normalized[position..range.start].encode_utf16().count();
        let match_length = normalized[range.clone()].encode_utf16().count();
        replacements.push(TextReplacement {
            match_index: utf16,
            match_length,
            new_text,
        });
        position = range.end;
        utf16 += match_length;
    }
    let proposed =
        apply_replacements_to_original(original, &replacements).map_err(|_| Fault::Invalid)?;
    if proposed == original {
        return Err(Fault::Invalid);
    }
    Ok(PatchedFile {
        path: &source.path,
        original,
        proposed,
    })
}

fn line_bytes(boundaries: &[usize], range: LineRange) -> Result<Range<usize>, Fault> {
    if range.start == 0 || range.start > range.end || range.end as usize >= boundaries.len() {
        return Err(Fault::Invalid);
    }
    Ok(boundaries[range.start as usize - 1]..boundaries[range.end as usize])
}

fn exact_unique_match(window: &str, old_text: &str) -> Result<usize, Fault> {
    let first = window.find(old_text).ok_or(Fault::Invalid)?;
    let next_scalar = first + old_text.chars().next().unwrap().len_utf8();
    if window[next_scalar..].contains(old_text) {
        return Err(Fault::Invalid);
    }
    Ok(first)
}
