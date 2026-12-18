use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rust_lightweight_agent::agent::types::{Block, Fields, ToolCall};
use rust_lightweight_agent::tools::ToolRegistry;
use rust_lightweight_agent::tools::path::WorkspaceRoot;
use rust_lightweight_agent::tools::truncate::{Keep, truncate_output};
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agent-parity-{prefix}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self { path: dir }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn fields(val: Value) -> Fields {
    match val {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn call(name: &str, args: &Fields) -> ToolCall {
    ToolCall {
        id: "call-1".into(),
        name: name.into(),
        arguments: args.clone(),
        metadata: Fields::new(),
    }
}

#[tokio::test(flavor = "current_thread")]
async fn file_tools_run_off_runtime_and_cancel() {
    let tmp = TempDir::new("cancel");
    let root = tmp.path.join("ws");
    for d in 0..200 {
        let dir = root.join(format!("d{d:03}"));
        fs::create_dir_all(&dir).unwrap();
        for f in 0..100 {
            fs::write(dir.join(format!("f{f:03}.txt")), "alpha beta gamma\n").unwrap();
        }
    }

    let ws = WorkspaceRoot::new(&root, true).unwrap();
    let registry = ToolRegistry::coding(ws, &[], false).unwrap();
    let cancel = CancellationToken::new();
    let canceller = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        canceller.cancel();
    });

    let args = fields(json!({ "pattern": "no-such-token-xyz" }));
    let started = Instant::now();
    let result = registry.execute(&call("grep", &args), &args, &cancel).await;
    let elapsed = started.elapsed();

    assert_eq!(result, Err("Operation aborted".to_string()));
    assert!(
        elapsed < Duration::from_secs(2),
        "grep took {elapsed:?} after cancellation"
    );
}

fn numbered_lines(count: usize) -> String {
    (0..count).map(|i| format!("line {i}\n")).collect()
}

#[test]
fn truncate_head_spills_and_hints() {
    let tmp = TempDir::new("truncate-head");
    let original = numbered_lines(3000);
    let out = truncate_output(&original, Keep::Head, &tmp.path);

    assert!(out.truncated);
    let spilled = out.spilled.clone().expect("spill file");
    assert_eq!(fs::read_to_string(&spilled).unwrap(), original);
    assert_eq!(fs::read_to_string(&spilled).unwrap().lines().count(), 3000);
    let hint = format!(
        "The tool call succeeded but the output was truncated. Full output saved to: {}\nUse grep to search the full content or read with offset/limit to view specific sections.",
        spilled.display()
    );
    assert!(out.text.ends_with(&hint), "text: {}", out.text);
    assert!(out.text.contains("...1000 lines truncated...\n\n"));
    let preview = out.text.split("\n\n...").next().unwrap();
    assert!(preview.lines().count() <= 2000);
    assert!(preview.starts_with("line 0\n"));
}

#[test]
fn truncate_tail_keeps_last_lines() {
    let tmp = TempDir::new("truncate-tail");
    let original = numbered_lines(3000);
    let out = truncate_output(&original, Keep::Tail, &tmp.path);

    assert!(out.truncated);
    let spilled = out.spilled.clone().expect("spill file");
    assert!(out.text.starts_with(&format!(
        "...output truncated...\n\nFull output saved to: {}\n\n",
        spilled.display()
    )));
    assert!(out.text.contains("line 2999"));
    assert!(!out.text.contains("line 0\n"));
}

#[test]
fn truncate_noop_under_limits() {
    let tmp = TempDir::new("truncate-noop");
    let original = numbered_lines(10);
    let out = truncate_output(&original, Keep::Head, &tmp.path);

    assert!(!out.truncated);
    assert_eq!(out.text, original);
    assert_eq!(out.spilled, None);
}

fn read_ok(ws: &WorkspaceRoot, args: Value) -> Result<String, String> {
    rust_lightweight_agent::tools::read::execute(ws, &fields(args)).map(|res| {
        res.content
            .iter()
            .filter_map(|b| match b {
                Block::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

#[test]
fn read_numbers_lines_and_paginates() {
    let tmp = TempDir::new("read-lines");
    fs::write(tmp.path.join("five.txt"), "a\nb\nc\nd\ne\n").unwrap();
    let ws = WorkspaceRoot::new(&tmp.path, true).unwrap();
    let out = read_ok(&ws, json!({"path": "five.txt", "offset": 2, "limit": 2})).unwrap();
    assert!(out.contains("2: b\n3: c"), "{out}");
    assert!(
        out.contains("(Showing lines 2-3 of 5. Use offset=4 to continue.)"),
        "{out}"
    );
    assert!(
        out.starts_with("<path>five.txt</path>\n<type>file</type>\n<content>\n"),
        "{out}"
    );
    assert!(out.ends_with("\n</content>"), "{out}");

    let tail = read_ok(&ws, json!({"path": "five.txt", "offset": 4})).unwrap();
    assert!(
        tail.contains("4: d\n5: e\n\n(End of file - total 5 lines)"),
        "{tail}"
    );
    assert!(
        read_ok(&ws, json!({"path": "five.txt", "offset": 9}))
            .unwrap_err()
            .contains("Offset 9 is out of range for this file (5 lines)")
    );
}

#[test]
fn read_caps_bytes_with_continue_hint() {
    let tmp = TempDir::new("read-cap");
    let body: String = (0..3000).map(|_| format!("{}\n", "y".repeat(39))).collect();
    fs::write(tmp.path.join("long.txt"), &body).unwrap();
    let ws = WorkspaceRoot::new(&tmp.path, true).unwrap();
    let out = read_ok(&ws, json!({"path": "long.txt"})).unwrap();
    assert!(
        out.contains("\n\n(Output capped at 50 KB. Showing lines 1-"),
        "{out}"
    );
    assert!(out.contains("Use offset="), "{out}");
    assert!(!out.contains("End of file"), "{out}");
    assert!(out.len() <= 50 * 1024 + 200, "output {} bytes", out.len());
}

#[test]
fn read_rejects_binary_and_reads_latin1() {
    let tmp = TempDir::new("read-binary");
    fs::write(tmp.path.join("bin.dat"), b"\0abc\n").unwrap();
    fs::write(tmp.path.join("latin.txt"), b"caf\xe9\n").unwrap();
    let ws = WorkspaceRoot::new(&tmp.path, true).unwrap();
    let err = read_ok(&ws, json!({"path": "bin.dat"})).unwrap_err();
    assert_eq!(err, "Cannot read binary file: bin.dat");
    let out = read_ok(&ws, json!({"path": "latin.txt"})).unwrap();
    assert!(out.contains("1: caf"), "{out}");
}

#[test]
fn read_caps_huge_single_line() {
    let tmp = TempDir::new("read-hugeline");
    fs::write(
        tmp.path.join("big.txt"),
        format!("{}\nb\n", "a".repeat(1 << 20)),
    )
    .unwrap();
    let ws = WorkspaceRoot::new(&tmp.path, true).unwrap();
    let out = read_ok(&ws, json!({"path": "big.txt"})).unwrap();
    assert!(
        out.contains(&format!(
            "1: {}... (line truncated to 2000 chars)",
            "a".repeat(2000)
        )),
        "{}",
        &out[..200.min(out.len())]
    );
    assert!(out.contains("2: b"), "{out}");
}

#[test]
fn read_lists_directory() {
    let tmp = TempDir::new("read-dir");
    fs::create_dir_all(tmp.path.join("sub")).unwrap();
    fs::write(tmp.path.join("b.txt"), "x").unwrap();
    fs::write(tmp.path.join("a.txt"), "x").unwrap();
    let ws = WorkspaceRoot::new(&tmp.path, true).unwrap();
    let out = read_ok(&ws, json!({"path": "."})).unwrap();
    assert!(out.contains("<type>directory</type>"), "{out}");
    assert!(
        out.contains("<entries>\na.txt\nb.txt\nsub/\n(3 entries)\n</entries>"),
        "{out}"
    );
    let page = read_ok(&ws, json!({"path": ".", "limit": 2})).unwrap();
    assert!(
        page.contains("(Showing 2 of 3 entries. Use 'offset' parameter to read beyond entry 2)"),
        "{page}"
    );
}

#[test]
fn read_missing_suggests_siblings() {
    let tmp = TempDir::new("read-missing");
    fs::write(tmp.path.join("Readme.MD"), "x").unwrap();
    let ws = WorkspaceRoot::new(&tmp.path, true).unwrap();
    let err = read_ok(&ws, json!({"path": "readme"})).unwrap_err();
    assert!(err.starts_with("File not found: readme"), "{err}");
    assert!(
        err.contains("Did you mean one of these?\nReadme.MD"),
        "{err}"
    );
}

#[test]
fn read_missing_outside_jail_suggests_nothing() {
    let tmp = TempDir::new("read-jail-missing");
    let outside = &tmp.path;
    fs::write(outside.join("secret-notes.txt"), "x").unwrap();
    let ws_dir = outside.join("ws");
    fs::create_dir(&ws_dir).unwrap();
    let ws = WorkspaceRoot::new(&ws_dir, true).unwrap();

    let err = read_ok(&ws, json!({"path": "../secret-note"})).unwrap_err();
    assert_eq!(err, "File not found: ../secret-note", "{err}");

    let abs = outside.join("secret-note");
    let abs_str = abs.to_string_lossy().into_owned();
    let err = read_ok(&ws, json!({"path": abs_str})).unwrap_err();
    assert!(err.starts_with("File not found:"), "{err}");
    assert!(!err.contains("Did you mean"), "{err}");
    assert!(!err.contains("secret-notes.txt"), "{err}");
}

#[test]
fn read_image_cap_and_bmp_rejected() {
    let tmp = TempDir::new("read-image");
    let ws = WorkspaceRoot::new(&tmp.path, true).unwrap();

    let mut big = vec![0u8; 5 * 1024 * 1024 + 1];
    big[..4].copy_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0]);
    fs::write(tmp.path.join("big.jpg"), &big).unwrap();
    let err = read_ok(&ws, json!({"path": "big.jpg"})).unwrap_err();
    assert_eq!(err, "Image too large: 5242881 bytes (max 5242880)");

    let mut bmp = [0u8; 30];
    bmp[0..2].copy_from_slice(b"BM");
    bmp[10] = 54;
    bmp[14] = 40;
    bmp[26] = 1;
    bmp[28] = 24;
    fs::write(tmp.path.join("pic.bmp"), bmp).unwrap();
    let err = read_ok(&ws, json!({"path": "pic.bmp"})).unwrap_err();
    assert_eq!(err, "Cannot read binary file: pic.bmp");
}

fn guard_registry(root: &std::path::Path) -> ToolRegistry {
    let ws = WorkspaceRoot::new(root, true).unwrap();
    ToolRegistry::coding(ws, &[], false).unwrap()
}

async fn run_tool(reg: &ToolRegistry, name: &str, args: Value) -> Result<String, String> {
    let args = fields(args);
    let cancel = CancellationToken::new();
    reg.execute(&call(name, &args), &args, &cancel)
        .await
        .map(|res| {
            res.content
                .iter()
                .filter_map(|b| match b {
                    Block::Text { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
}

fn edit_args(path: &str, old: &str, new: &str) -> Value {
    json!({"path": path, "edits": [{"oldText": old, "newText": new}]})
}

#[tokio::test(flavor = "current_thread")]
async fn edit_requires_prior_read() {
    let tmp = TempDir::new("guard-edit-read");
    fs::write(tmp.path.join("a.txt"), "hello\n").unwrap();
    let reg = guard_registry(&tmp.path);
    let err = run_tool(&reg, "edit", edit_args("a.txt", "hello", "bye"))
        .await
        .unwrap_err();
    assert_eq!(
        err,
        "You must read a.txt before editing it. Use the read tool first."
    );
    assert_eq!(
        fs::read_to_string(tmp.path.join("a.txt")).unwrap(),
        "hello\n"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn edit_refuses_after_external_change() {
    let tmp = TempDir::new("guard-edit-stale");
    fs::write(tmp.path.join("a.txt"), "hello\n").unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "a.txt"}))
        .await
        .unwrap();
    fs::write(tmp.path.join("a.txt"), "hello, changed on disk\n").unwrap();
    let err = run_tool(&reg, "edit", edit_args("a.txt", "hello", "bye"))
        .await
        .unwrap_err();
    assert_eq!(
        err,
        "a.txt has been modified since it was last read. Read it again before editing."
    );
    assert_eq!(
        fs::read_to_string(tmp.path.join("a.txt")).unwrap(),
        "hello, changed on disk\n"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn write_new_file_needs_no_read() {
    let tmp = TempDir::new("guard-write-new");
    let reg = guard_registry(&tmp.path);
    run_tool(
        &reg,
        "write",
        json!({"path": "sub/new.txt", "content": "fresh\n"}),
    )
    .await
    .unwrap();
    assert_eq!(
        fs::read_to_string(tmp.path.join("sub/new.txt")).unwrap(),
        "fresh\n"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn write_existing_requires_read() {
    let tmp = TempDir::new("guard-write-existing");
    fs::write(tmp.path.join("a.txt"), "old\n").unwrap();
    let reg = guard_registry(&tmp.path);
    let err = run_tool(&reg, "write", json!({"path": "a.txt", "content": "new\n"}))
        .await
        .unwrap_err();
    assert_eq!(
        err,
        "You must read a.txt before editing it. Use the read tool first."
    );
    assert_eq!(fs::read_to_string(tmp.path.join("a.txt")).unwrap(), "old\n");

    run_tool(&reg, "read", json!({"path": "a.txt"}))
        .await
        .unwrap();
    run_tool(&reg, "write", json!({"path": "a.txt", "content": "new\n"}))
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(tmp.path.join("a.txt")).unwrap(), "new\n");
}

#[tokio::test(flavor = "current_thread")]
async fn edit_after_own_edit_needs_no_reread() {
    let tmp = TempDir::new("guard-own-edit");
    fs::write(tmp.path.join("a.txt"), "one two three\n").unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "a.txt"}))
        .await
        .unwrap();
    run_tool(&reg, "edit", edit_args("a.txt", "one", "1"))
        .await
        .unwrap();
    run_tool(&reg, "edit", edit_args("a.txt", "two", "2"))
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(tmp.path.join("a.txt")).unwrap(),
        "1 2 three\n"
    );
}

fn dir_names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[tokio::test(flavor = "current_thread")]
async fn edit_leaves_no_temp_files() {
    let tmp = TempDir::new("atomic-edit-clean");
    fs::write(tmp.path.join("a.txt"), "one two\n").unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "a.txt"}))
        .await
        .unwrap();
    run_tool(&reg, "edit", edit_args("a.txt", "one", "1"))
        .await
        .unwrap();
    assert_eq!(dir_names(&tmp.path), vec!["a.txt"]);
    assert_eq!(
        fs::read_to_string(tmp.path.join("a.txt")).unwrap(),
        "1 two\n"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn write_leaves_no_temp_files() {
    let tmp = TempDir::new("atomic-write-clean");
    fs::write(tmp.path.join("a.txt"), "old\n").unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "a.txt"}))
        .await
        .unwrap();
    run_tool(&reg, "write", json!({"path": "a.txt", "content": "new\n"}))
        .await
        .unwrap();
    run_tool(&reg, "write", json!({"path": "b.txt", "content": "b\n"}))
        .await
        .unwrap();
    assert_eq!(dir_names(&tmp.path), vec!["a.txt", "b.txt"]);
    assert_eq!(fs::read_to_string(tmp.path.join("a.txt")).unwrap(), "new\n");
}

#[tokio::test(flavor = "current_thread")]
async fn write_to_readonly_file_still_fails() {
    let tmp = TempDir::new("atomic-readonly");
    let file = tmp.path.join("ro.txt");
    fs::write(&file, "keep\n").unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "ro.txt"}))
        .await
        .unwrap();
    let mut perms = fs::metadata(&file).unwrap().permissions();
    let original = perms.clone();
    perms.set_readonly(true);
    fs::set_permissions(&file, perms).unwrap();
    // root bypasses mode bits on unix: nothing to assert then.
    let result = run_tool(&reg, "write", json!({"path": "ro.txt", "content": "new\n"})).await;
    let content = fs::read_to_string(&file).unwrap();
    fs::set_permissions(&file, original).unwrap();
    if result.is_ok() && content == "new\n" && cfg!(unix) {
        return;
    }
    assert!(result.is_err(), "write over a read-only file must fail");
    assert_eq!(content, "keep\n");
    assert_eq!(dir_names(&tmp.path), vec!["ro.txt"]);
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn write_keeps_file_mode() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new("atomic-write-mode");
    let file = tmp.path.join("run.sh");
    fs::write(&file, "old\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "run.sh"}))
        .await
        .unwrap();
    run_tool(&reg, "write", json!({"path": "run.sh", "content": "new\n"}))
        .await
        .unwrap();
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "new\n");
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn edit_keeps_file_mode() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new("atomic-edit-mode");
    let file = tmp.path.join("run.sh");
    fs::write(&file, "one two\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "run.sh"}))
        .await
        .unwrap();
    run_tool(&reg, "edit", edit_args("run.sh", "one", "1"))
        .await
        .unwrap();
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "1 two\n");
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn edit_through_inside_symlink_keeps_link() {
    let tmp = TempDir::new("atomic-edit-link");
    fs::write(tmp.path.join("real.txt"), "one two\n").unwrap();
    std::os::unix::fs::symlink("real.txt", tmp.path.join("l")).unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "l"})).await.unwrap();
    run_tool(&reg, "edit", edit_args("l", "one", "1"))
        .await
        .unwrap();
    assert!(
        fs::symlink_metadata(tmp.path.join("l"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(tmp.path.join("real.txt")).unwrap(),
        "1 two\n"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn write_through_inside_symlink_keeps_link() {
    let tmp = TempDir::new("atomic-write-link");
    fs::write(tmp.path.join("real.txt"), "old\n").unwrap();
    std::os::unix::fs::symlink("real.txt", tmp.path.join("l")).unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "l"})).await.unwrap();
    run_tool(&reg, "write", json!({"path": "l", "content": "new\n"}))
        .await
        .unwrap();
    assert!(
        fs::symlink_metadata(tmp.path.join("l"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read_to_string(tmp.path.join("real.txt")).unwrap(),
        "new\n"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn write_falls_back_when_dir_not_writable() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new("atomic-ro-dir");
    let dir = tmp.path.join("d");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("f.txt"), "old\n").unwrap();
    fs::set_permissions(dir.join("f.txt"), fs::Permissions::from_mode(0o644)).unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "d/f.txt"}))
        .await
        .unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    // No libc crate: running as root is detected by creating a file in the 0o555 dir.
    let is_root = fs::write(dir.join("probe"), b"").is_ok();
    let result = if is_root {
        Ok(String::new())
    } else {
        run_tool(
            &reg,
            "write",
            json!({"path": "d/f.txt", "content": "new\n"}),
        )
        .await
    };
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    if is_root {
        return;
    }
    result.unwrap();
    assert_eq!(fs::read_to_string(dir.join("f.txt")).unwrap(), "new\n");
}

use rust_lightweight_agent::agent::diff::{EditOp, apply_edits_to_original_content};

fn op(old: &str, new: &str, replace_all: bool) -> EditOp {
    EditOp {
        old_text: old.into(),
        new_text: new.into(),
        replace_all,
    }
}

#[test]
fn edit_exact_unique() {
    let applied =
        apply_edits_to_original_content("alpha\nbeta\n", &[op("beta", "BETA", false)]).unwrap();
    assert_eq!(applied.updated, "alpha\nBETA\n");
}

#[test]
fn edit_ambiguous_errors_multiple_matches() {
    let err = apply_edits_to_original_content("x\nx\n", &[op("x", "y", false)]).unwrap_err();
    assert_eq!(
        err,
        "Found multiple matches for oldText. Provide more surrounding context to make the match unique, or set replaceAll."
    );
    let err = apply_edits_to_original_content("x\n", &[op("zzz", "y", false)]).unwrap_err();
    assert!(err.starts_with("Could not find oldText in the file."));
    let err = apply_edits_to_original_content("x\n", &[op("x", "y", false), op("q", "r", false)])
        .unwrap_err();
    assert!(err.starts_with("edits[1]: Could not find oldText"), "{err}");
    let err = apply_edits_to_original_content("x\n", &[op("x", "x", false)]).unwrap_err();
    assert_eq!(
        err,
        "No changes to apply: oldText and newText are identical."
    );
    let err = apply_edits_to_original_content("x\n", &[op("", "x", false)]).unwrap_err();
    assert!(err.starts_with("oldText cannot be empty"));
}

#[test]
fn edit_replace_all() {
    let applied = apply_edits_to_original_content("a-é-a-é-a\n", &[op("a", "Z", true)]).unwrap();
    assert_eq!(applied.updated, "Z-é-Z-é-Z\n");
}

#[tokio::test(flavor = "current_thread")]
async fn edit_fuzzy_preserves_untouched_bytes() {
    let tmp = TempDir::new("edit-fuzzy-bytes");
    let original =
        "\u{feff}keep   \r\nsay \u{201C}smart\u{201D}\u{00A0}x\r\n    target line  \r\nlast\r\n";
    fs::write(tmp.path.join("f.txt"), original).unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "f.txt"}))
        .await
        .unwrap();
    run_tool(
        &reg,
        "edit",
        edit_args("f.txt", "    target line\nlast", "    new line\nlast"),
    )
    .await
    .unwrap();
    let got = fs::read(tmp.path.join("f.txt")).unwrap();
    let expect =
        "\u{feff}keep   \r\nsay \u{201C}smart\u{201D}\u{00A0}x\r\n    new line\r\nlast\r\n";
    assert_eq!(String::from_utf8(got).unwrap(), expect);
}

#[test]
fn edit_fuzzy_linetrimmed_preserves_crlf_and_untouched() {
    let original = "\u{feff}keep   \r\n    target line  \r\nsay \u{201C}q\u{201D}\r\n";
    let applied = apply_edits_to_original_content(
        original,
        &[op("target line  \nsay", "new line\nsay", false)],
    );
    // trailing-space mismatch in the first line still resolves via LineTrimmed
    let applied = applied.unwrap();
    assert!(applied.updated.starts_with("\u{feff}keep   \r\n"));
    assert_eq!(applied.updated.matches("\r\n").count(), 3);
    assert!(applied.updated.contains("\u{201C}q\u{201D}"));
}

const ERR_MULTIPLE_TEXT: &str = "Found multiple matches for oldText. Provide more surrounding context to make the match unique, or set replaceAll.";

#[test]
fn fuzzy_edit_rejects_two_distinct_trimmed_matches() {
    // Both lines equal "foo()" after trimming: two different places, must be ambiguous.
    let err =
        apply_edits_to_original_content("  foo()\n\tfoo()\n", &[op("foo() ", "bar()", false)])
            .unwrap_err();
    assert_eq!(err, ERR_MULTIPLE_TEXT);
}

#[test]
fn fuzzy_edit_single_site_with_nested_candidates_still_applies() {
    // One place, reachable through nested candidates (whole line and trimmed text).
    let applied =
        apply_edits_to_original_content("    foo()\n", &[op("foo() ", "bar()", false)]).unwrap();
    assert_eq!(applied.updated, "bar()\n");
}

#[test]
fn fuzzy_edit_replace_all_edits_every_site() {
    let applied =
        apply_edits_to_original_content("  foo()\n\tfoo()\n", &[op("foo() ", "  bar()", true)])
            .unwrap();
    assert_eq!(applied.updated, "  bar()\n  bar()\n");
}

#[test]
fn edit_indentation_flexible() {
    let body = "fn a() {\n        if x {\n            y();\n        }\n}\n";
    let applied = apply_edits_to_original_content(
        body,
        &[op("if x {\n    y();\n}", "if z {\n    w();\n}", false)],
    )
    .unwrap();
    assert!(
        applied.updated.contains("if z {\n    w();\n}"),
        "{}",
        applied.updated
    );
    assert!(applied.updated.starts_with("fn a() {\n"));
}

#[test]
fn edit_size_guard_refuses_huge_span() {
    let body = format!("a\n{}b\n", " ".repeat(600));
    let err = apply_edits_to_original_content(&body, &[op("a\nb", "x", false)]).unwrap_err();
    assert_eq!(
        err,
        "Refusing replacement because the matched span is much larger than oldText. Provide a more precise oldText."
    );
}

#[test]
fn edit_overlapping_edits_rejected() {
    let err = apply_edits_to_original_content(
        "abcdef",
        &[op("abcd", "x", false), op("cdef", "y", false)],
    )
    .unwrap_err();
    assert_eq!(
        err,
        "edits[0] and edits[1] overlap. Merge them into one edit."
    );
}

#[tokio::test(flavor = "current_thread")]
async fn edit_output_contains_diff() {
    let tmp = TempDir::new("edit-output");
    fs::write(tmp.path.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "a.txt"}))
        .await
        .unwrap();
    let out = run_tool(&reg, "edit", edit_args("a.txt", "two", "TWO"))
        .await
        .unwrap();
    assert!(out.starts_with("Edit applied successfully.\n\n"), "{out}");
    assert!(out.contains("-two") && out.contains("+TWO"), "{out}");
}

#[test]
fn diff_large_file_single_change_fast() {
    use rust_lightweight_agent::agent::diff::build_unified_diff;
    const LINES: usize = 50_000;
    let old: String = (1..=LINES).map(|i| format!("line {i}\n")).collect();
    let new = old.replacen("line 25000\n", "changed\n", 1);
    let start = Instant::now();
    let (diff, first) = build_unified_diff(&old, &new, 3);
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_secs(2), "diff took {elapsed:?}");
    assert!(
        diff.contains("-line 25000\n") && diff.contains("+changed\n"),
        "{diff}"
    );
    assert_eq!(first, Some(25000));
}

async fn run_at(root: &std::path::Path, name: &str, args: Value) -> String {
    let ws = WorkspaceRoot::new(root, true).unwrap();
    let registry = ToolRegistry::coding(ws, &[], false).unwrap();
    let args = fields(args);
    let res = registry
        .execute(&call(name, &args), &args, &CancellationToken::new())
        .await
        .unwrap();
    res.content
        .iter()
        .filter_map(|b| match b {
            Block::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn put_file(root: &std::path::Path, rel: &str, body: &[u8]) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn grep_respects_root_gitignore_from_subdir() {
    let tmp = TempDir::new("grep-ignore");
    put_file(&tmp.path, ".gitignore", b"gen/\n");
    put_file(&tmp.path, "src/gen/x.rs", b"needle\n");
    put_file(&tmp.path, "src/a.rs", b"needle\n");
    let out = run_at(
        &tmp.path,
        "grep",
        json!({"pattern": "needle", "path": "src"}),
    )
    .await;
    assert!(out.starts_with("Found 1 matches"), "{out}");
    assert!(out.contains("\nsrc/a.rs:\n  Line 1: needle"), "{out}");
    assert!(!out.contains("gen/x.rs"), "{out}");
}

#[tokio::test(flavor = "current_thread")]
async fn grep_skips_binary_and_git_dir() {
    let tmp = TempDir::new("grep-bin");
    put_file(&tmp.path, "bin.dat", b"needle\0\x01\x02");
    put_file(&tmp.path, ".git/config", b"needle\n");
    put_file(&tmp.path, "ok.txt", b"needle\n");
    let out = run_at(&tmp.path, "grep", json!({"pattern": "needle"})).await;
    assert!(out.contains("ok.txt:"), "{out}");
    assert!(!out.contains("bin.dat") && !out.contains(".git"), "{out}");
}

#[tokio::test(flavor = "current_thread")]
async fn grep_stops_at_limit_with_notice() {
    let tmp = TempDir::new("grep-limit");
    put_file(&tmp.path, "a.txt", "hit\n".repeat(10).as_bytes());
    let out = run_at(&tmp.path, "grep", json!({"pattern": "hit", "limit": 3})).await;
    assert!(
        out.starts_with("Found 3 matches (more matches available)"),
        "{out}"
    );
    assert_eq!(out.matches("  Line ").count(), 3, "{out}");
    assert!(
        out.ends_with("\n(Results truncated. Consider using a more specific path or pattern.)"),
        "{out}"
    );
    let none = run_at(&tmp.path, "grep", json!({"pattern": "zzz"})).await;
    assert_eq!(none, "No files found");
}

#[tokio::test(flavor = "current_thread")]
async fn grep_includes_hidden_files() {
    let tmp = TempDir::new("grep-hidden");
    put_file(&tmp.path, ".env.example", b"API_KEY=1\n");
    let out = run_at(
        &tmp.path,
        "grep",
        json!({"pattern": "API_KEY", "context": 1}),
    )
    .await;
    assert!(out.contains(".env.example:\n  Line 1: API_KEY=1"), "{out}");
}

#[tokio::test(flavor = "current_thread")]
async fn find_respects_gitignore_and_limit() {
    let tmp = TempDir::new("find");
    put_file(&tmp.path, ".gitignore", b"*.log\n");
    put_file(&tmp.path, ".hidden.rs", b"");
    put_file(&tmp.path, "a.rs", b"");
    put_file(&tmp.path, "b.rs", b"");
    put_file(&tmp.path, "sub/c.rs", b"");
    put_file(&tmp.path, "x.log", b"");
    let out = run_at(&tmp.path, "find", json!({"pattern": "*.rs"})).await;
    assert_eq!(out, "a.rs\nb.rs\nsub/c.rs");
    let out = run_at(&tmp.path, "find", json!({"pattern": "*.log"})).await;
    assert_eq!(out, "No files found");
    let out = run_at(&tmp.path, "find", json!({"pattern": "*.rs", "limit": 2})).await;
    assert_eq!(
        out,
        "a.rs\nb.rs\n(Results are truncated: showing first 2 results. Consider using a more specific path or pattern.)"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn grep_does_not_follow_symlink_outside_workspace() {
    let tmp = TempDir::new("grep-symlink");
    let outside = tmp.path.join("outside");
    let ws = tmp.path.join("ws");
    put_file(&outside, "secret.txt", b"needle\n");
    fs::create_dir_all(&ws).unwrap();
    std::os::unix::fs::symlink(&outside, ws.join("link")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), ws.join("s.txt")).unwrap();
    let out = run_at(&ws, "grep", json!({"pattern": "needle"})).await;
    assert_eq!(out, "No files found");
    let out = run_at(&ws, "find", json!({"pattern": "*"})).await;
    assert_eq!(out, "No files found");
}

#[tokio::test(flavor = "current_thread")]
async fn grep_output_is_capped_and_context_clamped() {
    let tmp = TempDir::new("grep-cap");
    let line = format!("needle {}\n", "x".repeat(1500));
    put_file(&tmp.path, "a.txt", line.repeat(300).as_bytes());
    let out = run_at(
        &tmp.path,
        "grep",
        json!({"pattern": "needle", "limit": 1000, "context": 100000}),
    )
    .await;
    assert!(out.len() < 51_200 + 600, "len {}", out.len());
    assert!(
        out.contains("truncated") && out.contains("Full output saved to"),
        "{}",
        &out[out.len() - 300..]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn find_output_is_capped_and_limit_clamped() {
    let tmp = TempDir::new("find-cap");
    for i in 0..1100 {
        put_file(&tmp.path, &format!("{}{i}.rs", "n".repeat(100)), b"");
    }
    let out = run_at(
        &tmp.path,
        "find",
        json!({"pattern": "*.rs", "limit": 1_000_000}),
    )
    .await;
    assert!(out.len() < 51_200 + 600, "len {}", out.len());
    assert!(
        out.contains("Full output saved to"),
        "{}",
        &out[out.len() - 300..]
    );
}

fn bash_registry(root: &std::path::Path, passthrough: &[&str]) -> ToolRegistry {
    use rust_lightweight_agent::tools::shell::ShellSessionEnv;
    let ws = WorkspaceRoot::new(root, true).unwrap();
    ToolRegistry::coding(ws, &[], false)
        .unwrap()
        .with_shell_env(ShellSessionEnv {
            output_dir: Some(root.join(".out")),
            shell_env_passthrough: passthrough.iter().map(|s| (*s).to_owned()).collect(),
            ..Default::default()
        })
}

/// Ok or Err text, whichever the tool produced.
async fn bash_text(reg: &ToolRegistry, args: Value) -> String {
    run_tool(reg, "bash", args).await.unwrap_or_else(|e| e)
}

#[tokio::test(flavor = "current_thread")]
async fn bash_timeout_reports_metadata() {
    let tmp = TempDir::new("bash-timeout");
    let reg = bash_registry(&tmp.path, &[]);
    let started = Instant::now();
    let text = bash_text(&reg, json!({"command": "sleep 5", "timeout": 1})).await;
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    assert!(text.contains("<shell_metadata>"), "{text}");
    assert!(text.contains("exceeding timeout 1 s"), "{text}");
}

#[tokio::test(flavor = "current_thread")]
async fn bash_abort_returns_user_aborted() {
    let tmp = TempDir::new("bash-abort");
    let reg = bash_registry(&tmp.path, &[]);
    let args = fields(json!({"command": "sleep 30"}));
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        c2.cancel();
    });
    let started = Instant::now();
    let err = reg
        .execute(&call("bash", &args), &args, &cancel)
        .await
        .unwrap_err();
    assert_eq!(err, "User aborted the command");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn bash_timeout_kills_process_group() {
    let tmp = TempDir::new("bash-pgroup");
    let reg = bash_registry(&tmp.path, &[]);
    let started = Instant::now();
    let _ = bash_text(
        &reg,
        json!({"command": "sleep 30 & echo $! > bg.pid; wait", "timeout": 1}),
    )
    .await;
    assert!(started.elapsed() < Duration::from_secs(6));
    let pid = fs::read_to_string(tmp.path.join("bg.pid")).unwrap();
    let pid = pid.trim();
    let signalable = std::process::Command::new("kill")
        .args(["-0", pid])
        .status()
        .unwrap()
        .success();
    // A killed child that PID 1 never reaps stays a zombie: `kill -0` still succeeds but it is dead.
    let zombie = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim_start()
                .starts_with('Z')
        })
        .unwrap_or(false);
    assert!(
        !signalable || zombie,
        "background child survived the timeout"
    );
}

/// D-69: a timed-out command's grandchild dies with the job.
#[cfg(windows)]
#[tokio::test(flavor = "current_thread")]
async fn bash_timeout_kills_grandchild_windows() {
    let tmp = TempDir::new("bash-job");
    let reg = bash_registry(&tmp.path, &[]);
    let _ = bash_text(
        &reg,
        json!({"command": "cmd //C \"ping -n 30 127.0.0.1 > held.txt\"", "timeout": 2}),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    // A surviving ping would still hold held.txt open.
    fs::remove_file(tmp.path.join("held.txt")).expect("grandchild still holds held.txt");
}

#[tokio::test(flavor = "current_thread")]
async fn bash_rejects_timeout_over_max() {
    let tmp = TempDir::new("bash-maxtimeout");
    let reg = bash_registry(&tmp.path, &[]);
    for t in [601, 0] {
        let err = run_tool(&reg, "bash", json!({"command": "true", "timeout": t}))
            .await
            .unwrap_err();
        assert!(
            err.contains("timeout must be between 1 and 600 seconds"),
            "{err}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn bash_huge_output_bounded_and_spilled() {
    let tmp = TempDir::new("bash-huge");
    let reg = bash_registry(&tmp.path, &[]);
    let text = bash_text(
        &reg,
        json!({"command": "head -c 10000000 /dev/zero | tr '\\0' x"}),
    )
    .await;
    assert!(text.len() <= 52_000, "len {}", text.len());
    assert!(
        text.contains("Full output saved to:"),
        "{}",
        &text[..200.min(text.len())]
    );
    let spills: Vec<_> = fs::read_dir(tmp.path.join(".out"))
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .collect();
    assert_eq!(spills, vec![10_000_000]);
}

#[tokio::test(flavor = "current_thread")]
async fn bash_spill_file_is_capped() {
    use rust_lightweight_agent::tools::shell::MAX_SPILL_BYTES;
    let tmp = TempDir::new("bash-spillcap");
    let reg = bash_registry(&tmp.path, &[]);
    let started = Instant::now();
    let text = bash_text(
        &reg,
        json!({"command": "head -c 40000000 /dev/zero | tr '\\0' x"}),
    )
    .await;
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "{:?}",
        started.elapsed()
    );
    let spilled: Vec<PathBuf> = fs::read_dir(tmp.path.join(".out"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(spilled.len(), 1, "{spilled:?}");
    let path = &spilled[0];
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        text.contains("Full output saved to:"),
        "{}",
        &text[..200.min(text.len())]
    );
    assert!(text.contains(&name), "{text}");
    let len = fs::metadata(path).unwrap().len();
    let content = fs::read(path).unwrap();
    let marker = format!("\n[agent: output beyond {MAX_SPILL_BYTES} bytes not saved]\n");
    fs::remove_file(path).unwrap();
    assert!(len <= MAX_SPILL_BYTES + 128, "spill file is {len} bytes");
    assert!(
        content.ends_with(marker.as_bytes()),
        "tail: {:?}",
        &content[content.len().saturating_sub(120)..]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn bash_background_child_does_not_hang() {
    let tmp = TempDir::new("bash-bg");
    let reg = bash_registry(&tmp.path, &[]);
    let started = Instant::now();
    let text = bash_text(&reg, json!({"command": "sleep 30 & echo done"})).await;
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert!(text.contains("done"), "{text}");
}

#[tokio::test(flavor = "current_thread")]
async fn bash_scrubs_secret_env() {
    let tmp = TempDir::new("bash-env");
    // SAFETY: only this test touches RLA_TEST_API_KEY.
    unsafe { std::env::set_var("RLA_TEST_API_KEY", "s3cret") };
    let cmd = json!({"command": "echo \"[$RLA_TEST_API_KEY]\""});
    let scrubbed = bash_text(&bash_registry(&tmp.path, &[]), cmd.clone()).await;
    assert!(
        scrubbed.contains("[]") && !scrubbed.contains("s3cret"),
        "{scrubbed}"
    );
    let passed = bash_text(&bash_registry(&tmp.path, &["RLA_TEST_API_KEY"]), cmd).await;
    assert!(passed.contains("[s3cret]"), "{passed}");
}

#[tokio::test(flavor = "current_thread")]
async fn bash_strips_ansi_sequences() {
    let tmp = TempDir::new("bash-ansi");
    let reg = bash_registry(&tmp.path, &[]);
    let text = bash_text(
        &reg,
        json!({"command": "printf '\\033[31mred\\033[0m \\033]0;t\\007ok'"}),
    )
    .await;
    assert!(text.contains("red ok"), "{text}");
    assert!(!text.contains("[31m"), "{text}");
    assert!(!text.contains("]0;t"), "{text}");
}

#[tokio::test(flavor = "current_thread")]
async fn bash_sets_no_color_and_dumb_term() {
    let tmp = TempDir::new("bash-color");
    let reg = bash_registry(&tmp.path, &[]);
    let text = bash_text(&reg, json!({"command": "echo \"$NO_COLOR $TERM\""})).await;
    assert!(text.contains("1 dumb"), "{text}");
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn bash_reports_signal_death() {
    let tmp = TempDir::new("bash-signal");
    let reg = bash_registry(&tmp.path, &[]);
    let text = bash_text(&reg, json!({"command": "kill -9 $$"})).await;
    assert!(text.contains("Command killed by signal 9"), "{text}");
    assert!(text.contains("Exit code: 137"), "{text}");
}

#[tokio::test(flavor = "current_thread")]
async fn bash_workdir_param() {
    let tmp = TempDir::new("bash-workdir");
    fs::create_dir_all(tmp.path.join("sub")).unwrap();
    fs::write(tmp.path.join("sub").join("marker.txt"), "x").unwrap();
    let reg = bash_registry(&tmp.path, &[]);
    let text = bash_text(&reg, json!({"command": "ls", "workdir": "sub"})).await;
    assert!(text.contains("marker.txt"), "{text}");
    let err = run_tool(
        &reg,
        "bash",
        json!({"command": "ls", "workdir": "sub/marker.txt"}),
    )
    .await
    .unwrap_err();
    assert!(err.contains("not a directory"), "{err}");
}

#[test]
fn system_prompt_sections_keep_build_order() {
    use rust_lightweight_agent::agent::prompt::{BuildSystemPromptOptions, build_system_prompt};
    let tmp = TempDir::new("prompt-order");
    let rendered = build_system_prompt(&BuildSystemPromptOptions {
        selected_tools: vec!["read".into()],
        tool_snippets: [("read".to_string(), "Read files".to_string())].into(),
        skills: vec![rust_lightweight_agent::agent::skills::Skill {
            name: "sk".into(),
            description: "d".into(),
            file_path: tmp.path.join("SKILL.md"),
            base_dir: tmp.path.clone(),
            source: "user".into(),
            disable_model_invocation: false,
            license: None,
            compatibility: None,
            metadata: Default::default(),
            allowed_tools: Vec::new(),
            model: None,
        }],
        cwd: tmp.path.clone(),
        ..Default::default()
    })
    .unwrap();
    let pos = |needle: &str| {
        rendered
            .find(needle)
            .unwrap_or_else(|| panic!("missing {needle}"))
    };
    assert!(pos("coding assistant") < pos("<env>"));
    assert!(pos("<env>") < pos("<tools>"));
    assert!(pos("<tools>") < pos("<skills>"));
    assert!(rendered.contains("Platform: "));
    assert!(!rendered.contains("Additional tools may be available"));
}

#[tokio::test(flavor = "current_thread")]
async fn unknown_tool_case_insensitive_repair() {
    let tmp = TempDir::new("repair");
    fs::write(tmp.path.join("a.txt"), "hello\n").unwrap();
    let reg = guard_registry(&tmp.path);
    let out = run_tool(&reg, "Read", json!({"path": "a.txt"}))
        .await
        .unwrap();
    assert!(out.contains("hello"));
    let err = run_tool(&reg, "nope", json!({})).await.unwrap_err();
    assert!(
        err.starts_with("Tool nope not found. Available tools: "),
        "{err}"
    );
    assert!(err.contains("read"));
}

#[test]
fn invalid_args_message_format() {
    let tmp = TempDir::new("invalid");
    let reg = guard_registry(&tmp.path);
    let args = fields(json!({"path": 5}));
    let err = reg.validate_arguments(&call("read", &args)).unwrap_err();
    assert!(
        err.starts_with("The read tool was called with invalid arguments: "),
        "{err}"
    );
    assert!(
        err.ends_with(".\nPlease rewrite the input so it satisfies the expected schema."),
        "{err}"
    );
}

// Symlink-jail tests: `link(src, dst)` / `link_dir` create a link or return false (skip) when unsupported.
#[cfg(unix)]
fn link(target: &std::path::Path, at: &std::path::Path) -> bool {
    std::os::unix::fs::symlink(target, at).is_ok()
}
#[cfg(windows)]
fn link(target: &std::path::Path, at: &std::path::Path) -> bool {
    let r = if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, at)
    } else {
        std::os::windows::fs::symlink_file(target, at)
    };
    if r.is_err() {
        eprintln!("skip: cannot create symlink (needs Developer Mode/privilege)");
    }
    r.is_ok()
}

#[cfg(any(unix, windows))]
#[tokio::test(flavor = "current_thread")]
async fn write_refuses_dangling_symlink_to_outside() {
    let tmp = TempDir::new("write-dangling");
    let (ws, outside) = (tmp.path.join("ws"), tmp.path.join("outside"));
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&outside).unwrap();
    if !link(&outside.join("new.txt"), &ws.join("link")) {
        return;
    }
    let reg = guard_registry(&ws);
    let err = run_tool(&reg, "write", json!({"path": "link", "content": "x"}))
        .await
        .unwrap_err();
    assert!(err.contains("symlink"), "{err}");
    assert!(!outside.join("new.txt").exists());
}

#[cfg(any(unix, windows))]
#[tokio::test(flavor = "current_thread")]
async fn write_refuses_dangling_dir_symlink_component() {
    let tmp = TempDir::new("write-dangling-dir");
    let (ws, outside) = (tmp.path.join("ws"), tmp.path.join("outside"));
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&outside).unwrap();
    if !link(&outside.join("missing_dir"), &ws.join("d")) {
        return;
    }
    let reg = guard_registry(&ws);
    run_tool(&reg, "write", json!({"path": "d/x.txt", "content": "x"}))
        .await
        .unwrap_err();
    assert!(!outside.join("missing_dir").exists());
}

#[cfg(any(unix, windows))]
#[tokio::test(flavor = "current_thread")]
async fn write_through_inside_symlink_still_works() {
    let tmp = TempDir::new("write-inside-link");
    fs::write(tmp.path.join("real.txt"), "old\n").unwrap();
    if !link(&tmp.path.join("real.txt"), &tmp.path.join("l")) {
        return;
    }
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "read", json!({"path": "l"})).await.unwrap();
    run_tool(&reg, "write", json!({"path": "l", "content": "new\n"}))
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(tmp.path.join("real.txt")).unwrap(),
        "new\n"
    );
}

// NTFS junctions need no privilege, so these run on any Windows host. A failed mklink fails the test.
#[cfg(windows)]
fn make_junction(link: &std::path::Path, target: &std::path::Path) {
    let out = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .expect("spawn cmd");
    assert!(
        out.status.success(),
        "mklink /J failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(windows)]
#[tokio::test(flavor = "current_thread")]
async fn write_refuses_dangling_junction_component() {
    let tmp = TempDir::new("write-dangling-junction");
    let (ws, outside) = (tmp.path.join("ws"), tmp.path.join("outside"));
    let missing = outside.join("missing_dir");
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&missing).unwrap();
    make_junction(&ws.join("d"), &missing);
    fs::remove_dir(&missing).unwrap(); // junction now dangles
    let reg = guard_registry(&ws);
    let err = run_tool(&reg, "write", json!({"path": "d/x.txt", "content": "x"}))
        .await
        .unwrap_err();
    assert!(err.starts_with("Access denied:"), "{err}");
    assert!(
        err.contains("symlink whose target cannot be resolved"),
        "{err}"
    );
    assert!(!missing.exists());
    fs::remove_dir(ws.join("d")).unwrap(); // remove the link itself, never through it
}

#[cfg(windows)]
#[tokio::test(flavor = "current_thread")]
async fn write_refuses_junction_to_outside_dir() {
    let tmp = TempDir::new("write-junction-escape");
    let (ws, outside) = (tmp.path.join("ws"), tmp.path.join("outside"));
    let real = outside.join("real_dir");
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&real).unwrap();
    make_junction(&ws.join("e"), &real);
    let reg = guard_registry(&ws);
    let err = run_tool(&reg, "write", json!({"path": "e/x.txt", "content": "x"}))
        .await
        .unwrap_err();
    assert!(err.starts_with("Access denied:"), "{err}");
    assert!(!real.join("x.txt").exists());
    fs::remove_dir(ws.join("e")).unwrap(); // remove the link itself, never through it
}

#[test]
fn secret_env_filter_word_boundaries() {
    use rust_lightweight_agent::tools::shell::is_secret_env_name;
    for n in [
        "GITHUB_PAT",
        "MY_PAT_FILE",
        "NPM_AUTH",
        "SESSION_COOKIE",
        "GPG_PRIVATE",
        "OPENAI_API_KEY",
    ] {
        assert!(is_secret_env_name(n), "{n}");
    }
    for n in [
        "PATH",
        "PATHEXT",
        "GIT_AUTHOR_NAME",
        "DBUS_SESSION_BUS_ADDRESS",
        "HOME",
    ] {
        assert!(!is_secret_env_name(n), "{n}");
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn write_new_file_gets_default_mode() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new("atomic-write-newmode");
    // Whatever the umask gives a plain create is what the tool must give too (not 0600).
    let plain = tmp.path.join("plain.txt");
    fs::write(&plain, "x").unwrap();
    let reg = guard_registry(&tmp.path);
    run_tool(&reg, "write", json!({"path": "new.txt", "content": "x"}))
        .await
        .unwrap();
    assert_eq!(
        fs::metadata(tmp.path.join("new.txt"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        fs::metadata(&plain).unwrap().permissions().mode() & 0o777
    );
}
