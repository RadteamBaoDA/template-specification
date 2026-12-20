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
