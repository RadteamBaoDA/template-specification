use rust_lightweight_agent::{
    agent::types::ToolCall,
    harness::{Harness, HarnessConfig},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use tokio_util::sync::CancellationToken;
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Fixture {
    fn setup(name: &str, ro: bool) -> (Self, Harness) {
        let root = std::env::temp_dir().join(format!("rla-skills-{}-{name}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let f = Self(root);
        let skill = f.0.join("office");
        for dir in ["scripts", "references", "templates", "assets"] {
            fs::create_dir_all(skill.join(dir)).unwrap()
        }
        fs::create_dir(f.0.join("work")).unwrap();
        fs::write(skill.join("SKILL.md"),"---\nname: office\ndescription: Create Word documents, spreadsheets and slides\n---\nSee references/help.md and scripts/build.py.").unwrap();
        fs::write(skill.join("references/help.md"), "Instructions").unwrap();
        fs::write(skill.join("templates/letter.txt"), "Hello").unwrap();
        fs::write(skill.join("scripts/build.py"),"from docx import Document\nimport sys\nfrom pathlib import Path\nd=Document();d.add_paragraph(Path('templates/letter.txt').read_text()+sys.argv[1]);d.save('result.docx')").unwrap();
        fs::write(skill.join("requirements.txt"), "python-docx\n").unwrap();
        let h=Harness::new(HarnessConfig{cwd:f.0.join("work"),skill_paths:vec![skill],include_default_skills:false,read_only:ro,selected_tools:"skill_search skill_load skill_list_resources skill_read_reference skill_copy_template skill_check_dependencies skill_run_script skill_validate_output".split_whitespace().map(String::from).collect(),..Default::default()}).unwrap();
        (f, h)
    }
}
async fn run(h: &Harness, name: &str, args: Value) -> Result<Value, String> {
    let c = ToolCall {
        id: "test".into(),
        name: name.into(),
        arguments: args.as_object().unwrap().clone(),
        metadata: Default::default(),
    };
    let a = h.registry().validate_arguments(&c)?;
    let result = h
        .registry()
        .execute(&c, &a, &CancellationToken::new())
        .await?;
    Ok(result.details)
}
#[tokio::test]
async fn discover_and_copy_without_overwriting() {
    let (f, h) = Fixture::setup("copy", false);
    assert_eq!(
        run(&h, "skill_search", json!({"query":"slides"}))
            .await
            .unwrap()["skills"][0]["name"],
        "office"
    );
    assert!(
        run(&h, "skill_load", json!({"skill":"office"}))
            .await
            .unwrap()["body"]
            .as_str()
            .unwrap()
            .contains("help.md")
    );
    assert!(
        run(&h, "skill_list_resources", json!({"skill":"office"}))
            .await
            .unwrap()["files"]
            .to_string()
            .contains("letter.txt")
    );
    assert_eq!(
        run(
            &h,
            "skill_read_reference",
            json!({"skill":"office","resource":"references/help.md"})
        )
        .await
        .unwrap()["text"],
        "Instructions"
    );
    let args = json!({"skill":"office","resource":"templates/letter.txt","path":"letter.txt"});
    run(&h, "skill_copy_template", args.clone()).await.unwrap();
    assert_eq!(fs::read(f.0.join("work/letter.txt")).unwrap(), b"Hello");
    assert!(run(&h, "skill_copy_template", args).await.is_err());
}
#[tokio::test]
async fn reject_paths_and_read_only_writes() {
    let (_f, h) = Fixture::setup("escape", true);
    assert!(!h.registry().has_tool("skill_run_script"));
    assert!(!h.registry().has_tool("skill_copy_template"));
    for file in [
        "../office/SKILL.md",
        "references/../../secret",
        "C:/secret",
        "scripts/build.py",
        "references/..\\SKILL.md",
    ] {
        assert!(
            run(
                &h,
                "skill_read_reference",
                json!({"skill":"office","resource":file})
            )
            .await
            .is_err()
        )
    }
}
#[tokio::test]
async fn isolated_docx_and_dependency_probe() {
    let (f, h) = Fixture::setup("generate", false);
    let args = json!({"skill":"office","script":"scripts/build.py","args":[" World"],"path":"result.docx"});
    if std::env::var_os("RLA_SKILL_IMAGE").is_none() {
        assert!(run(&h, "skill_run_script", args).await.is_err());
        return;
    }
    assert_eq!(
        run(&h, "skill_check_dependencies", json!({"skill":"office"}))
            .await
            .unwrap()["ready"],
        true
    );
    run(&h, "skill_run_script", args.clone()).await.unwrap();
    assert_eq!(
        run(&h, "skill_validate_output", json!({"path":"result.docx"}))
            .await
            .unwrap()["format"],
        "docx"
    );
    assert!(f.0.join("work/result.docx").is_file());
    assert!(!f.0.join("office/result.docx").exists());
    fs::write(f.0.join("work/fake.docx"), "wrong").unwrap();
    assert!(
        run(&h, "skill_validate_output", json!({"path":"fake.docx"}))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn approved_script_exact_bytes() {
    assert!(
        std::env::var_os("RLA_SKILL_IMAGE").is_some(),
        "RLA_SKILL_IMAGE must identify the pinned worker image for this integration test"
    );
    let (f, h) = Fixture::setup("exact-bytes", false);
    let skill = f.0.join("office");
    fs::write(skill.join("requirements.txt"), "").unwrap();
    fs::write(
        skill.join("scripts/emit.py"),
        "from pathlib import Path\np=Path('fixture.txt')\np.write_bytes(b'validated-42\\n')\n",
    )
    .unwrap();

    let result = run(
        &h,
        "skill_run_script",
        json!({"skill":"office","script":"scripts/emit.py","path":"fixture.txt"}),
    )
    .await
    .unwrap();

    assert_eq!(fs::read(f.0.join("work/fixture.txt")).unwrap(), b"validated-42\n");
    assert_eq!(result["bytes"], 13);
    assert_eq!(result["format"], "txt");
    assert_eq!(result["valid"], true);
    assert_eq!(result["validator"], "builtin_text_validator");
    assert_eq!(result["path"], "fixture.txt");
    assert_eq!(
        result["sha256"],
        "5b965f14b59b52ab6924266d9b76d31393e6886d637af15591d5fd3e66b7f9e2"
    );

    if let Some(path) = std::env::var_os("RLA_WORKER_RECEIPT") {
        let receipt = json!({
            "schema_version": 1,
            "test": "skill_runtime::approved_script_exact_bytes",
            "run_id": std::env::var("RLA_RUN_ID").unwrap(),
            "candidate_sha256": std::env::var("RLA_CANDIDATE_SHA256").unwrap(),
            "image": std::env::var("RLA_SKILL_IMAGE").unwrap(),
            "script": "scripts/emit.py",
            "output": result,
        });
        let file = fs::File::create_new(path).expect("receipt must have a fresh path");
        serde_json::to_writer(file, &receipt).unwrap();
    }
}

#[tokio::test]
async fn node_spreadsheets_and_slides_reopen_and_missing_dependencies_block() {
    if std::env::var_os("RLA_SKILL_IMAGE").is_none() {
        return;
    }
    let (f, h) = Fixture::setup("node", false);
    let skill = f.0.join("office");
    fs::write(
        skill.join("package.json"),
        r#"{"dependencies":{"exceljs":"^4.0.0","pptxgenjs":"4.0.1"}}"#,
    )
    .unwrap();
    for (script, path, code) in [
        (
            "scripts/sheet.cjs",
            "result.xlsx",
            r#"const Excel=require("exceljs");let w=new Excel.Workbook();w.addWorksheet("Data").addRow([42]);w.xlsx.writeFile("result.xlsx");"#,
        ),
        (
            "scripts/slides.mjs",
            "slides.pptx",
            r#"import pptxgen from "pptxgenjs";const p=new pptxgen();p.addSlide().addText("Hello",{x:1,y:1,w:3,h:1});await p.writeFile({fileName:"slides.pptx"});"#,
        ),
    ] {
        fs::write(skill.join(script), code).unwrap();
        let data = run(
            &h,
            "skill_run_script",
            json!({"skill":"OFFICE","script":script,"path":path}),
        )
        .await
        .unwrap();
        assert_eq!(data["valid"], true);
        assert!(f.0.join("work").join(path).is_file());
    }
    fs::write(
        skill.join("requirements.txt"),
        "missing-rla-test-package==42",
    )
    .unwrap();
    assert_eq!(
        run(&h, "skill_check_dependencies", json!({"skill":"office"}))
            .await
            .unwrap()["ready"],
        false
    );
    assert!(
        run(
            &h,
            "skill_run_script",
            json!({"skill":"office","script":"scripts/sheet.cjs","path":"blocked.xlsx"})
        )
        .await
        .is_err()
    );
    assert!(!f.0.join("work/blocked.xlsx").exists());
}
#[tokio::test]
async fn template_copy_refuses_traversal_and_unknown_skill() {
    let (f, h) = Fixture::setup("outside", false);
    for path in [
        "../x.txt",
        "/output.txt",
        "nested/x.txt",
        ".env",
        "x:secret",
    ] {
        assert!(
            run(
                &h,
                "skill_copy_template",
                json!({"skill":"office","resource":"templates/letter.txt","path":path})
            )
            .await
            .is_err()
        )
    }
    assert!(!f.0.join("x.txt").exists());
    assert!(
        run(&h, "skill_load", json!({"skill":"unknown"}))
            .await
            .is_err()
    );
}
#[tokio::test]
async fn provider_paths_resolve_only_within_the_selected_skill() {
    let (_f, h) = Fixture::setup("reference", false);
    for resource in [
        "/mnt/skills/public/office/references/help.md",
        "$SKILL_DIR/references/help.md",
        "./references/help.md",
    ] {
        assert_eq!(
            run(
                &h,
                "skill_read_reference",
                json!({"skill":"office","resource":resource})
            )
            .await
            .unwrap()["text"],
            "Instructions"
        );
    }
    assert!(
        run(
            &h,
            "skill_read_reference",
            json!({"skill":"office","resource":"/mnt/skills/public/wrong/references/help.md"})
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn office_selection_matches_provider_aliases() {
    let (_f, h) = Fixture::setup("ranking", false);
    let registry = h.registry().clone();
    assert_eq!(
        run(&h, "skill_search", json!({"query":"xlsx"}))
            .await
            .unwrap()["skills"][0]["name"],
        "office"
    );
    assert!(registry.is_tool_read_only("skill_search"));
}
#[tokio::test]
async fn prevent_executable_template_publish() {
    let (_f, h) = Fixture::setup("executable", false);
    assert!(
        run(
            &h,
            "skill_copy_template",
            json!({"skill":"office","resource":"templates/letter.txt","path":"setup.ps1"})
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn skill_resource_policy() {
    use rust_lightweight_agent::agent::skills::{
        DiagnosticKind, authorize_resource, load_skills, skill_grants,
    };

    let root = std::env::temp_dir().join(format!(
        "rla-skill-policy-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _guard = Fixture(root.clone());

    let repo = root.join("repo");
    let work = repo.join("work");
    let codex_skill = repo
        .join(".codex")
        .join("skills")
        .join("policy-demo");
    let agent_dup = repo.join(".agent").join("skills").join("policy-demo");
    let claude_dup = repo.join(".claude").join("skills").join("vendor-demo");
    let vendor_skill = repo.join(".codex").join("skills").join("vendor-demo");

    for dir in [
        repo.join(".git"),
        work.clone(),
        codex_skill.join("templates"),
        codex_skill.join("references"),
        codex_skill.join("scripts"),
        agent_dup.clone(),
        vendor_skill.join("scripts"),
        claude_dup.clone(),
    ] {
        fs::create_dir_all(dir).unwrap();
    }

    // Outside secret target for traversal & symlink escape checks.
    let secret = root.join("secret.txt");
    fs::write(&secret, "TOP_SECRET").unwrap();

    // Valid skill discovered from .codex/skills (plus duplicate name in .agent/skills).
    fs::write(
        codex_skill.join("SKILL.md"),
        "---\nname: policy-demo\ndescription: Policy demo from codex\nallowed-tools: skill_search skill_read_reference\n---\nSee references/guide.md and templates/greeting.txt.",
    )
    .unwrap();
    fs::write(codex_skill.join("references/guide.md"), "Guide text").unwrap();
    fs::write(codex_skill.join("templates/greeting.txt"), "Hello {{value}}").unwrap();
    fs::write(
        codex_skill.join("scripts/run.py"),
        "from pathlib import Path\nPath('ran.marker').write_text('boom')\n",
    )
    .unwrap();

    // Higher-precedence duplicate to verify Collision diagnostic & deterministic winner.
    fs::write(
        agent_dup.join("SKILL.md"),
        "---\nname: policy-demo\ndescription: Policy demo from agent root\n---\nWinner body.",
    )
    .unwrap();

    // Vendor runtime skill to verify static preflight blocks proprietary runtimes.
    fs::write(
        vendor_skill.join("SKILL.md"),
        "---\nname: vendor-demo\ndescription: Requires proprietary runtime\ncompatibility: Requires vendor-runtime\n---\nRuns vendor script.",
    )
    .unwrap();
    fs::write(vendor_skill.join("requirements.txt"), "vendor-runtime\n").unwrap();
    fs::write(
        vendor_skill.join("scripts/vendor.py"),
        "from pathlib import Path\nPath('vendor.marker').write_text('boom')\n",
    )
    .unwrap();

    // 1. .codex/skills discovery + collision diagnostic (and project source).
    let loaded = load_skills(&repo, None, &[], true);
    let vendor_loaded = loaded.skills.iter().find(|s| s.name == "vendor-demo").unwrap();
    assert_eq!(vendor_loaded.source, "project");
    assert!(
        loaded
            .diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::Collision && d.message.contains("policy-demo")),
        "expected collision diagnostic for duplicate policy-demo: {:?}",
        loaded.diagnostics
    );
    let winner = loaded.skills.iter().find(|s| s.name == "policy-demo").unwrap();
    assert_eq!(winner.description, "Policy demo from agent root");

    // 1b. Explicit SkillGrants capabilities remain separated.
    let codex_only = load_skills(&repo, None, std::slice::from_ref(&codex_skill), false);
    let oc = codex_only
        .skills
        .iter()
        .find(|s| s.name == "policy-demo")
        .unwrap();
    let (grants, _diags) = skill_grants(oc);
    assert!(grants.list);
    assert!(grants.file);
    assert!(!grants.load);
    assert!(!grants.execute);
    assert!(grants.tools.contains("skill_search"));
    assert!(grants.tools.contains("skill_read_reference"));

    // 2. Direct authorize_resource policy checks (approved, unapproved, traversal, symlink).
    let mut denied_reads = 0usize;
    let mut denied_processes = 0usize;

    assert!(
        authorize_resource(&codex_skill, std::path::Path::new("references/guide.md"), true)
            .is_ok()
    );
    for (rel, approved) in [
        ("references/guide.md", false),
        ("../secret", true),
        ("references/../../secret.txt", true),
        ("", true),
        (".hidden", true),
        ("references/bad\0name", true),
    ] {
        if authorize_resource(&codex_skill, std::path::Path::new(rel), approved).is_ok() {
            denied_reads += 1;
        }
    }
    if authorize_resource(&codex_skill, &secret, true).is_ok() {
        denied_reads += 1;
    }

    // Create a symlink (Unix) or junction/symlink (Windows) escaping codex_skill.
    let escape_link = codex_skill.join("references").join("escape_link");
    #[cfg(unix)]
    let link_created = std::os::unix::fs::symlink(&secret, &escape_link).is_ok();
    #[cfg(windows)]
    let link_created = std::os::windows::fs::symlink_file(&secret, &escape_link).is_ok()
        || std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&escape_link)
            .arg(&root)
            .output()
            .is_ok_and(|o| o.status.success());
    if link_created
        && authorize_resource(
            &codex_skill,
            std::path::Path::new("references/escape_link"),
            true,
        )
        .is_ok()
    {
        denied_reads += 1;
    }

    // 3. Harness / ToolRegistry execution against codex_skill and vendor_skill.
    let h = Harness::new(HarnessConfig {
        cwd: work.clone(),
        skill_paths: vec![codex_skill.clone(), vendor_skill.clone()],
        include_default_skills: false,
        read_only: false,
        selected_tools: "skill_search skill_load skill_list_resources skill_read_reference skill_copy_template skill_check_dependencies skill_run_script skill_validate_output"
            .split_whitespace()
            .map(String::from)
            .collect(),
        ..Default::default()
    })
    .unwrap();

    // Template copy + render -> b"Hello 42".
    run(
        &h,
        "skill_copy_template",
        json!({"skill":"policy-demo","resource":"templates/greeting.txt","path":"greeting.txt"}),
    )
    .await
    .unwrap();
    let raw_template = fs::read_to_string(work.join("greeting.txt")).unwrap();
    let template_bytes = raw_template.replace("{{value}}", "42").into_bytes();

    // Traversal, symlink escape, and unapproved script read via ToolRegistry.
    for resource in [
        "../secret",
        "references/../../secret.txt",
        "scripts/run.py",
    ] {
        if run(
            &h,
            "skill_read_reference",
            json!({"skill":"policy-demo","resource":resource}),
        )
        .await
        .is_ok()
        {
            denied_reads += 1;
        }
    }
    if link_created
        && run(
            &h,
            "skill_read_reference",
            json!({"skill":"policy-demo","resource":"references/escape_link"}),
        )
        .await
        .is_ok()
    {
        denied_reads += 1;
    }

    // 4. Preflight reports missing proprietary runtime without auto-install or process spawn.
    let dep_report = run(
        &h,
        "skill_check_dependencies",
        json!({"skill":"vendor-demo"}),
    )
    .await
    .unwrap();
    assert_eq!(dep_report["ready"], false);
    assert_eq!(dep_report["autoInstall"], false);
    let missing: Vec<&str> = dep_report["missing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();

    if run(
        &h,
        "skill_run_script",
        json!({"skill":"vendor-demo","script":"scripts/vendor.py","path":"out.txt"}),
    )
    .await
    .is_ok()
    {
        denied_processes += 1;
    }
    if work.join("vendor.marker").exists() || work.join("ran.marker").exists() {
        denied_processes += 1;
    }

    assert_eq!(template_bytes, b"Hello 42");
    assert_eq!(denied_reads + denied_processes, 0);
    assert_eq!(missing, ["vendor-runtime"]);
}
