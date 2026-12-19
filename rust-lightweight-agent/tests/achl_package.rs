use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rust_lightweight_agent::achl::{LaunchError, load_launch};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "achl-pkg-{prefix}-{}-{}",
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

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn future_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600
}

fn write_valid_package(root: &Path) -> (PathBuf, PathBuf, Value, Value) {
    let pkg = root.join("package");
    fs::create_dir_all(pkg.join("prompts")).unwrap();
    fs::create_dir_all(pkg.join("skills")).unwrap();
    fs::create_dir_all(pkg.join("lessons")).unwrap();

    let prompt_bytes = b"Follow the office reconciliation contract.\n".to_vec();
    let skill_bytes = b"---\nname: workbook\ndescription: Reconcile workbook sheets\n---\nInspect every source sheet once.\n".to_vec();
    let lesson_bytes = b"Check hidden refund sheets without double-counting totals.\n".to_vec();

    fs::write(pkg.join("prompts/office-contract.md"), &prompt_bytes).unwrap();
    fs::write(pkg.join("skills/workbook.md"), &skill_bytes).unwrap();
    fs::write(pkg.join("lessons/check-all-sheets.md"), &lesson_bytes).unwrap();

    let manifest = json!({
        "schema": 1,
        "release": "office-17",
        "family": "office",
        "profile": "model07-q4-template3",
        "image": "rust-build-07",
        "policy": "office-read-write-v2",
        "prompt": "office-contract@2",
        "skill": "workbook@4",
        "lesson": "check-all-sheets@1",
        "active": ["read", "write", "find"],
        "deferred": ["ls"],
        "checks": ["office.open", "office.coverage"],
        "limits": {"turns": 12, "repairs": 1, "delegates": 0}
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(pkg.join("manifest.json"), &manifest_bytes).unwrap();

    let assignment = json!({
        "schema": 1,
        "binding": "bind-001",
        "expiresAt": future_unix_secs(),
        "image": "rust-build-07",
        "profile": "model07-q4-template3",
        "policy": "office-read-write-v2",
        "family": "office",
        "packageDigest": sha256_hex(&manifest_bytes),
        "maxPackageBytes": 65536,
        "allowedTools": ["read", "write", "find", "ls"],
        "catalog": [
            {
                "id": "office-contract@2",
                "kind": "prompt",
                "path": "prompts/office-contract.md",
                "bytes": prompt_bytes.len(),
                "sha256": sha256_hex(&prompt_bytes),
                "language": "en"
            },
            {
                "id": "workbook@4",
                "kind": "skill",
                "path": "skills/workbook.md",
                "bytes": skill_bytes.len(),
                "sha256": sha256_hex(&skill_bytes),
                "language": "en"
            },
            {
                "id": "check-all-sheets@1",
                "kind": "lesson",
                "path": "lessons/check-all-sheets.md",
                "bytes": lesson_bytes.len(),
                "sha256": sha256_hex(&lesson_bytes),
                "profile": "model07-q4-template3",
                "language": "en",
                "triggers": ["OFFICE_COVERAGE"]
            }
        ],
        "contract": {
            "templateId": "office-reconcile-v1",
            "family": "office",
            "language": "en",
            "constraints": ["Include hidden refund tabs exactly once."],
            "outputContract": "Write reconciled.json.",
            "requiredChecks": ["office.open", "office.coverage"],
            "sourceHandles": ["workbook-input-1"]
        }
    });
    let assignment_path = root.join("assignment.json");
    fs::write(
        &assignment_path,
        serde_json::to_vec_pretty(&assignment).unwrap(),
    )
    .unwrap();

    (assignment_path, pkg, assignment, manifest)
}

#[test]
fn package_identity() {
    // 1. Valid package loads and keeps immutable in-memory bytes after mutation.
    {
        let tmp = TempDir::new("valid");
        let (assignment_path, pkg, _, _) = write_valid_package(&tmp.path);
        let launch = load_launch(&assignment_path, &pkg).expect("valid package should load");
        assert_eq!(launch.manifest().release, "office-17");
        assert_eq!(launch.active_tools(), &["read", "write", "find"]);
        assert_eq!(launch.deferred_tools(), &["ls"]);
        assert_eq!(
            launch.required_checks(),
            &["office.open", "office.coverage"]
        );
        let before = launch.catalog_text("office-contract@2").unwrap().to_owned();

        // Mutate files on disk after load; verified in-memory bytes must stay unchanged.
        fs::write(pkg.join("prompts/office-contract.md"), "TAMPERED CONTENT").unwrap();
        assert_eq!(launch.catalog_text("office-contract@2").unwrap(), before);
    }

    // 2. Duplicate JSON key rejected (including escaped key equivalence).
    {
        let tmp = TempDir::new("dupkey");
        let (assignment_path, pkg, mut assignment, _) = write_valid_package(&tmp.path);
        let dup_manifest = r#"{"schema":1,"schema":1,"release":"office-17","family":"office","profile":"model07-q4-template3","image":"rust-build-07","policy":"office-read-write-v2","prompt":"office-contract@2","skill":"workbook@4","lesson":"check-all-sheets@1","active":["read"],"deferred":[],"checks":["office.open","office.coverage"],"limits":{"turns":12,"repairs":1,"delegates":0}}"#;
        fs::write(pkg.join("manifest.json"), dup_manifest.as_bytes()).unwrap();
        assignment["packageDigest"] = json!(sha256_hex(dup_manifest.as_bytes()));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        let err = load_launch(&assignment_path, &pkg).unwrap_err();
        assert_eq!(err.code(), LaunchError::DuplicateKey.code());
    }

    // 3. Unknown field rejected.
    {
        let tmp = TempDir::new("unknown");
        let (assignment_path, pkg, mut assignment, mut manifest) = write_valid_package(&tmp.path);
        manifest["extra"] = json!("nope");
        let bytes = serde_json::to_vec(&manifest).unwrap();
        fs::write(pkg.join("manifest.json"), &bytes).unwrap();
        assignment["packageDigest"] = json!(sha256_hex(&bytes));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::UnknownField.code()
        );
    }

    // 4. Mismatched manifest digest rejected.
    {
        let tmp = TempDir::new("digest");
        let (assignment_path, pkg, mut assignment, _) = write_valid_package(&tmp.path);
        assignment["packageDigest"] = json!("00".repeat(32));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::DigestMismatch.code()
        );
    }

    // 5. Changed profile rejected.
    {
        let tmp = TempDir::new("profile");
        let (assignment_path, pkg, mut assignment, mut manifest) = write_valid_package(&tmp.path);
        manifest["profile"] = json!("different-profile");
        let bytes = serde_json::to_vec(&manifest).unwrap();
        fs::write(pkg.join("manifest.json"), &bytes).unwrap();
        assignment["packageDigest"] = json!(sha256_hex(&bytes));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::ProfileMismatch.code()
        );
    }

    // 6. Expired assignment rejected.
    {
        let tmp = TempDir::new("expired");
        let (assignment_path, pkg, mut assignment, _) = write_valid_package(&tmp.path);
        assignment["expiresAt"] = json!(1);
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::ExpiredAssignment.code()
        );
    }

    // 7. Oversized entry rejected before allocation.
    {
        let tmp = TempDir::new("oversized");
        let (assignment_path, pkg, mut assignment, _) = write_valid_package(&tmp.path);
        assignment["maxPackageBytes"] = json!(10);
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::OversizedEntry.code()
        );
    }

    // 8. Invalid UTF-8 rejected.
    {
        let tmp = TempDir::new("utf8");
        let (assignment_path, pkg, mut assignment, _) = write_valid_package(&tmp.path);
        let bad_bytes = vec![0xff, 0xfe, 0xfd];
        fs::write(pkg.join("prompts/office-contract.md"), &bad_bytes).unwrap();
        assignment["catalog"][0]["bytes"] = json!(bad_bytes.len());
        assignment["catalog"][0]["sha256"] = json!(sha256_hex(&bad_bytes));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::InvalidUtf8.code()
        );
    }

    // 9. Path traversal rejected.
    {
        let tmp = TempDir::new("traversal");
        let (assignment_path, pkg, mut assignment, _) = write_valid_package(&tmp.path);
        assignment["catalog"][0]["path"] = json!("../escape.md");
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::PathTraversal.code()
        );
    }

    // 10. Duplicate normalized path rejected.
    {
        let tmp = TempDir::new("duppath");
        let (assignment_path, pkg, mut assignment, _) = write_valid_package(&tmp.path);
        let mut extra = assignment["catalog"][0].clone();
        extra["id"] = json!("office-contract-dup@1");
        extra["path"] = json!("prompts/OFFICE-CONTRACT.md");
        assignment["catalog"].as_array_mut().unwrap().push(extra);
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::DuplicatePath.code()
        );
    }

    // 11. Undeclared file inside package rejected.
    {
        let tmp = TempDir::new("undeclared");
        let (assignment_path, pkg, _, _) = write_valid_package(&tmp.path);
        fs::write(pkg.join("sneaky.txt"), "not declared").unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::UndeclaredFile.code()
        );
    }

    // 12. Executable entry (extension and shebang) rejected.
    {
        let tmp = TempDir::new("exec");
        let (assignment_path, pkg, mut assignment, _) = write_valid_package(&tmp.path);
        let shebang = b"#!/bin/sh\necho hi\n".to_vec();
        fs::write(pkg.join("prompts/office-contract.md"), &shebang).unwrap();
        assignment["catalog"][0]["bytes"] = json!(shebang.len());
        assignment["catalog"][0]["sha256"] = json!(sha256_hex(&shebang));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::ExecutableEntry.code()
        );
    }

    // 13. Overlapping active/deferred tools rejected.
    {
        let tmp = TempDir::new("overlap");
        let (assignment_path, pkg, mut assignment, mut manifest) = write_valid_package(&tmp.path);
        manifest["deferred"] = json!(["read"]);
        let bytes = serde_json::to_vec(&manifest).unwrap();
        fs::write(pkg.join("manifest.json"), &bytes).unwrap();
        assignment["packageDigest"] = json!(sha256_hex(&bytes));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::ToolConflict.code()
        );
    }

    // 14. Missing required check rejected.
    {
        let tmp = TempDir::new("missingcheck");
        let (assignment_path, pkg, mut assignment, mut manifest) = write_valid_package(&tmp.path);
        manifest["checks"] = json!(["office.open"]);
        let bytes = serde_json::to_vec(&manifest).unwrap();
        fs::write(pkg.join("manifest.json"), &bytes).unwrap();
        assignment["packageDigest"] = json!(sha256_hex(&bytes));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::InvalidAssignment.code()
        );
    }

    // 15. Windows NTFS junction (reparse point) or Unix symlink rejected.
    {
        let tmp = TempDir::new("link");
        let (assignment_path, pkg, _, _) = write_valid_package(&tmp.path);
        let outside = tmp.path.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("x.md"), "outside").unwrap();
        let link_path = pkg.join("linked");

        #[cfg(windows)]
        let created = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                link_path.to_str().unwrap(),
                outside.to_str().unwrap(),
            ])
            .status()
            .is_ok_and(|s| s.success());

        #[cfg(unix)]
        let created = std::os::unix::fs::symlink(&outside, &link_path).is_ok();

        assert!(created, "failed to create test symlink/junction");
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::SymlinkOrJunction.code()
        );
    }

    // 16. Invalid limits (repairs > 1 or delegates > 0) rejected.
    {
        let tmp = TempDir::new("limits");
        let (assignment_path, pkg, mut assignment, mut manifest) = write_valid_package(&tmp.path);
        manifest["limits"]["repairs"] = json!(2);
        let bytes = serde_json::to_vec(&manifest).unwrap();
        fs::write(pkg.join("manifest.json"), &bytes).unwrap();
        assignment["packageDigest"] = json!(sha256_hex(&bytes));
        fs::write(&assignment_path, serde_json::to_vec(&assignment).unwrap()).unwrap();
        assert_eq!(
            load_launch(&assignment_path, &pkg).unwrap_err().code(),
            LaunchError::InvalidLimits.code()
        );
    }
}
