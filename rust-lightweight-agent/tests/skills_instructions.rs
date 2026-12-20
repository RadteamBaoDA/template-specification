use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use rust_lightweight_agent::agent::cache_stats::compute_cache_stats;
use rust_lightweight_agent::agent::diff::{EditOp, apply_edits_to_original_content};
use rust_lightweight_agent::agent::frontmatter::{parse_frontmatter, strip_frontmatter};
use rust_lightweight_agent::agent::instructions::load_project_context_files;
use rust_lightweight_agent::agent::prompt::{
    BuildSystemPromptOptions, PromptTemplate, SystemPromptModel, build_system_prompt,
    diff_system_prompt_sections, expand_prompt_template, load_prompt_templates, parse_command_args,
    substitute_args,
};
use rust_lightweight_agent::agent::skills::{
    DiagnosticKind, SkillReadTool, expand_skill_command, format_skills_for_prompt, load_skills,
    skills_over_budget, validate_skill_name,
};
use rust_lightweight_agent::agent::subagents::{
    load_custom_agents, load_custom_agents_with_diagnostics, normalize_agent_tool,
};
use rust_lightweight_agent::agent::trust::{
    DefaultProjectTrust, ProjectTrustStore, has_trust_requiring_project_resources,
    resolve_project_trust,
};
use rust_lightweight_agent::agent::types::{Block, Fields, Message, StopReason};
use rust_lightweight_agent::harness::{Harness, HarnessConfig};
use serde_json::json;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agent-skills-{prefix}-{}-{}",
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

#[test]
fn frontmatter_and_context_instructions_ancestor_order() {
    let tmp = TempDir::new("ctx");
    let agent_dir = tmp.path.join("agent");
    let workspace = tmp.path.join("repo").join("packages").join("app");
    fs::create_dir_all(&agent_dir).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(tmp.path.join("repo").join(".git")).unwrap();

    fs::write(agent_dir.join("AGENTS.md"), "\u{feff}Global agent rule").unwrap();
    fs::write(tmp.path.join("repo").join("CLAUDE.md"), "Repo rule").unwrap();
    fs::write(
        tmp.path
            .join("repo")
            .join("packages")
            .join("AGENTS.override.md"),
        "Override rule",
    )
    .unwrap();
    fs::write(
        tmp.path.join("repo").join("packages").join("AGENTS.md"),
        "Shadowed by override",
    )
    .unwrap();
    fs::write(workspace.join("AGENTS.md"), "Leaf app rule").unwrap();

    let files = load_project_context_files(&workspace, Some(&agent_dir));
    let contents: Vec<&str> = files.iter().map(|f| f.content.as_str()).collect();
    assert_eq!(
        contents,
        vec![
            "Global agent rule",
            "Repo rule",
            "Override rule",
            "Leaf app rule",
        ]
    );

    let parsed = parse_frontmatter(
        "\u{feff}---\r\nname: my-skill\r\ndescription: \"Line 1\"\r\ndisable-model-invocation: true\r\n---\r\nBody text\r\n",
    )
    .unwrap();
    assert_eq!(parsed.fields["name"], "my-skill");
    assert_eq!(parsed.fields["description"], "Line 1");
    assert_eq!(parsed.fields["disable-model-invocation"], true);
    assert_eq!(parsed.body, "Body text");
    assert_eq!(
        strip_frontmatter("---\ndescription: x\n---\nHello"),
        "Hello"
    );
}

#[test]
fn skills_discovery_validation_prompt_xml_and_expansion() {
    let tmp = TempDir::new("skills");
    let cwd = tmp.path.join("proj");
    let skills_root = cwd.join(".agent").join("skills");
    let review_dir = skills_root.join("code-review");
    let nested_ignored = review_dir.join("ignored-sub");
    let hidden_dir = skills_root.join("secret-skill");
    let bad_dir = skills_root.join("Bad_Name");
    fs::create_dir_all(&nested_ignored).unwrap();
    fs::create_dir_all(&hidden_dir).unwrap();
    fs::create_dir_all(&bad_dir).unwrap();

    fs::write(skills_root.join(".gitignore"), "ignored-root.md\n").unwrap();
    fs::write(
        skills_root.join("ignored-root.md"),
        "---\ndescription: should be ignored\n---\nIgnored",
    )
    .unwrap();
    fs::write(
        skills_root.join("quick-note.md"),
        "---\nname: quick-note\ndescription: Direct root skill\n---\nUse quick note.",
    )
    .unwrap();
    fs::write(
        review_dir.join("SKILL.md"),
        "---\nname: code-review\ndescription: Review diffs & <security> risks\n---\nStep 1: check tests.",
    )
    .unwrap();
    // Should not recurse into nested dir under SKILL.md root:
    fs::write(
        nested_ignored.join("SKILL.md"),
        "---\nname: nested\ndescription: Should not load\n---\n",
    )
    .unwrap();
    fs::write(
        hidden_dir.join("SKILL.md"),
        "---\nname: secret-skill\ndescription: Hidden from prompt\ndisable-model-invocation: true\n---\nSecret steps",
    )
    .unwrap();
    fs::write(
        bad_dir.join("SKILL.md"),
        "---\nname: Bad_Name\ndescription: Invalid name test\n---\nBody",
    )
    .unwrap();

    let extra_dup = tmp.path.join("extra-review");
    fs::create_dir_all(&extra_dup).unwrap();
    fs::write(
        extra_dup.join("SKILL.md"),
        "---\nname: code-review\ndescription: Duplicate skill\n---\nDup",
    )
    .unwrap();

    let loaded = load_skills(&cwd, None, std::slice::from_ref(&extra_dup), true);
    let names: Vec<&str> = loaded.skills.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"code-review"));
    assert!(names.contains(&"quick-note"));
    assert!(names.contains(&"secret-skill"));
    assert!(!names.contains(&"nested"));
    assert!(
        loaded
            .diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::Collision && d.message.contains("code-review"))
    );
    assert!(
        loaded
            .diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::Warning && d.message.contains("lowercase"))
    );
    assert!(!validate_skill_name("-bad--").is_empty());

    let xml = format_skills_for_prompt(&loaded.skills, SkillReadTool::Read);
    assert!(xml.contains("<available_skills>"));
    assert!(xml.contains("Review diffs &amp; &lt;security&gt; risks"));
    assert!(!xml.contains("secret-skill"));

    let expanded = expand_skill_command("/skill:secret-skill focus auth", &loaded.skills)
        .unwrap()
        .unwrap();
    assert!(expanded.contains("<skill name=\"secret-skill\""));
    assert!(expanded.contains("Secret steps"));
    assert!(expanded.ends_with("focus auth"));
}

fn template(content: &str) -> PromptTemplate {
    PromptTemplate {
        name: "review".into(),
        description: String::new(),
        argument_hint: None,
        content: content.into(),
        file_path: PathBuf::from("review.md"),
    }
}

#[test]
fn template_without_placeholder_appends_arguments() {
    let tpls = vec![template("Review the code.")];
    assert_eq!(
        expand_prompt_template("/review src/a.rs", &tpls).unwrap(),
        "Review the code.\n\nARGUMENTS: src/a.rs"
    );
    // Raw argument string as typed, trimmed: quotes and spacing are kept.
    assert_eq!(
        expand_prompt_template(r#"/review  "src/a b.rs"  fast  "#, &tpls).unwrap(),
        "Review the code.\n\nARGUMENTS: \"src/a b.rs\"  fast"
    );
    // No args, or whitespace-only args: template unchanged.
    assert_eq!(
        expand_prompt_template("/review", &tpls).unwrap(),
        "Review the code."
    );
    assert_eq!(
        expand_prompt_template("/review    ", &tpls).unwrap(),
        "Review the code."
    );
}

#[test]
fn template_keeps_multi_digit_dollar() {
    assert_eq!(
        substitute_args("costs $100 for $1", &["x".into()]),
        "costs $100 for x"
    );
    assert_eq!(substitute_args("$1. $1, $1", &["x".into()]), "x. x, x");
    let tpls = vec![template("costs $100 for $1")];
    // $1 is a placeholder, so no ARGUMENTS line is appended.
    assert_eq!(
        expand_prompt_template("/review x", &tpls).unwrap(),
        "costs $100 for x"
    );
    // $100 alone is not a placeholder: it is literal and ARGUMENTS is appended.
    let money = vec![template("Price is $100.")];
    assert_eq!(
        expand_prompt_template("/review x", &money).unwrap(),
        "Price is $100.\n\nARGUMENTS: x"
    );
}

#[test]
fn template_all_args_placeholders_unchanged() {
    let tpls = vec![template("All=$ARGUMENTS and $@")];
    assert_eq!(
        expand_prompt_template("/review a b", &tpls).unwrap(),
        "All=a b and a b"
    );
}

#[test]
fn prompt_templates_and_system_prompt_sections() {
    let tmp = TempDir::new("prompt");
    let prompts_dir = tmp.path.join(".agent").join("prompts");
    fs::create_dir_all(&prompts_dir).unwrap();
    fs::write(
        prompts_dir.join("review.md"),
        "---\ndescription: Review a file\n---\nInspect $1 with ${2:-strict} and rest ${@:2:1}. All=$ARGUMENTS",
    )
    .unwrap();

    assert_eq!(
        parse_command_args(r#"src/main.rs "hello \"world\"" 'single'"#),
        vec!["src/main.rs", "hello \"world\"", "single"]
    );
    assert_eq!(
        substitute_args("$1 ${2:-def} $@", &["$2".into()]),
        "$2 def $2"
    );

    let templates = load_prompt_templates(&tmp.path, Some(&tmp.path.join("agent-home")), &[], true);
    assert_eq!(templates.len(), 1);
    let expanded = expand_prompt_template("/review \"src/a.rs\" fast extra", &templates).unwrap();
    assert_eq!(
        expanded,
        "Inspect src/a.rs with fast and rest fast. All=src/a.rs fast extra"
    );

    let opts = BuildSystemPromptOptions {
        selected_tools: vec!["read".into(), "edit".into()],
        tool_snippets: BTreeMap::from([
            ("read".into(), "Read file contents".into()),
            ("edit".into(), "Edit file".into()),
        ]),
        tool_guidelines: BTreeMap::from([(
            "read".into(),
            vec!["Use read to examine files instead of cat or sed.".into()],
        )]),
        model: Some(SystemPromptModel {
            id: "test-1".into(),
            name: "Test Model".into(),
            provider: "mock".into(),
        }),
        cwd: tmp.path.clone(),
        ..Default::default()
    };
    let rendered = build_system_prompt(&opts).unwrap();
    assert!(rendered.contains("<tools>\n- read: Read file contents"));
    assert!(rendered.contains("<rules>\n- Use read to examine files instead of cat or sed."));
    assert!(rendered.contains("<model>\nYou are powered by the model Test Model"));
    assert!(rendered.contains("<cwd>"));

    let prev = BTreeMap::from([("preamble".into(), "a".into()), ("old".into(), "x".into())]);
    let curr = BTreeMap::from([("preamble".into(), "b".into()), ("new".into(), "y".into())]);
    let diff = diff_system_prompt_sections(&prev, &curr).unwrap();
    assert_eq!(diff.get("preamble"), Some(&Some("b".into())));
    assert_eq!(diff.get("old"), Some(&None));
    assert_eq!(diff.get("new"), Some(&Some("y".into())));
}

#[test]
fn edit_diff_preserves_mixed_endings_and_supports_fuzzy_fallback() {
    let mixed = "\u{feff}line1\r\nline2\r\nline3\r\n";
    let applied = apply_edits_to_original_content(
        mixed,
        &[EditOp {
            old_text: "line2\n".into(),
            new_text: "LINE2\nEXTRA\n".into(),
            replace_all: false,
        }],
    )
    .unwrap();
    assert_eq!(
        applied.updated,
        "\u{feff}line1\r\nLINE2\r\nEXTRA\r\nline3\r\n"
    );
    assert_eq!(applied.first_changed_line, Some(2));
    assert!(applied.unified_diff.contains("-line2"));
    assert!(applied.unified_diff.contains("+LINE2"));

    // Trailing-whitespace fallback splices only the matched line
    let padded = "let a = 1;   \nlet b = 2;\n";
    let fuzzy = apply_edits_to_original_content(
        padded,
        &[EditOp {
            old_text: "let a = 1;\nlet b = 2;".into(),
            new_text: "let a = 9;\nlet b = 2;".into(),
            replace_all: false,
        }],
    )
    .unwrap();
    assert_eq!(fuzzy.updated, "let a = 9;\nlet b = 2;\n");

    // Overlapping edits rejected
    let err = apply_edits_to_original_content(
        "abcdef",
        &[
            EditOp {
                old_text: "abcd".into(),
                new_text: "x".into(),
                replace_all: false,
            },
            EditOp {
                old_text: "cdef".into(),
                new_text: "y".into(),
                replace_all: false,
            },
        ],
    )
    .unwrap_err();
    assert!(err.contains("overlap"));
}

#[test]
fn agent_skills_spec_fields_mismatch_warning_and_clean_paths() {
    let tmp = TempDir::new("spec-fields");
    let skill_dir = tmp.path.join("pdf-tools");
    let mismatch_dir = tmp.path.join("wrong-folder");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::create_dir_all(&mismatch_dir).unwrap();

    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: pdf-tools\ndescription: Process PDFs\nlicense: MIT\ncompatibility: Requires poppler\nallowed-tools: read grep\nmetadata:\n  author: team-a\n  version: \"1.2\"\n---\nUse pdftotext.",
    )
    .unwrap();
    fs::write(
        mismatch_dir.join("SKILL.md"),
        "---\nname: mismatched-name\ndescription: Should warn about parent folder\n---\nBody",
    )
    .unwrap();

    let res = load_skills(
        &tmp.path,
        Some(&tmp.path),
        &[skill_dir, mismatch_dir],
        false,
    );
    assert_eq!(res.skills.len(), 2);
    let pdf = res.skills.iter().find(|s| s.name == "pdf-tools").unwrap();
    assert_eq!(pdf.license.as_deref(), Some("MIT"));
    assert_eq!(pdf.compatibility.as_deref(), Some("Requires poppler"));
    assert_eq!(pdf.allowed_tools, vec!["read", "grep"]);
    assert_eq!(
        pdf.metadata.get("author").map(String::as_str),
        Some("team-a")
    );
    assert_eq!(pdf.metadata.get("version").map(String::as_str), Some("1.2"));
    assert!(!pdf.file_path.to_string_lossy().starts_with(r"\\?\"));

    assert!(
        res.diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::Warning
                && d.message.contains("does not match parent directory"))
    );
}

#[test]
fn skill_folder_precedence_ancestor_git_stop_and_discovery_modes() {
    let tmp = TempDir::new("agent-skill-folders");
    let outside = tmp.path.join("outside");
    let repo = outside.join("repo");
    let app = repo.join("packages").join("app");
    let agent_dir = tmp.path.join("agent-home");

    fs::create_dir_all(outside.join(".agents").join("skills").join("outside-skill")).unwrap();
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(repo.join(".agents").join("skills").join("shared-skill")).unwrap();
    fs::create_dir_all(repo.join(".agents").join("skills").join("nested")).unwrap();
    fs::create_dir_all(app.join(".agents").join("skills").join("app-skill")).unwrap();
    fs::create_dir_all(app.join(".agent").join("skills").join("shared-skill")).unwrap();
    fs::create_dir_all(agent_dir.join("skills").join("shared-skill")).unwrap();

    // Above .git root: must NOT be walked into
    fs::write(
        outside
            .join(".agents")
            .join("skills")
            .join("outside-skill")
            .join("SKILL.md"),
        "---\nname: outside-skill\ndescription: Above git root\n---\nOutside",
    )
    .unwrap();

    // .agents/skills root loose .md must NOT load in Agents discovery mode
    fs::write(
        repo.join(".agents").join("skills").join("loose-root.md"),
        "---\nname: loose-root\ndescription: Loose root markdown\n---\nShould not load",
    )
    .unwrap();
    // Nested .md under .agents/skills/<dir> DOES load in Agents mode when description exists
    fs::write(
        repo.join(".agents")
            .join("skills")
            .join("nested")
            .join("sub-note.md"),
        "---\nname: sub-note\ndescription: Nested agents note\n---\nSub note",
    )
    .unwrap();

    // Colliding skill defined at 3 levels: app/.agent/skills > repo/.agents/skills > agent_dir/skills
    fs::write(
        repo.join(".agents")
            .join("skills")
            .join("shared-skill")
            .join("SKILL.md"),
        "---\nname: shared-skill\ndescription: Repo agents copy\n---\nRepo copy",
    )
    .unwrap();
    fs::write(
        app.join(".agent")
            .join("skills")
            .join("shared-skill")
            .join("SKILL.md"),
        "---\nname: shared-skill\ndescription: App workspace copy\n---\nApp workspace copy",
    )
    .unwrap();
    fs::write(
        agent_dir
            .join("skills")
            .join("shared-skill")
            .join("SKILL.md"),
        "---\nname: shared-skill\ndescription: User copy\n---\nUser copy",
    )
    .unwrap();
    // Root .md in agent_dir/skills (root markdown mode) DOES load
    fs::write(
        agent_dir.join("skills").join("user-only.md"),
        "---\nname: user-only\ndescription: User root markdown\n---\nUser root",
    )
    .unwrap();
    fs::write(
        app.join(".agents")
            .join("skills")
            .join("app-skill")
            .join("SKILL.md"),
        "---\nname: app-skill\ndescription: App agents skill\n---\nApp skill",
    )
    .unwrap();

    let res = load_skills(&app, Some(&agent_dir), &[], true);
    let names: Vec<&str> = res.skills.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"shared-skill"));
    assert!(names.contains(&"app-skill"));
    assert!(names.contains(&"sub-note"));
    assert!(names.contains(&"user-only"));
    assert!(!names.contains(&"loose-root"));
    assert!(!names.contains(&"outside-skill"));

    let winner = res
        .skills
        .iter()
        .find(|s| s.name == "shared-skill")
        .unwrap();
    assert_eq!(winner.source, "project");
    assert_eq!(winner.description, "App workspace copy");

    let shared_collisions = res
        .diagnostics
        .iter()
        .filter(|d| d.kind == DiagnosticKind::Collision && d.message.contains("shared-skill"))
        .count();
    assert_eq!(shared_collisions, 2);

    let user_skill = res.skills.iter().find(|s| s.name == "user-only").unwrap();
    assert_eq!(user_skill.source, "agent");
}

#[test]
fn custom_agents_discovery_precedence_and_system_prompt() {
    let tmp = TempDir::new("custom-agents");
    let repo = tmp.path.join("repo");
    let app = repo.join("app");
    let agent_dir = tmp.path.join("agent-home");

    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(repo.join(".agents").join("agents")).unwrap();
    fs::create_dir_all(app.join(".agent").join("agents")).unwrap();
    fs::create_dir_all(agent_dir.join("agents")).unwrap();

    fs::write(
        repo.join(".agents").join("agents").join("reviewer.md"),
        "---\nname: reviewer\ndescription: Repo reviewer\n---\nRepo instructions",
    )
    .unwrap();
    fs::write(
        app.join(".agent").join("agents").join("reviewer.md"),
        "---\nname: reviewer\ndescription: App overrides repo\ntools: read grep\nread-only: true\n---\nApp instructions",
    )
    .unwrap();
    fs::write(
        agent_dir.join("agents").join("helper.md"),
        "---\ndescription: Global user helper\n---\nHelp",
    )
    .unwrap();

    let agents = load_custom_agents(&app, Some(&agent_dir), &[], true);
    assert_eq!(agents.len(), 2);
    let rev = agents.iter().find(|a| a.name == "reviewer").unwrap();
    assert_eq!(rev.description, "App overrides repo");
    assert_eq!(rev.tools, vec!["read", "grep"]);
    assert!(rev.read_only);

    let helper = agents.iter().find(|a| a.name == "helper").unwrap();
    assert_eq!(helper.source, "user");

    let rendered = build_system_prompt(&BuildSystemPromptOptions {
        cwd: app,
        custom_agents: agents,
        mcp_instructions: vec![("srv".into(), "Use srv carefully.".into())],
        ..Default::default()
    })
    .unwrap();
    assert!(rendered.contains("<custom_agents>"));
    assert!(rendered.contains("App overrides repo"));
    assert!(rendered.contains("<mcp_instructions>"));
    assert!(rendered.contains("Use srv carefully."));
}

#[test]
fn agent_tool_aliases_normalize() {
    let cases: [(&str, Option<&str>); 8] = [
        ("Read", Some("read")),
        ("Glob", Some("find")),
        ("TodoWrite", Some("update_plan")),
        ("WebFetch", Some("web_fetch")),
        ("mcp__srv__tool", Some("mcp__srv__tool")),
        ("GREP", Some("grep")),
        ("MultiEdit", Some("edit")),
        ("  LS ", Some("ls")),
    ];
    for (input, want) in cases {
        assert_eq!(
            normalize_agent_tool(input).as_deref(),
            want,
            "normalize_agent_tool({input:?})"
        );
    }
}

#[test]
fn invalid_agent_file_reports_diagnostic() {
    let tmp = TempDir::new("agent-diag");
    let agents_dir = tmp.path.join("agents");
    fs::create_dir_all(&agents_dir).unwrap();
    fs::write(
        agents_dir.join("broken.md"),
        "---\nnot a key value line\n---\nBody",
    )
    .unwrap();
    fs::write(
        agents_dir.join("good.md"),
        "---\ndescription: Good one\n---\nHelp",
    )
    .unwrap();

    let (agents, diags) = load_custom_agents_with_diagnostics(
        &tmp.path,
        None,
        std::slice::from_ref(&agents_dir),
        false,
    );
    assert_eq!(agents.len(), 1, "valid sibling still loads");
    assert_eq!(agents[0].name, "good");
    assert_eq!(diags.len(), 1, "diagnostics: {diags:?}");
    assert!(diags[0].starts_with("agent "), "diagnostic: {}", diags[0]);
    assert!(diags[0].contains("broken.md"), "diagnostic: {}", diags[0]);
}

#[test]
fn project_trust_gates_untrusted_project_resources_and_persists_decisions() {
    let tmp = TempDir::new("project-trust");
    let proj = tmp.path.join("untrusted-repo");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(proj.join(".agent").join("skills").join("local-sk")).unwrap();
    fs::create_dir_all(proj.join(".agent").join("prompts")).unwrap();
    fs::create_dir_all(proj.join(".agents").join("agents")).unwrap();
    fs::create_dir_all(agent_dir.join("skills").join("global-sk")).unwrap();

    fs::write(
        proj.join(".agent")
            .join("skills")
            .join("local-sk")
            .join("SKILL.md"),
        "---\nname: local-sk\ndescription: Project skill\n---\nLocal body",
    )
    .unwrap();
    fs::write(
        proj.join(".agent").join("prompts").join("local-p.md"),
        "Project prompt",
    )
    .unwrap();
    fs::write(
        proj.join(".agents").join("agents").join("local-ag.md"),
        "---\nname: local-ag\ndescription: Local agent\n---\nHi",
    )
    .unwrap();
    fs::write(
        agent_dir.join("skills").join("global-sk").join("SKILL.md"),
        "---\nname: global-sk\ndescription: User skill\n---\nGlobal body",
    )
    .unwrap();

    assert!(has_trust_requiring_project_resources(&proj));
    // Under Ask policy in headless mode, untrusted project skips project resources but keeps global user skills
    let (dec, _) = resolve_project_trust(&proj, Some(&agent_dir), None, DefaultProjectTrust::Ask);
    assert!(!dec.trusted);
    assert_eq!(dec.source, "default-ask-headless");

    let h_untrusted = Harness::new(HarnessConfig {
        cwd: proj.clone(),
        agent_dir: Some(agent_dir.clone()),
        default_project_trust: DefaultProjectTrust::Ask,
        ..Default::default()
    })
    .unwrap();
    assert!(!h_untrusted.project_trust().trusted);
    assert!(h_untrusted.skills().iter().any(|s| s.name == "global-sk"));
    assert!(!h_untrusted.skills().iter().any(|s| s.name == "local-sk"));
    assert!(h_untrusted.custom_agents().is_empty());

    // Persist approval into trust.json and re-open
    let store = ProjectTrustStore::default_store(Some(&agent_dir)).unwrap();
    store.set(&proj, Some(true)).unwrap();
    let h_trusted = Harness::new(HarnessConfig {
        cwd: proj,
        agent_dir: Some(agent_dir),
        default_project_trust: DefaultProjectTrust::Ask,
        ..Default::default()
    })
    .unwrap();
    assert!(h_trusted.project_trust().trusted);
    assert_eq!(h_trusted.project_trust().source, "trust-store");
    assert!(h_trusted.skills().iter().any(|s| s.name == "local-sk"));
    assert_eq!(h_trusted.custom_agents().len(), 1);
}

#[test]
fn cache_stats_detects_misses_resets_on_compaction_and_computes_hit_rate() {
    let make_assistant = |model: &str, ts: u64, input: u64, cr: u64, cw: u64| {
        let mut meta = Fields::new();
        meta.insert("provider".into(), json!("anthropic"));
        meta.insert("model".into(), json!(model));
        meta.insert("timestamp".into(), json!(ts));
        meta.insert(
            "usage".into(),
            json!({
                "input": input,
                "output": 50,
                "cacheRead": cr,
                "cacheWrite": cw,
                "totalTokens": input + 50 + cr + cw,
                "cost": {
                    "input": (input as f64) * 3.0 / 1_000_000.0,
                    "output": 0.0,
                    "cacheRead": (cr as f64) * 0.3 / 1_000_000.0,
                    "cacheWrite": (cw as f64) * 3.75 / 1_000_000.0,
                    "total": 0.0
                }
            }),
        );
        Message::Assistant {
            content: vec![Block::Text {
                text: "ok".into(),
                metadata: Fields::new(),
            }],
            stop_reason: StopReason::Stop,
            metadata: meta,
        }
    };

    let msgs = vec![
        make_assistant("claude-a", 1_000, 100, 0, 4000), // turn 1: prompt=4100, write=4000
        make_assistant("claude-a", 10_000, 200, 4000, 0), // turn 2: full cache hit (4000 >= prev 4100 within noise)
        make_assistant("claude-b", 400_000, 4100, 0, 0), // turn 3: model change + TTL miss -> missed ~4100
        make_assistant("claude-b", 410_000, 300, 3800, 0), // after compaction index 3 won't count against turn 3; here tested at idx 3 before assistant? Wait below:
    ];
    let stats = compute_cache_stats(&msgs, &BTreeSet::new(), 0.3);
    assert_eq!(stats.totals.miss_count, 1);
    assert_eq!(stats.totals.missed_tokens, 4100);
    assert!(stats.totals.missed_cost > 0.0);
    assert!(stats.last_miss.as_ref().unwrap().model_changed);
    assert_eq!(stats.total_cache_read, 7800);
    assert!(stats.cache_hit_rate > 40.0);

    // Compaction at index 2 resets prev so turn 3 isn't counted as a miss
    let stats_after_compact = compute_cache_stats(&msgs, &BTreeSet::from([2]), 0.3);
    assert_eq!(stats_after_compact.totals.miss_count, 0);
}

#[test]
fn frontmatter_flow_list() {
    let parsed =
        parse_frontmatter("---\ntools: [read, \"a, b\", 'c, d', grep]\nname: x\n---\nBody")
            .unwrap();
    assert_eq!(
        parsed.fields["tools"],
        json!(["read", "a, b", "c, d", "grep"])
    );
    assert_eq!(parsed.fields["name"], "x");

    let empty = parse_frontmatter("---\ntools: []\n---\nBody").unwrap();
    assert_eq!(empty.fields["tools"], json!([]));
}

#[test]
fn frontmatter_unindented_list() {
    let parsed = parse_frontmatter("---\ntools:\n- read\n- grep\nname: x\n---\nBody").unwrap();
    assert_eq!(parsed.fields["tools"], json!(["read", "grep"]));
    assert_eq!(parsed.fields["name"], "x");
}

#[test]
fn frontmatter_multiline_plain_value() {
    let parsed =
        parse_frontmatter("---\ndescription: first\n  second\nname: x\n---\nBody").unwrap();
    assert_eq!(parsed.fields["description"], "first second");
    assert_eq!(parsed.fields["name"], "x");

    // A URL or prose colon continues the value; an indented `key: v` line does not.
    let parsed = parse_frontmatter(
        "---\ndescription: see\n  http://x.test/a e.g.: this\n  stray: v\ntitle: [beta] a [b]\n---\nBody",
    )
    .unwrap();
    assert_eq!(
        parsed.fields["description"],
        "see http://x.test/a e.g.: this"
    );
    assert_eq!(parsed.fields["title"], "[beta] a [b]");
}

#[test]
fn frontmatter_nested_map_and_block_scalar_unchanged() {
    let parsed = parse_frontmatter(
        "---\nmeta:\n  owner: ann\n  team: core\nnote: |\n  line1\n  line2\nname: x\n---\nBody",
    )
    .unwrap();
    assert_eq!(
        parsed.fields["meta"],
        json!({"owner": "ann", "team": "core"})
    );
    assert_eq!(parsed.fields["note"], "line1\nline2");
    assert_eq!(parsed.fields["name"], "x");
}

fn write_budget_skill(root: &std::path::Path, name: &str, description: &str) {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\nBody of {name}."),
    )
    .unwrap();
}

#[test]
fn skills_prompt_respects_description_budget() {
    let tmp = TempDir::new("budget");
    let cwd = tmp.path.join("proj");
    let skills_root = cwd.join(".agent").join("skills");
    let long = "x".repeat(1000);
    for i in 0..12 {
        write_budget_skill(&skills_root, &format!("skill-{i:02}"), &long);
    }
    let loaded = load_skills(&cwd, Some(&tmp.path.join("agent")), &[], true);
    assert_eq!(loaded.skills.len(), 12);

    let xml = format_skills_for_prompt(&loaded.skills, SkillReadTool::Read);
    assert_eq!(xml.matches("<description>").count(), 8, "{xml}");
    assert_eq!(xml.matches("<location>").count(), 12);
    assert_eq!(xml.matches("<name>").count(), 12);
    assert_eq!(skills_over_budget(&loaded.skills), 4);
}

#[test]
fn skills_prompt_small_set_unchanged_and_no_budget_diagnostic() {
    let tmp = TempDir::new("budget-small");
    let cwd = tmp.path.join("proj");
    let skills_root = cwd.join(".agent").join("skills");
    write_budget_skill(&skills_root, "alpha", "Short alpha skill");
    write_budget_skill(&skills_root, "beta", "Short beta skill");
    let loaded = load_skills(&cwd, Some(&tmp.path.join("agent")), &[], true);
    assert_eq!(loaded.skills.len(), 2);

    let xml = format_skills_for_prompt(&loaded.skills, SkillReadTool::Read);
    assert_eq!(xml.matches("<description>").count(), 2);
    assert!(xml.contains("<description>Short alpha skill</description>"));
    assert!(xml.contains("<description>Short beta skill</description>"));
    assert_eq!(skills_over_budget(&loaded.skills), 0);
}

#[test]
fn skills_description_budget_diagnostic_recorded_by_harness() {
    let tmp = TempDir::new("budget-harness");
    let cwd = tmp.path.join("proj");
    let skills_root = cwd.join(".agent").join("skills");
    let long = "y".repeat(1000);
    for i in 0..12 {
        write_budget_skill(&skills_root, &format!("skill-{i:02}"), &long);
    }
    let harness = Harness::new(HarnessConfig {
        cwd: cwd.clone(),
        agent_dir: Some(tmp.path.join("agent-home")),
        ..Default::default()
    })
    .unwrap();
    let inspection = harness.inspect();
    let budget_diags: Vec<_> = inspection
        .diagnostics
        .iter()
        .filter(|d| d.message.contains("descriptions omitted"))
        .collect();
    assert_eq!(budget_diags.len(), 1, "{:?}", inspection.diagnostics);
    assert_eq!(budget_diags[0].kind, DiagnosticKind::Warning);
    assert_eq!(
        budget_diags[0].message,
        "skills: 4 descriptions omitted (budget 8000 chars)"
    );
}

fn write_dot_claude_skill(root: &std::path::Path, name: &str, body: &str) {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {name} description\n---\n{body}"),
    )
    .unwrap();
}

#[test]
fn skills_discovered_under_dot_claude() {
    let tmp = TempDir::new("claude-skills");
    let repo = tmp.path.join("repo");
    let app = repo.join("app");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(repo.join(".git")).unwrap();
    write_dot_claude_skill(
        &repo.join(".claude").join("skills"),
        "review-x",
        "Repo body",
    );

    let loaded = load_skills(&app, Some(&agent_dir), &[], true);
    let skill = loaded
        .skills
        .iter()
        .find(|s| s.name == "review-x")
        .expect("ancestor .claude/skills skill is discovered");
    assert_eq!(skill.source, "project");
    assert!(skill.file_path.to_string_lossy().contains(".claude"));
}

#[test]
fn agents_discovered_under_dot_claude() {
    let tmp = TempDir::new("claude-agents");
    let repo = tmp.path.join("repo");
    let app = repo.join("app");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(app.join(".claude").join("agents")).unwrap();
    fs::write(
        app.join(".claude").join("agents").join("helper.md"),
        "---\ndescription: Claude helper\n---\nHelp",
    )
    .unwrap();

    let agents = load_custom_agents(&app, Some(&agent_dir), &[], true);
    let helper = agents
        .iter()
        .find(|a| a.name == "helper")
        .expect("cwd .claude/agents agent is discovered");
    assert_eq!(helper.source, "project");
    assert_eq!(helper.description, "Claude helper");
}

#[test]
fn commands_discovered_under_dot_claude_as_templates() {
    let tmp = TempDir::new("claude-commands");
    let app = tmp.path.join("app");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(app.join(".claude").join("commands")).unwrap();
    fs::write(
        app.join(".claude").join("commands").join("review.md"),
        "---\ndescription: Review\n---\nReview $1 now",
    )
    .unwrap();

    let templates = load_prompt_templates(&app, Some(&agent_dir), &[], true);
    let expanded = expand_prompt_template("/review x", &templates)
        .expect("/review expands from .claude/commands");
    assert!(expanded.contains("Review x now"), "expanded: {expanded}");
}

#[test]
fn shadowed_prompt_template_is_reported() {
    use rust_lightweight_agent::agent::prompt::load_prompt_templates_with_diagnostics;
    let tmp = TempDir::new("prompt-shadow");
    let app = tmp.path.join("app");
    for dir in [".agent/prompts", ".claude/commands"] {
        fs::create_dir_all(app.join(dir)).unwrap();
        fs::write(app.join(dir).join("review.md"), format!("from {dir}")).unwrap();
    }
    let (templates, diags) =
        load_prompt_templates_with_diagnostics(&app, Some(&tmp.path.join("agent-home")), &[], true);
    let review = templates.iter().find(|t| t.name == "review").unwrap();
    assert!(review.file_path.to_string_lossy().contains(".agent"));
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(diags[0].starts_with("prompt "), "{diags:?}");
    assert!(
        diags[0].contains(".claude/commands/review.md: shadowed by "),
        "{diags:?}"
    );
    assert!(diags[0].ends_with(".agent/prompts/review.md"), "{diags:?}");
}

#[test]
fn dot_agent_wins_over_dot_claude_on_clash() {
    let tmp = TempDir::new("claude-clash");
    let repo = tmp.path.join("repo");
    let app = repo.join("app");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(repo.join(".git")).unwrap();

    write_dot_claude_skill(
        &app.join(".agent").join("skills"),
        "dup",
        "AGENT SKILL BODY",
    );
    write_dot_claude_skill(
        &app.join(".claude").join("skills"),
        "dup",
        "CLAUDE SKILL BODY",
    );
    let loaded = load_skills(&app, Some(&agent_dir), &[], true);
    let dup: Vec<_> = loaded.skills.iter().filter(|s| s.name == "dup").collect();
    assert_eq!(dup.len(), 1);
    assert!(dup[0].file_path.to_string_lossy().contains(".agent"));
    let body = fs::read_to_string(&dup[0].file_path).unwrap();
    assert!(body.contains("AGENT SKILL BODY"));
    assert!(
        loaded
            .diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::Collision
                && d.message.contains(".claude")
                && d.message.contains("dup")),
        "diagnostics: {:?}",
        loaded.diagnostics
    );

    fs::create_dir_all(app.join(".agent").join("agents")).unwrap();
    fs::create_dir_all(app.join(".claude").join("agents")).unwrap();
    fs::write(
        app.join(".agent").join("agents").join("rev.md"),
        "---\ndescription: Agent rev\n---\nAGENT INSTRUCTIONS",
    )
    .unwrap();
    fs::write(
        app.join(".claude").join("agents").join("rev.md"),
        "---\ndescription: Claude rev\n---\nCLAUDE INSTRUCTIONS",
    )
    .unwrap();
    let (agents, diags) = load_custom_agents_with_diagnostics(&app, Some(&agent_dir), &[], true);
    let rev: Vec<_> = agents.iter().filter(|a| a.name == "rev").collect();
    assert_eq!(rev.len(), 1);
    assert_eq!(rev[0].instructions, "AGENT INSTRUCTIONS");
    assert!(
        diags
            .iter()
            .any(|d| d.starts_with("agent ") && d.contains(".claude") && d.contains("shadowed")),
        "diagnostics: {diags:?}"
    );
}

#[test]
fn dot_claude_resources_skipped_when_untrusted() {
    let tmp = TempDir::new("claude-trust");
    let proj = tmp.path.join("repo");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(proj.join(".git")).unwrap();
    write_dot_claude_skill(&proj.join(".claude").join("skills"), "cl-sk", "Body");
    fs::create_dir_all(proj.join(".claude").join("agents")).unwrap();
    fs::write(
        proj.join(".claude").join("agents").join("cl-ag.md"),
        "---\ndescription: Claude agent\n---\nHi",
    )
    .unwrap();
    fs::create_dir_all(proj.join(".claude").join("commands")).unwrap();
    fs::write(
        proj.join(".claude").join("commands").join("cl-cmd.md"),
        "---\ndescription: Claude command\n---\nCmd body",
    )
    .unwrap();

    // A workspace with only .claude/ resources still counts as having project resources.
    assert!(has_trust_requiring_project_resources(&proj));
    let (dec, _) = resolve_project_trust(&proj, Some(&agent_dir), None, DefaultProjectTrust::Ask);
    assert!(!dec.trusted);
    assert!(dec.has_project_resources);

    let untrusted = Harness::new(HarnessConfig {
        cwd: proj.clone(),
        agent_dir: Some(agent_dir.clone()),
        default_project_trust: DefaultProjectTrust::Ask,
        ..Default::default()
    })
    .unwrap();
    assert!(!untrusted.project_trust().trusted);
    assert!(!untrusted.skills().iter().any(|s| s.name == "cl-sk"));
    assert!(untrusted.custom_agents().is_empty());
    assert!(
        !untrusted
            .inspect()
            .prompt_templates
            .iter()
            .any(|t| t.name == "cl-cmd")
    );

    let trusted = Harness::new(HarnessConfig {
        cwd: proj,
        agent_dir: Some(agent_dir),
        trust_override: Some(true),
        ..Default::default()
    })
    .unwrap();
    assert!(trusted.skills().iter().any(|s| s.name == "cl-sk"));
    assert_eq!(trusted.custom_agents().len(), 1);
    assert!(
        trusted
            .inspect()
            .prompt_templates
            .iter()
            .any(|t| t.name == "cl-cmd")
    );
}

#[test]
fn untrusted_workspace_drops_project_instructions_but_keeps_agent_dir() {
    let tmp = TempDir::new("instr-trust");
    let proj = tmp.path.join("repo");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&proj).unwrap();
    fs::create_dir_all(&agent_dir).unwrap();
    fs::write(proj.join("AGENTS.md"), "Project rule").unwrap();
    fs::write(agent_dir.join("AGENTS.md"), "User rule").unwrap();

    assert!(has_trust_requiring_project_resources(&proj));
    let gated = rust_lightweight_agent::agent::trust::collect_trust_gated_project_resources(&proj);
    assert!(gated.iter().any(|p| p.ends_with("AGENTS.md")), "{gated:?}");

    let h = Harness::new(HarnessConfig {
        cwd: proj.clone(),
        agent_dir: Some(agent_dir.clone()),
        default_project_trust: DefaultProjectTrust::Ask,
        ..Default::default()
    })
    .unwrap();
    assert!(!h.project_trust().trusted);
    let got: Vec<&str> = h
        .instructions()
        .iter()
        .map(|f| f.content.as_str())
        .collect();
    assert_eq!(got, vec!["User rule"]);
}

fn git_available() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn untrusted_workspace_prompt_has_date_and_branch_but_no_git_status() {
    let tmp = TempDir::new("env-untrusted");
    let proj = tmp.path.join("repo");
    fs::create_dir_all(proj.join(".git")).unwrap();
    fs::write(
        proj.join(".git").join("HEAD"),
        "ref: refs/heads/feature/a\n",
    )
    .unwrap();
    fs::create_dir_all(proj.join(".agent").join("prompts")).unwrap();
    fs::write(proj.join(".agent").join("prompts").join("p.md"), "x").unwrap();
    let h = Harness::new(HarnessConfig {
        cwd: proj,
        agent_dir: Some(tmp.path.join("agent-home")),
        default_project_trust: DefaultProjectTrust::Ask,
        ..Default::default()
    })
    .unwrap();
    assert!(!h.project_trust().trusted);
    let p = h.system_prompt();
    assert!(p.contains("Date: "), "{p}");
    assert!(p.contains("Git branch: feature/a"), "{p}");
    assert!(!p.contains("Git status:"), "{p}");
}

#[test]
fn trusted_git_repo_prompt_has_git_status() {
    if !git_available() {
        return;
    }
    let tmp = TempDir::new("env-trusted");
    let init = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&tmp.path)
        .status()
        .unwrap();
    assert!(init.success());
    fs::write(tmp.path.join("new.txt"), "hi").unwrap();
    // Trusted only by default: git must not run (repo config can start programs).
    let h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(tmp.path.join("agent-home")),
        default_project_trust: DefaultProjectTrust::Always,
        ..Default::default()
    })
    .unwrap();
    assert!(h.project_trust().trusted);
    assert!(!h.system_prompt().contains("Git status:"));
    let h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(tmp.path.join("agent-home")),
        trust_override: Some(true),
        ..Default::default()
    })
    .unwrap();
    let p = h.system_prompt();
    assert!(p.contains("Git status:\n## "), "{p}");
    assert!(p.contains("?? new.txt"), "{p}");
}

#[test]
fn skill_allowed_tools_parsing_table() {
    use rust_lightweight_agent::agent::interactions::CommandRule;
    use rust_lightweight_agent::agent::skills::{Skill, skill_grants};
    let tmp = TempDir::new("grants");
    let dir = tmp.path.join("g");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        "---\nname: g\ndescription: d\nmodel: some-model\nallowed-tools: Read Glob mcp__srv__tool Bash Bash(git status:*), bash(npm run x:*) Edit(src/**) Nope PowerShell(*) Bash() Bash(curl x | sh)\n---\nBody",
    )
    .unwrap();
    let res = load_skills(&tmp.path, Some(&tmp.path), &[dir], false);
    let skill: &Skill = res.skills.iter().find(|s| s.name == "g").unwrap();
    assert_eq!(skill.model.as_deref(), Some("some-model"));
    let (grants, diags) = skill_grants(skill);
    assert_eq!(
        grants.tools.iter().map(String::as_str).collect::<Vec<_>>(),
        vec!["find", "mcp__srv__tool", "read"]
    );
    assert_eq!(
        grants.commands,
        vec![
            ("bash".into(), CommandRule::Prefix("git status".into())),
            ("bash".into(), CommandRule::Exact("npm run x".into())),
        ]
    );
    let has = |frag: &str| diags.iter().any(|d| d.contains(frag));
    assert!(has("skill g: allowed-tools entry Bash ignored ("));
    assert!(has("skill g: allowed-tools entry Edit(src/**) ignored ("));
    assert!(has(
        "skill g: allowed-tools entry Nope ignored (unknown tool)"
    ));
    assert!(has("skill g: allowed-tools entry PowerShell(*) ignored ("));
    assert!(has("skill g: allowed-tools entry Bash() ignored ("));
    assert!(has(
        "skill g: allowed-tools entry Bash(curl x | sh) ignored (shell metacharacters)"
    ));
    assert_eq!(diags.len(), 6);
}

#[test]
fn codex_project_skills_are_discovered_after_claude() {
    let tmp = TempDir::new("codex-compat");
    let project = tmp.path.join("repo");
    let agent = tmp.path.join("agent");
    write_dot_claude_skill(&project.join(".codex/skills"), "docx", "codex body");
    write_dot_claude_skill(&project.join(".codex/skills"), "xlsx", "codex spreadsheet");
    write_dot_claude_skill(&project.join(".claude/skills"), "docx", "claude body");
    let loaded = load_skills(&project, Some(&agent), &[], true);
    assert!(
        loaded
            .skills
            .iter()
            .any(|s| s.name == "xlsx" && s.source == "project")
    );
    assert!(
        loaded
            .skills
            .iter()
            .any(|s| s.name == "docx" && s.base_dir.starts_with(project.join(".claude")))
    );
}
