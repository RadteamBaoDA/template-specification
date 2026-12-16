use std::collections::BTreeSet;

use rust_lightweight_agent::agent::text::{
    TextReplacement, TruncationLimit, TruncationOptions, apply_replacements_to_original,
    normalize_to_lf, slice_head, slice_tail, truncate_head, truncate_line, truncate_tail,
};
use rust_lightweight_agent::artifact::{
    Candidate, Edit, EntryKind, LineRange, Section, SourceEntry, check_path, propose_document,
    propose_patch,
};
use rust_lightweight_agent::wire::Fault;
use sha2::{Digest, Sha256};

#[test]
fn reject_paths() {
    let paths = vec!["src/a.rs".to_owned()];
    assert!(check_path("src/a.rs", &paths).is_ok());
    for path in [
        "../src/a.rs",
        "C:/src/a.rs",
        "C:src/a.rs",
        "src\\a.rs",
        "/src/a.rs",
        "src/./a.rs",
        "src//a.rs",
        "src/a.rs/",
        "SRC/A.rs",
        "src/a.rs:ads",
        "src/other.rs",
        "src/a.rs\0",
        "",
    ] {
        assert!(check_path(path, &paths).is_err(), "accepted {path:?}");
    }
    let colliding = vec!["src/a.rs".to_owned(), "Src/A.rs".to_owned()];
    assert!(check_path("src/a.rs", &colliding).is_err());
    let colliding_dirs = vec!["src/a.rs".to_owned(), "Src/b.rs".to_owned()];
    assert!(check_path("src/a.rs", &colliding_dirs).is_err());
    let duplicate = vec!["src/a.rs".to_owned(), "src/a.rs".to_owned()];
    assert!(check_path("src/a.rs", &duplicate).is_err());
}

#[test]
fn surrogate_safe_slicing() {
    let text = "😀x😀";
    let cuts = ["", "", "😀", "😀x", "😀x", text, text];
    let tails = ["", "", "😀", "x😀", "x😀", text, text];
    for (units, head) in cuts.into_iter().enumerate() {
        assert_eq!(slice_head(text, units), head);
        assert_eq!(slice_tail(text, units), tails[units]);
    }
    assert_eq!(slice_head("abcdef", 3), "abc");
    assert_eq!(slice_tail("abcdef", 3), "def");
    assert_eq!(slice_head("abc", 10), "abc");
    assert_eq!(slice_tail("abc", 10), "abc");
    assert_eq!(slice_head("abc", 0), "");
    assert_eq!(slice_tail("abc", 0), "");
    let short = "a".repeat(499);
    let line = format!("{short}😀tail");
    assert_eq!(
        truncate_line(&line, 500),
        (format!("{short}... [truncated]"), true)
    );
    let short = "a".repeat(498);
    let line = format!("{short}😀tail");
    assert_eq!(
        truncate_line(&line, 500),
        (format!("{short}😀... [truncated]"), true)
    );
    assert_eq!(truncate_line("short", 5), ("short".to_owned(), false));
}

#[test]
fn head_preserves_complete_lines_under_independent_limits() {
    let short = truncate_head(
        "abc\nx\n",
        TruncationOptions {
            max_lines: 2,
            max_bytes: 6,
        },
    );
    assert_eq!(short.content, "abc\nx\n");
    assert_eq!(
        (short.total_lines, short.output_lines, short.output_bytes),
        (2, 2, 6)
    );
    assert!(!short.truncated);
    let by_lines = truncate_head(
        "abc\nx\n",
        TruncationOptions {
            max_lines: 1,
            max_bytes: 6,
        },
    );
    assert_eq!(by_lines.content, "abc");
    assert_eq!(by_lines.truncated_by, Some(TruncationLimit::Lines));
    let by_bytes = truncate_head(
        "abc\n😀",
        TruncationOptions {
            max_lines: 2,
            max_bytes: 5,
        },
    );
    assert_eq!(by_bytes.content, "abc");
    assert_eq!(by_bytes.truncated_by, Some(TruncationLimit::Bytes));
    let long_first = truncate_head(
        "😀\nx",
        TruncationOptions {
            max_lines: 2,
            max_bytes: 3,
        },
    );
    assert_eq!(long_first.content, "");
    assert_eq!(long_first.output_lines, 0);
    assert!(long_first.first_line_exceeds_limit);
    let trailing = truncate_head(
        "x\n",
        TruncationOptions {
            max_lines: 2,
            max_bytes: 1,
        },
    );
    assert_eq!(trailing.content, "x");
    assert_eq!(trailing.truncated_by, Some(TruncationLimit::Lines));
}

#[test]
fn tail_cuts_an_oversize_line_at_utf8_boundary() {
    let options = TruncationOptions {
        max_lines: 3,
        max_bytes: 6,
    };
    let partial = truncate_tail("hi\nabcdef😀z\n\n", options);
    assert_eq!(partial.content, "😀z\n");
    assert_eq!(
        (
            partial.total_lines,
            partial.output_lines,
            partial.output_bytes
        ),
        (3, 2, 6)
    );
    assert_eq!(partial.truncated_by, Some(TruncationLimit::Bytes));
    assert!(partial.last_line_partial);
    let complete = truncate_tail("12345678\nx\n", options);
    assert_eq!(complete.content, "x");
    assert!(!complete.last_line_partial);
    let inside_emoji = truncate_tail(
        "f😀z",
        TruncationOptions {
            max_lines: 3,
            max_bytes: 4,
        },
    );
    assert_eq!(inside_emoji.content, "z");
    assert!(inside_emoji.last_line_partial);
    let by_lines = truncate_tail(
        "a\nb\nc\n",
        TruncationOptions {
            max_lines: 2,
            max_bytes: 6,
        },
    );
    assert_eq!(by_lines.content, "b\nc");
    assert_eq!(by_lines.truncated_by, Some(TruncationLimit::Lines));
}

fn replacement(match_index: usize, match_length: usize, new_text: &str) -> TextReplacement {
    TextReplacement {
        match_index,
        match_length,
        new_text: new_text.to_owned(),
    }
}

#[test]
fn replacements_map_utf16_and_keep_mixed_endings() {
    let original = "😀lf1\nlf2\ncr1\r\ncr2\r\na\rz";
    let changes = [replacement(2, 4, "A\nB\n"), replacement(10, 4, "C\nD\n")];
    assert_eq!(
        apply_replacements_to_original(original, &changes).unwrap(),
        "😀A\nB\nlf2\nC\r\nD\r\ncr2\r\na\rz"
    );
    assert_eq!(normalize_to_lf(original), "😀lf1\nlf2\ncr1\ncr2\na\nz");
    let after_crlf = apply_replacements_to_original("😀\r\n🚀\r\nb", &[replacement(3, 2, "x")]);
    assert_eq!(after_crlf.unwrap(), "😀\r\nx\r\nb");
    let consumes_crlf = apply_replacements_to_original("😀\r\n🚀", &[replacement(2, 1, "")]);
    assert_eq!(consumes_crlf.unwrap(), "😀🚀");
    for changes in [
        vec![replacement(1, 1, "")],
        vec![replacement(9, 1, "")],
        vec![replacement(2, 3, ""), replacement(2, 1, "")],
    ] {
        assert!(apply_replacements_to_original("😀\r\n🚀", &changes).is_err());
    }
}

#[test]
fn lone_cr_does_not_merge_with_lf_across_splice() {
    for (replacement_text, written, diffed) in [
        ("\nB", "a\r\n\nB\nc", "a\n\nB\nc"),
        ("", "a\r\n\nc", "a\n\nc"),
        ("\r", "a\r\r\n\nc", "a\n\n\nc"),
    ] {
        let result =
            apply_replacements_to_original("a\rb\nc", &[replacement(2, 1, replacement_text)])
                .unwrap();
        assert_eq!(result, written);
        assert_eq!(normalize_to_lf(&result), diffed);
    }
    let classic = apply_replacements_to_original("a\rb\rc", &[replacement(2, 1, "B\nX")]).unwrap();
    assert_eq!(classic, "a\rB\rX\rc");
    let last_line = apply_replacements_to_original("a\r\nb", &[replacement(2, 1, "B\nX")]).unwrap();
    assert_eq!(last_line, "a\r\nB\r\nX");
}

fn source(path: &str, bytes: &[u8]) -> SourceEntry {
    SourceEntry {
        path: path.to_owned(),
        kind: EntryKind::Text,
        bytes: bytes.to_vec(),
        redacted_lines: vec![],
    }
}

fn edit(source: &SourceEntry, start: u32, end: u32, old: &str, new: &str) -> Edit {
    Edit {
        path: source.path.clone(),
        base_hash: Sha256::digest(&source.bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        lines: LineRange { start, end },
        old_text: old.to_owned(),
        replacement: new.to_owned(),
    }
}

#[test]
fn patch_keeps_base_and_validates_the_result_with_a_trusted_diff() {
    let source = source("src/a.rs", "😀\nA\r\nB\rC".as_bytes());
    let edits = vec![
        edit(&source, 4, 4, "C", "Z"),
        edit(&source, 2, 2, "A\r\n", "A\nA2\n"),
    ];
    let candidate = propose_patch(
        edits.clone(),
        std::slice::from_ref(&source),
        std::slice::from_ref(&source.path),
        |files| {
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].path, "src/a.rs");
            assert_eq!(files[0].original, "😀\nA\r\nB\rC");
            assert_eq!(files[0].proposed, "😀\nA\r\nA2\r\nB\rZ");
            Ok(1_048_576)
        },
    )
    .unwrap();
    assert_eq!(
        candidate,
        Candidate::Patch {
            edits,
            untested: true
        }
    );
}

#[test]
fn patch_rejects_stale_or_nontext_bases_and_protected_spans_before_diffing() {
    let mut entry = source("src/a.rs", b"a\nb\nc\n");
    entry.redacted_lines = vec![LineRange { start: 2, end: 2 }];
    let paths = vec![entry.path.clone()];
    let check = |edit, entry| {
        propose_patch(vec![edit], &[entry], &paths, |_| {
            panic!("invalid input reached trusted validator")
        })
    };
    assert_eq!(
        check(edit(&entry, 1, 3, "a\nb\nc", "z"), entry.clone()),
        Err(Fault::Denied)
    );
    let mut stale = edit(&entry, 1, 1, "a", "z");
    stale.base_hash = "0".repeat(64);
    assert_eq!(check(stale, entry.clone()), Err(Fault::Stale));
    let change = edit(&entry, 1, 1, "a", "z");
    entry.kind = EntryKind::Link;
    assert!(check(change.clone(), entry.clone()).is_err());
    entry.kind = EntryKind::Binary;
    assert!(check(change, entry.clone()).is_err());
    entry.kind = EntryKind::Text;
    entry.bytes = vec![0xff];
    assert!(check(edit(&entry, 1, 1, "a", "z"), entry).is_err());
}

#[test]
fn patch_rejects_ambiguous_fuzzy_out_of_range_or_overlapping_edits() {
    let source = source("src/a.rs", b"aaa\nfoo   \nxyz\n");
    let paths = vec![source.path.clone()];
    let check = |edits| {
        propose_patch(edits, std::slice::from_ref(&source), &paths, |_| {
            panic!("invalid edit reached trusted validator")
        })
    };
    for bad in [
        edit(&source, 1, 1, "aa", "B"),
        edit(&source, 2, 2, "foo\n", "B"),
        edit(&source, 3, 3, "foo", "B"),
        edit(&source, 4, 4, "xyz", "B"),
        edit(&source, 3, 3, "", "B"),
        edit(&source, 3, 3, "xyz", "xyz"),
    ] {
        assert!(check(vec![bad]).is_err());
    }
    assert!(
        check(vec![
            edit(&source, 3, 3, "xy", "a"),
            edit(&source, 3, 3, "yz", "b")
        ])
        .is_err()
    );
    let duplicate = vec![source.clone(), source.clone()];
    assert!(
        propose_patch(
            vec![edit(&source, 3, 3, "xyz", "Z")],
            &duplicate,
            &paths,
            |_| panic!("ambiguous source reached trusted validator")
        )
        .is_err()
    );
}

#[test]
fn patch_enforces_local_proposal_and_trusted_diff_limits() {
    let entry = source("src/a.rs", b"old\n");
    let paths = vec![entry.path.clone()];
    let local = propose_patch(
        vec![edit(&entry, 1, 1, "old", &"z".repeat(1_048_576))],
        std::slice::from_ref(&entry),
        &paths,
        |_| panic!("excess proposal reached trusted validator"),
    );
    assert_eq!(local, Err(Fault::Limit));
    let trusted = propose_patch(
        vec![edit(&entry, 1, 1, "old", "z")],
        std::slice::from_ref(&entry),
        &paths,
        |_| Ok(1_048_577),
    );
    assert_eq!(trusted, Err(Fault::Limit));
    let failed = propose_patch(
        vec![edit(&entry, 1, 1, "old", "z")],
        std::slice::from_ref(&entry),
        &paths,
        |_| Err(Fault::Transport),
    );
    assert_eq!(failed, Err(Fault::Transport));
}

#[test]
fn patch_caps_changed_files_at_twenty() {
    let sources: Vec<_> = (0..21)
        .map(|i| source(&format!("src/{i}.rs"), b"old\n"))
        .collect();
    let paths: Vec<_> = sources.iter().map(|source| source.path.clone()).collect();
    let edits: Vec<_> = sources
        .iter()
        .map(|source| edit(source, 1, 1, "old", "new"))
        .collect();
    let over = propose_patch(edits.clone(), &sources, &paths, |_| {
        panic!("21 files reached trusted validator")
    });
    assert_eq!(over, Err(Fault::Limit));
    assert!(
        propose_patch(edits[..20].to_vec(), &sources, &paths, |files| {
            assert_eq!(files.len(), 20);
            Ok(100)
        })
        .is_ok()
    );
}

fn section(ordinal: u32, evidence: &str) -> Section {
    Section {
        ordinal,
        body: format!("section {ordinal}"),
        evidence_handles: vec![evidence.to_owned()],
    }
}

#[test]
fn documents_require_bound_evidence_and_ordered_sections() {
    let bound = BTreeSet::from(["evidence-1".to_owned(), "evidence-2".to_owned()]);
    let sections = vec![section(1, "evidence-1"), section(2, "evidence-2")];
    assert_eq!(
        propose_document(sections.clone(), &bound),
        Ok(Candidate::Document { sections })
    );
    assert_eq!(
        propose_document(vec![section(1, "foreign")], &bound),
        Err(Fault::Denied)
    );
    assert!(propose_document(vec![section(2, "evidence-1")], &bound).is_err());
    let missing = Section {
        evidence_handles: vec![],
        ..section(1, "unused")
    };
    assert!(propose_document(vec![missing], &bound).is_err());
    assert_eq!(
        propose_document((1..=21).map(|i| section(i, "evidence-1")).collect(), &bound),
        Err(Fault::Limit)
    );
}

#[test]
fn serde_rejects_extra_candidate_input_keys() {
    assert!(
        serde_json::from_str::<Section>(
            r#"{"ordinal":1,"body":"x","evidence_handles":["e"],"approved":true}"#
        )
        .is_err()
    );
    assert!(serde_json::from_str::<Edit>(r#"{"path":"a","base_hash":"x","lines":{"start":1,"end":1,"extra":null},"old_text":"a","replacement":"b"}"#).is_err());
}
