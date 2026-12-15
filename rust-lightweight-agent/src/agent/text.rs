//! Bounded line/byte text truncation and LF normalization utilities (MIT, see third_party/earendil/LICENSE).

use std::{borrow::Cow, iter::Peekable, str::CharIndices};

pub const DEFAULT_MAX_LINES: usize = 2_000;
pub const DEFAULT_MAX_BYTES: usize = 50 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TruncationOptions {
    pub max_lines: usize,
    pub max_bytes: usize,
}

impl Default for TruncationOptions {
    fn default() -> Self {
        Self {
            max_lines: DEFAULT_MAX_LINES,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TruncationLimit {
    Lines,
    Bytes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TruncationResult {
    pub content: String,
    pub truncated: bool,
    pub truncated_by: Option<TruncationLimit>,
    pub total_lines: usize,
    pub total_bytes: usize,
    pub output_lines: usize,
    pub output_bytes: usize,
    pub last_line_partial: bool,
    pub first_line_exceeds_limit: bool,
    pub max_lines: usize,
    pub max_bytes: usize,
}

impl TruncationResult {
    fn new(content: &str, total_lines: usize, options: TruncationOptions) -> Self {
        let total_bytes = content.len();
        let truncated = total_lines > options.max_lines || total_bytes > options.max_bytes;
        let (content, output_lines, output_bytes) = if truncated {
            (String::new(), 0, 0)
        } else {
            (content.to_owned(), total_lines, total_bytes)
        };
        Self {
            content,
            truncated,
            truncated_by: truncated.then_some(TruncationLimit::Lines),
            total_lines,
            total_bytes,
            output_lines,
            output_bytes,
            last_line_partial: false,
            first_line_exceeds_limit: false,
            max_lines: options.max_lines,
            max_bytes: options.max_bytes,
        }
    }

    fn with_lines(mut self, lines: &[&str]) -> Self {
        self.content = lines.join("\n");
        self.output_lines = lines.len();
        self.output_bytes = self.content.len();
        self
    }
}

/// A replacement in the LF-normalized source, addressed in UTF-16 code units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextReplacement {
    pub match_index: usize,
    pub match_length: usize,
    pub new_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidReplacementRange;

pub fn truncate_head(content: &str, options: TruncationOptions) -> TruncationResult {
    let lines: Vec<_> = content.split_terminator('\n').collect();
    let mut result = TruncationResult::new(content, lines.len(), options);
    if !result.truncated {
        return result;
    }

    if lines
        .first()
        .is_some_and(|line| line.len() > options.max_bytes)
    {
        result.truncated_by = Some(TruncationLimit::Bytes);
        result.first_line_exceeds_limit = true;
        return result;
    }

    let mut output_bytes = 0;
    let mut output_lines = 0;
    for (index, line) in lines.iter().take(options.max_lines).enumerate() {
        let line_bytes = line.len() + usize::from(index > 0);
        if line_bytes > options.max_bytes - output_bytes {
            result.truncated_by = Some(TruncationLimit::Bytes);
            break;
        }
        output_bytes += line_bytes;
        output_lines += 1;
    }
    result.with_lines(&lines[..output_lines])
}

pub fn truncate_tail(content: &str, options: TruncationOptions) -> TruncationResult {
    let lines: Vec<_> = content.split_terminator('\n').collect();
    let mut result = TruncationResult::new(content, lines.len(), options);
    if !result.truncated {
        return result;
    }

    let mut reversed: Vec<&str> = Vec::new();
    let mut output_bytes = 0;
    for line in lines.into_iter().rev().take(options.max_lines) {
        let separator = usize::from(!reversed.is_empty());
        let available = options.max_bytes - output_bytes;
        let line_bytes = line.len() + separator;
        if line_bytes > available {
            result.truncated_by = Some(TruncationLimit::Bytes);
            let remaining = available.saturating_sub(separator);
            if reversed.is_empty()
                || (!is_blank_line(line)
                    && reversed.iter().all(|line| is_blank_line(line))
                    && remaining > 0)
            {
                reversed.push(truncate_string_from_end(line, remaining));
                result.last_line_partial = true;
            }
            break;
        }
        reversed.push(line);
        output_bytes += line_bytes;
    }
    if reversed.len() >= options.max_lines {
        result.truncated_by = Some(TruncationLimit::Lines);
    }

    reversed.reverse();
    result.with_lines(&reversed)
}

fn is_blank_line(line: &str) -> bool {
    // ECMAScript trim includes BOM and excludes NEL.
    line.chars()
        .all(|c| (c.is_whitespace() && c != '\u{0085}') || c == '\u{feff}')
}

fn truncate_string_from_end(text: &str, max_bytes: usize) -> &str {
    let mut start = text.len().saturating_sub(max_bytes);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

pub fn truncate_line(line: &str, max_units: usize) -> (String, bool) {
    let head = slice_head(line, max_units);
    if head.len() == line.len() {
        return (line.to_owned(), false);
    }
    (format!("{head}... [truncated]"), true)
}

/// At most the first `max_units` UTF-16 code units without cutting a scalar value.
pub fn slice_head(text: &str, max_units: usize) -> &str {
    let mut remaining = max_units;
    for (index, c) in text.char_indices() {
        let width = c.len_utf16();
        if remaining < width {
            return &text[..index];
        }
        remaining -= width;
    }
    text
}

/// At most the last `max_units` UTF-16 code units without cutting a scalar value.
pub fn slice_tail(text: &str, max_units: usize) -> &str {
    let mut remaining = max_units;
    for (index, c) in text.char_indices().rev() {
        let width = c.len_utf16();
        if remaining < width {
            return &text[index + c.len_utf8()..];
        }
        remaining -= width;
    }
    text
}

pub fn normalize_to_lf(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Apply sorted, disjoint replacements in an LF-normalized coordinate space.
/// Retain original bytes outside the edits and use the local line ending for new LF breaks.
pub fn apply_replacements_to_original(
    original: &str,
    replacements: &[TextReplacement],
) -> Result<String, InvalidReplacementRange> {
    let normalized = normalize_to_lf(original);
    let mut boundaries = Utf16Boundaries {
        chars: normalized.char_indices().peekable(),
        total_bytes: normalized.len(),
        units: 0,
    };
    let mut crlf_before = 0;
    let mut crlfs = original.match_indices("\r\n").peekable();
    let mut to_original = |offset| {
        let normalized_byte = boundaries.byte_at(offset)?;
        while crlfs
            .peek()
            .is_some_and(|(next, _)| next - crlf_before < normalized_byte)
        {
            crlfs.next();
            crlf_before += 1;
        }
        Ok(normalized_byte + crlf_before)
    };

    let mut result = String::new();
    let mut position = 0;
    for replacement in replacements {
        let start = to_original(replacement.match_index)?;
        push_part(&mut result, &original[position..start]);
        let ending = line_ending_at(original, start);
        if ending == "\n" {
            push_part(&mut result, &replacement.new_text);
        } else {
            push_part(&mut result, &replacement.new_text.replace('\n', ending));
        }
        let end = replacement
            .match_index
            .checked_add(replacement.match_length)
            .ok_or(InvalidReplacementRange)?;
        position = to_original(end)?;
    }
    push_part(&mut result, &original[position..]);
    Ok(result)
}

struct Utf16Boundaries<'a> {
    chars: Peekable<CharIndices<'a>>,
    total_bytes: usize,
    units: usize,
}

impl Utf16Boundaries<'_> {
    fn byte_at(&mut self, offset: usize) -> Result<usize, InvalidReplacementRange> {
        while self.units < offset {
            let (_, c) = self.chars.next().ok_or(InvalidReplacementRange)?;
            self.units += c.len_utf16();
        }
        if self.units != offset {
            return Err(InvalidReplacementRange);
        }
        Ok(self
            .chars
            .peek()
            .map_or(self.total_bytes, |(byte, _)| *byte))
    }
}

fn push_part(output: &mut String, part: &str) {
    // Give a lone CR its own LF before joining it to a separate LF at a splice seam.
    if output.ends_with('\r') && part.starts_with('\n') {
        output.push('\n');
    }
    output.push_str(part);
}

fn line_ending_at(content: &str, offset: usize) -> &str {
    let line_feed = content[offset..]
        .find('\n')
        .map(|relative| offset + relative)
        .or_else(|| content[..offset].rfind('\n'));
    match line_feed {
        Some(index) if index > 0 && content.as_bytes()[index - 1] == b'\r' => "\r\n",
        Some(_) => "\n",
        None if content.contains('\r') => "\r",
        None => "\n",
    }
}
