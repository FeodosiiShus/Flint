#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2182 lines")
)]
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::thread::kiro::fixtures;

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn words(text: &str) -> Vec<String> {
    split_arguments(text)
}

fn output(success: bool, stdout: &str, stderr: &str) -> CliOutput {
    CliOutput {
        success,
        stdout: stdout.into(),
        stderr: stderr.into(),
    }
}

fn session(id: &str, title: &str, parent: Option<&str>, created_at: &str) -> KiroSession {
    KiroSession {
        id: id.to_string().into(),
        title: title.to_string().into(),
        parent: parent.map(|parent| parent.to_string().into()),
        created_at: Some(created_at.to_string().into()),
        updated_at: None,
    }
}

/// root ── a ── a1
///      └─ b
fn family() -> Vec<KiroSession> {
    vec![
        session("root", "Main work", None, "2026-01-01T00:00:00Z"),
        session("a", "alpha", Some("root"), "2026-01-01T00:01:00Z"),
        session("a1", "Alpha Deeper", Some("a"), "2026-01-01T00:02:00Z"),
        session("b", "beta", Some("root"), "2026-01-01T00:03:00Z"),
        session("other", "Unrelated", None, "2026-01-01T00:04:00Z"),
    ]
}

#[test]
fn arguments_split_on_spaces_and_keep_quotes_together() {
    assert_eq!(words(""), Vec::<String>::new());
    assert_eq!(words("   "), Vec::<String>::new());
    assert_eq!(words("a  b\tc"), ["a", "b", "c"]);
    assert_eq!(
        words("save \"my chat.zip\" --force"),
        ["save", "my chat.zip", "--force"]
    );
    assert_eq!(words("'it''s'"), ["its"]);
    assert_eq!(words("\"\""), [""], "an empty quoted word is still a word");
    assert_eq!(words("\"unterminated rest"), ["unterminated rest"]);
    assert_eq!(words("ünï cødé 日本"), ["ünï", "cødé", "日本"]);
    assert_eq!(words("a\"b c\"d"), ["ab cd"]);
}

#[test]
fn typed_paths_resolve_against_the_folder_and_home() {
    let base = Path::new("/code/app");
    let home = Path::new("/home/dev");
    assert_eq!(
        resolve_path("out.zip", base, home),
        Path::new("/code/app/out.zip")
    );
    assert_eq!(
        resolve_path("../x", base, home),
        Path::new("/code/app/../x")
    );
    assert_eq!(resolve_path("/tmp/x", base, home), Path::new("/tmp/x"));
    assert_eq!(resolve_path("~", base, home), Path::new("/home/dev"));
    assert_eq!(
        resolve_path("~/s.zip", base, home),
        Path::new("/home/dev/s.zip")
    );
    assert_eq!(
        resolve_path("~other/s", base, home),
        Path::new("/code/app/~other/s"),
        "only the user's own home is expanded"
    );
    assert_eq!(resolve_path("", base, home), Path::new("/code/app"));
}

#[test]
fn chat_subcommands_read_kiro_clis_json_answers() {
    let exported = output(
        true,
        r#"{"kind":"exportSession","data":{"path":"/code/app/saved.zip"}}"#,
        "",
    );
    assert_eq!(
        chat_subcommand_data(&exported, "exportSession").unwrap(),
        json!({"path": "/code/app/saved.zip"})
    );
    let noisy = output(
        true,
        "warming up\n{\"kind\":\"ensureSession\",\"data\":{\"sessionId\":\"cli_1\"}}\n\n",
        "",
    );
    assert_eq!(
        chat_subcommand_data(&noisy, "ensureSession").unwrap()["sessionId"],
        "cli_1"
    );

    let failed = output(
        false,
        r#"{"kind":"error","data":{"message":"output path already exists: /code/app/saved.zip"}}"#,
        "",
    );
    assert_eq!(
        chat_subcommand_data(&failed, "exportSession")
            .unwrap_err()
            .to_string(),
        "output path already exists: /code/app/saved.zip"
    );
    let without_message = output(false, r#"{"kind":"error","data":{}}"#, "");
    assert_eq!(
        chat_subcommand_data(&without_message, "exportSession")
            .unwrap_err()
            .to_string(),
        "kiro-cli failed"
    );
    let other_kind = output(true, r#"{"kind":"importSession","data":{}}"#, "");
    assert_eq!(
        chat_subcommand_data(&other_kind, "exportSession")
            .unwrap_err()
            .to_string(),
        "Unexpected response kind from kiro-cli: importSession"
    );
    let not_json = output(
        false,
        "",
        "error: unrecognized subcommand 'export-session'\n",
    );
    assert_eq!(
        chat_subcommand_data(&not_json, "exportSession")
            .unwrap_err()
            .to_string(),
        "error: unrecognized subcommand 'export-session'"
    );
    let json_without_kind = output(true, r#"{"path":"x"}"#, "");
    assert_eq!(
        chat_subcommand_data(&json_without_kind, "exportSession")
            .unwrap_err()
            .to_string(),
        r#"{"path":"x"}"#
    );
    assert_eq!(
        chat_subcommand_data(&output(true, "", ""), "exportSession")
            .unwrap_err()
            .to_string(),
        "kiro-cli printed no answer"
    );
}

#[test]
fn plain_cli_output_is_its_text_or_its_first_error_line() {
    assert_eq!(
        plain_output(Ok(output(true, "  Installed figma \n", ""))).unwrap(),
        "Installed figma"
    );
    assert_eq!(plain_output(Ok(output(true, "", "noise"))).unwrap(), "");
    assert_eq!(
        plain_output(Ok(output(
            false,
            "partial",
            "\n  error: no such power: x\nmore"
        )))
        .unwrap_err()
        .to_string(),
        "error: no such power: x"
    );
    assert_eq!(
        plain_output(Ok(output(false, "", "")))
            .unwrap_err()
            .to_string(),
        "kiro-cli failed"
    );
    assert_eq!(
        plain_output(Err(anyhow!("spawning failed")))
            .unwrap_err()
            .to_string(),
        "spawning failed"
    );
}

#[test]
fn sessions_come_from_session_list_with_their_family() {
    let sessions = parse_sessions(&fixture(fixtures::NESTED_SESSIONS));
    let deeper = sessions
        .iter()
        .find(|session| session.title == "deeper")
        .unwrap();
    let ddb = sessions
        .iter()
        .find(|session| session.title == "ddb")
        .unwrap();
    assert_eq!(deeper.parent.as_ref(), Some(&ddb.id));
    let root = root_of(&sessions, &deeper.id).unwrap();
    assert_eq!(Some(&root.id), ddb.parent.as_ref());
    assert!(root.parent.is_none());
    assert_eq!(root.created_at.as_deref(), Some("2026-12-19T21:36:59.815Z"));

    assert!(parse_sessions(&json!({})).is_empty());
    assert!(parse_sessions(&json!({"sessions": "nope"})).is_empty());
    let untitled = parse_sessions(&json!({"sessions": [
        {"sessionId": "sess_0123456789"},
        {"title": "no id"},
        {"sessionId": 7},
    ]}));
    assert_eq!(untitled.len(), 1);
    assert_eq!(
        untitled[0].title, "sess_012",
        "an untitled session goes by its id"
    );
    assert!(untitled[0].parent.is_none());
}

#[test]
fn the_family_tree_is_drawn_from_the_root() {
    let sessions = family();
    assert_eq!(
        tangent_tree(&sessions, "a1"),
        [
            "root",
            "├─ alpha",
            "│  └─ Alpha Deeper [current]",
            "└─ beta"
        ]
    );
    assert_eq!(
        tangent_tree(&sessions, "root"),
        [
            "root [current]",
            "├─ alpha",
            "│  └─ Alpha Deeper",
            "└─ beta"
        ]
    );
    assert_eq!(tangent_tree(&sessions, "other"), ["root [current]"]);
    assert!(tangent_tree(&sessions, "missing").is_empty());
    assert!(tangent_tree(&[], "root").is_empty());
}

#[test]
fn tangents_are_found_by_name_within_the_family() {
    let sessions = family();
    assert_eq!(find_in_family(&sessions, "b", "ALPHA").unwrap().id, "a");
    assert_eq!(
        find_in_family(&sessions, "a", "alpha deeper").unwrap().id,
        "a1"
    );
    assert_eq!(find_in_family(&sessions, "a1", "root").unwrap().id, "root");
    assert!(
        find_in_family(&sessions, "a", "main work").is_none(),
        "the root goes by \"root\""
    );
    assert!(find_in_family(&sessions, "a", "unrelated").is_none());
    assert!(find_in_family(&sessions, "missing", "alpha").is_none());
    assert!(find_in_family(&sessions, "a", "").is_none());
}

#[test]
fn a_cycle_in_parents_does_not_hang() {
    let sessions = vec![
        session("x", "x", Some("y"), "2026-01-01T00:00:00Z"),
        session("y", "y", Some("x"), "2026-01-01T00:00:00Z"),
    ];
    assert!(root_of(&sessions, "x").is_none());
    assert!(tangent_tree(&sessions, "x").is_empty());
}

#[test]
fn new_tangents_are_numbered_after_the_taken_names() {
    let mut sessions = family();
    assert_eq!(next_tangent_name(&sessions, "root"), "tangent-1");
    sessions.push(session(
        "t1",
        "tangent-1",
        Some("root"),
        "2026-01-01T00:05:00Z",
    ));
    sessions.push(session(
        "t3",
        "Tangent-3",
        Some("a"),
        "2026-01-01T00:06:00Z",
    ));
    assert_eq!(next_tangent_name(&sessions, "root"), "tangent-2");
    sessions.push(session(
        "t2",
        "tangent-2",
        Some("root"),
        "2026-01-01T00:07:00Z",
    ));
    assert_eq!(next_tangent_name(&sessions, "root"), "tangent-4");
    assert_eq!(
        next_tangent_name(&sessions, "other"),
        "tangent-1",
        "another family's names are free"
    );
}

#[test]
fn quotes_are_one_line_and_cut_at_120_characters() {
    assert_eq!(quote("  look\n\tat   this  "), "look at this");
    assert_eq!(quote(""), "");
    let exact = "é".repeat(120);
    assert_eq!(quote(&exact), exact);
    let long = "日".repeat(121);
    assert_eq!(quote(&long), format!("{}…", "日".repeat(120)));
}

#[test]
fn the_merge_asks_for_a_summary_in_the_terminals_words() {
    assert_eq!(
        merge_summary_prompt(Some("fix the cache"), true),
        "This side conversation branched from a main conversation after the message: \"fix the cache\". Summarize ONLY what was explored after that branch point: state the key findings, decisions, and conclusions as a self-contained summary that can be merged into another conversation. Reply with the summary text only — no preamble, no tools."
    );
    assert!(
        merge_summary_prompt(None, true)
            .starts_with("Summarize what this side conversation explored: state the key findings")
    );
    assert!(
        merge_summary_prompt(None, false)
            .starts_with("Summarize what this conversation explored: state the key findings")
    );
    assert_eq!(source_label("ddb", true), "tangent \"ddb\"");
    assert_eq!(source_label("ignored", false), "the root session");
}

#[test]
fn spawn_takes_a_task_and_an_optional_name() {
    assert_eq!(spawn_arguments(""), (String::new(), None));
    assert_eq!(
        spawn_arguments("review the diff"),
        ("review the diff".into(), None)
    );
    assert_eq!(
        spawn_arguments("--name reviewer review \"the diff\""),
        ("review the diff".into(), Some("reviewer".into()))
    );
    assert_eq!(
        spawn_arguments("check --name a --name b"),
        ("check --name b".into(), Some("a".into())),
        "only the first name is the session's"
    );
    assert_eq!(
        spawn_arguments("trailing --name"),
        ("trailing --name".into(), None)
    );
    assert_eq!(
        spawn_arguments("--name solo"),
        (String::new(), Some("solo".into()))
    );
}

#[test]
fn workflow_inputs_are_flags_and_the_rest_is_the_prompt() {
    let inputs = workflow_inputs(&words("--brief look --report_path=r.md around the cache"));
    assert_eq!(
        Value::Object(inputs),
        json!({"brief": "look", "report_path": "r.md", "prompt": "around the cache"})
    );
    assert_eq!(
        Value::Object(workflow_inputs(&words("--dry --verbose"))),
        json!({"dry": "", "verbose": ""}),
        "a flag without a value is empty"
    );
    assert_eq!(
        Value::Object(workflow_inputs(&words("--prompt given extra words"))),
        json!({"prompt": "given"}),
        "an explicit prompt wins over the rest"
    );
    assert_eq!(
        Value::Object(workflow_inputs(&words("-- --1 text"))),
        json!({"prompt": "-- --1 text"}),
        "only flags that start with a letter are inputs"
    );
    assert!(workflow_inputs(&[]).is_empty());
    assert_eq!(
        Value::Object(workflow_inputs(&words("--goal \"ship ✓\""))),
        json!({"goal": "ship ✓"})
    );
}

#[test]
fn workflow_new_delegates_to_kiros_workflow_creator() {
    let prompt = workflow_new_prompt("a release checklist");
    assert!(
        prompt.starts_with(
            "Create a reusable workflow recipe for this goal: a release checklist\n\n"
        )
    );
    assert!(prompt.contains("Your FIRST action must be delegating to the `wf-workflow-creator`"));
    assert!(prompt.contains("`.kiro/workflows/<name>.workflow.json`"));
    assert!(prompt.ends_with("with `/workflow run <name>`."));
}

#[test]
fn workflow_runs_and_recipes_read_kiros_answers() {
    assert_eq!(
        workflow_runs(&fixture(fixtures::WORKFLOWS), false),
        ["investigate — running (0/1 steps) · wf_b5198a9c68af9fb7"]
    );
    assert!(workflow_runs(&fixture(fixtures::WORKFLOWS), true).is_empty());
    assert_eq!(
        workflow_runs(&fixture(fixtures::WORKFLOWS_ABORTED), true).len(),
        1
    );
    assert!(workflow_runs(&fixture(fixtures::WORKFLOWS_EMPTY), false).is_empty());
    assert!(workflow_runs(&json!({"runs": [{"name": "no id"}]}), false).is_empty());
    assert_eq!(
        workflow_runs(&json!({"runs": [{"workflowId": "wf_1"}]}), false),
        [" —  · wf_1"]
    );

    let recipes = fixture(fixtures::RECIPES)["recipes"]
        .as_array()
        .cloned()
        .unwrap();
    let lines = recipe_lines(&recipes);
    assert_eq!(lines.len(), 7);
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("investigate --brief … --report_path … — ")),
        "{lines:#?}"
    );
    assert_eq!(
        recipe_lines(&[
            json!({"name": "bad", "validationError": "no steps"}),
            json!({"name": "bare"})
        ]),
        ["bad — invalid: no steps", "bare"]
    );
    assert_eq!(
        find_recipe(&recipes, "investigate").unwrap()["source"],
        "bundled://investigate"
    );
    assert_eq!(
        find_recipe(&recipes, "bundled://goal").unwrap()["name"],
        "goal"
    );
    assert!(find_recipe(&recipes, "nope").is_none());
    assert!(find_recipe(&[], "goal").is_none());
}

#[test]
fn memories_read_kiros_answers() {
    assert_eq!(
        memory_lines(&fixture(fixtures::MEMORIES)),
        ["• tabs — Prefers tabs · 01a29040-de1e-7771-a5cb-846296b0cc09"]
    );
    assert!(memory_lines(&fixture(fixtures::MEMORIES_EMPTY)).is_empty());
    assert!(memory_lines(&json!({"memories": [{"id": "x"}]})).is_empty());
    assert_eq!(
        memory_lines(&json!({"memories": [{"content": "Use tabs", "summary": "Use tabs"}]})),
        ["• Use tabs"],
        "a summary that repeats the title is left out"
    );
    assert_eq!(
        memory_text(&fixture(fixtures::MEMORY_CREATED)),
        "tabs\nPrefers tabs\nUse tabs for indentation."
    );
    assert_eq!(memory_text(&json!({})), "Kiro returned no memory.");
    assert_eq!(memory_text(&json!({"memory": {}})), "The memory is empty.");

    assert_eq!(
        import_report(&fixture(fixtures::MEMORY_IMPORT_FAILED)),
        "Imported 0 of 1 lines (0 duplicates, 0 skipped, 1 failed)\nline 1: line is not valid JSON"
    );
    assert_eq!(
        import_report(&json!({})),
        "Imported 0 of 0 lines (0 duplicates, 0 skipped, 0 failed)"
    );
}

#[test]
fn permission_policies_and_fallbacks_read_kiros_answers() {
    assert!(!approves_for_me(&fixture(fixtures::PRESET_STORES)));
    assert!(approves_for_me(&json!({"stores": [
        {"scope": "user", "read": {"ok": true, "presets": []}},
        {"scope": "workspace", "read": {"ok": true, "presets": [{"id": "approve-for-me"}]}},
    ]})));
    assert!(!approves_for_me(
        &json!({"stores": [{"read": {"ok": false}}]})
    ));
    assert!(!approves_for_me(&json!(null)));

    let state = fixture(fixtures::CONFIGURATION_STATE);
    assert_eq!(
        model_fallback(&state, "krn:::setting/modelFallback/auto"),
        None
    );
    assert_eq!(
        model_fallback(&state, "krn:::setting/knowledge"),
        None,
        "a setting that is no list names no fallback"
    );
    let with_fallback = json!({"settings": [
        {"krn": "krn:::setting/modelFallback/auto", "value": ["claude-sonnet-4.5", "other"]},
        {"krn": "krn:::setting/modelFallback/empty", "value": []},
    ]});
    assert_eq!(
        model_fallback(&with_fallback, "krn:::setting/modelFallback/auto").as_deref(),
        Some("claude-sonnet-4.5")
    );
    assert_eq!(
        model_fallback(&with_fallback, "krn:::setting/modelFallback/empty"),
        None
    );
}

#[test]
fn jobs_read_kiros_updates_and_answers() {
    assert!(parse_job(&json!({"kind": "shell"})).is_none());
    let job = parse_job(&json!({"id": "j1"})).unwrap();
    assert_eq!(
        (
            job.kind.as_ref(),
            job.status.as_ref(),
            job.description.as_ref()
        ),
        ("shell", "running", "")
    );
    assert_eq!(job_ended_notice(&job), None);

    let ended = |status: &str, description: &str| {
        job_ended_notice(
            &parse_job(&json!({"id": "j", "kind": "subagent", "status": status, "description": description}))
                .unwrap(),
        )
    };
    assert_eq!(
        ended("completed", "npm test"),
        Some(("Background job npm test completed".into(), false))
    );
    assert_eq!(
        ended("timed_out", "npm test"),
        Some(("Background job npm test timed out".into(), true))
    );
    assert_eq!(
        ended("failed", ""),
        Some(("Background subagent job failed".into(), true))
    );
    assert_eq!(
        ended("outcome_unknown", "x"),
        Some(("Background job x outcome unknown".into(), false))
    );

    assert_eq!(jobs_report(&[]), "No background jobs in this session.");
    assert_eq!(
        jobs_report(&[job]),
        "Background jobs:\nshell  — running · j1"
    );
    assert_eq!(
        job_output(&json!({"lines": ["a", 3, "b"]})),
        "a\nb",
        "lines that are not text are skipped"
    );
    assert_eq!(job_output(&json!({})), "The job printed nothing yet.");
    assert_eq!(
        cancelled_jobs(&json!({"jobs": [{"wasRunning": true}, {"wasRunning": false}, {}]})),
        "Cancelled 1 running job"
    );
    assert_eq!(cancelled_jobs(&json!({})), "Cancelled 0 running jobs");
    assert_eq!(
        background_outcome(Some("moved")),
        ("Moved to the background", false)
    );
    assert_eq!(
        background_outcome(Some("ended")),
        ("The command already ended", false)
    );
    assert_eq!(background_outcome(Some("move_failed")).1, true);
    assert_eq!(background_outcome(Some("not_movable")).1, true);
    assert_eq!(background_outcome(None).1, true);
}

#[test]
fn powers_install_from_paths_and_names() {
    let directory = Path::new("/code/app");
    let home = Path::new("/home/dev");
    assert_eq!(power_target("install", "figma", directory, home), "figma");
    assert_eq!(
        power_target("install", "./powers/figma", directory, home),
        "/code/app/./powers/figma"
    );
    assert_eq!(
        power_target("install", "~/figma", directory, home),
        "/home/dev/figma"
    );
    assert_eq!(
        power_target("uninstall", "./figma", directory, home),
        "./figma",
        "uninstall takes a name"
    );
}

#[test]
fn agent_copies_take_the_new_name() {
    let json_agent = renamed_agent(
        Path::new("a.json"),
        r#"{"name": "old", "tools": ["read"]}"#,
        "new",
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&json_agent).unwrap(),
        json!({"name": "new", "tools": ["read"]})
    );
    assert!(json_agent.ends_with("}\n"));
    assert!(renamed_agent(Path::new("a.json"), "[1]", "new").is_err());
    assert!(renamed_agent(Path::new("a.json"), "{not json", "new").is_err());

    assert_eq!(
        renamed_agent(
            Path::new("a.md"),
            "---\nname: old\ndescription: x\n---\nBody name: stays",
            "new"
        )
        .unwrap(),
        "---\nname: new\ndescription: x\n---\nBody name: stays"
    );
    assert_eq!(
        renamed_agent(Path::new("a.md"), "no front matter", "new").unwrap(),
        "no front matter"
    );
    assert_eq!(
        renamed_agent(Path::new("a.md"), "---\nname: old", "new").unwrap(),
        "---\nname: old",
        "an unterminated front matter is left alone"
    );
    assert_eq!(
        agent_candidates("x", Path::new("/code/app"), Path::new("/home/dev")),
        [
            PathBuf::from("/code/app/.kiro/agents/x.json"),
            PathBuf::from("/code/app/.kiro/agents/x.md"),
            PathBuf::from("/home/dev/.kiro/agents/x.json"),
            PathBuf::from("/home/dev/.kiro/agents/x.md"),
        ]
    );
}

#[test]
fn parse_sessions_reads_title_metadata_and_times() {
    let sessions = parse_sessions(&json!({"sessions": [{
        "sessionId": "  sess_123  ",
        "title": "  My chat  ",
        "updatedAt": " 2026-01-02T00:00:00Z ",
        "_meta": {"kiro": {
            "parentSessionId": "  parent  ",
            "createdAt": " 2026-01-01T00:00:00Z ",
        }},
    }]}));
    assert_eq!(sessions.len(), 1);
    let parsed = &sessions[0];
    assert_eq!(parsed.id.as_ref(), "sess_123");
    assert_eq!(parsed.title.as_ref(), "My chat");
    assert_eq!(parsed.parent.as_deref(), Some("parent"));
    assert_eq!(parsed.created_at.as_deref(), Some("2026-01-01T00:00:00Z"));
    assert_eq!(parsed.updated_at.as_deref(), Some("2026-01-02T00:00:00Z"));
}

#[test]
fn parse_sessions_blank_title_uses_id_prefix() {
    let sessions = parse_sessions(&json!({"sessions": [{
        "sessionId": "abcdefghij",
        "title": "   ",
    }]}));
    assert_eq!(sessions[0].title.as_ref(), "abcdefgh");
    assert_eq!(sessions[0].parent, None);
    assert_eq!(sessions[0].created_at, None);
    assert_eq!(sessions[0].updated_at, None);
}

#[test]
fn parse_sessions_unicode_title_fallback_counts_chars() {
    let sessions = parse_sessions(&json!({"sessions": [{
        "sessionId": "😀😀😀😀😀😀😀😀😀😀",
    }]}));
    assert_eq!(sessions[0].title.as_ref(), "😀😀😀😀😀😀😀😀");
}

#[test]
fn parse_sessions_skips_blank_ids_and_non_objects() {
    let sessions = parse_sessions(&json!({"sessions": [
        {"sessionId": "   "},
        {"title": "no id"},
        "bare",
        {"sessionId": 7},
        {"sessionId": "kept"},
    ]}));
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id.as_ref(), "kept");
}

#[test]
fn parse_sessions_reads_when_kiro_meta_is_malformed() {
    let sessions = parse_sessions(&json!({"sessions": [{
        "sessionId": "s",
        "_meta": {"kiro": "broken"},
    }]}));
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].parent, None);
    assert_eq!(sessions[0].created_at, None);
}

#[test]
fn parse_sessions_non_array_response_is_empty() {
    assert!(parse_sessions(&json!({})).is_empty());
    assert!(parse_sessions(&json!({"sessions": {}})).is_empty());
    assert!(parse_sessions(&json!({"sessions": null})).is_empty());
    assert!(parse_sessions(&json!(null)).is_empty());
}

#[test]
fn parse_sessions_preserves_order() {
    let sessions = parse_sessions(&json!({"sessions": [
        {"sessionId": "a", "title": "A"},
        {"sessionId": "b", "title": "B"},
        {"sessionId": "c", "title": "C"},
    ]}));
    assert_eq!(
        sessions
            .iter()
            .map(|session| session.id.as_ref())
            .collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
}

fn chain(length: usize) -> Vec<KiroSession> {
    (0..length)
        .map(|index| {
            let id = format!("n{index}");
            let parent = (index > 0).then(|| format!("n{}", index - 1));
            KiroSession {
                id: id.into(),
                title: format!("title {index}").into(),
                parent: parent.map(Into::into),
                created_at: None,
                updated_at: None,
            }
        })
        .collect()
}

#[test]
fn root_of_returns_root_itself() {
    let sessions = family();
    assert_eq!(root_of(&sessions, "root").unwrap().id.as_ref(), "root");
}

#[test]
fn root_of_follows_direct_child() {
    let sessions = family();
    assert_eq!(root_of(&sessions, "a").unwrap().id.as_ref(), "root");
}

#[test]
fn root_of_follows_deep_child() {
    let sessions = family();
    assert_eq!(root_of(&sessions, "a1").unwrap().id.as_ref(), "root");
}

#[test]
fn root_of_missing_id_is_none() {
    let sessions = family();
    assert!(root_of(&sessions, "missing").is_none());
}

#[test]
fn root_of_parent_not_listed_returns_current() {
    let sessions = vec![session("x", "x", Some("vendor"), "2026-01-01T00:00:00Z")];
    assert_eq!(root_of(&sessions, "x").unwrap().id.as_ref(), "x");
}

#[test]
fn root_of_accepts_ninety_nine_parent_edges() {
    let sessions = chain(100);
    assert_eq!(root_of(&sessions, "n99").unwrap().id.as_ref(), "n0");
}

#[test]
fn root_of_none_after_hundred_parent_edges() {
    let sessions = chain(101);
    assert!(root_of(&sessions, "n100").is_none());
}

#[test]
fn parent_of_root_is_none() {
    assert!(parent_of(&family(), "root").is_none());
}

#[test]
fn parent_of_child_returns_parent() {
    let sessions = family();
    assert_eq!(parent_of(&sessions, "a1").unwrap().id.as_ref(), "a");
}

#[test]
fn parent_of_missing_session_is_none() {
    assert!(parent_of(&family(), "missing").is_none());
}

#[test]
fn parent_of_unlisted_parent_is_none() {
    let sessions = vec![session("x", "x", Some("gone"), "2026-01-01T00:00:00Z")];
    assert!(parent_of(&sessions, "x").is_none());
}

#[test]
fn parent_of_self_parent_returns_self() {
    let sessions = vec![session("x", "x", Some("x"), "2026-01-01T00:00:00Z")];
    assert_eq!(parent_of(&sessions, "x").unwrap().id.as_ref(), "x");
}

#[test]
fn children_lists_direct_children_in_order() {
    let sessions = family();
    assert_eq!(
        children(&sessions, "root")
            .iter()
            .map(|child| child.id.as_ref())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(
        children(&sessions, "a")
            .iter()
            .map(|child| child.id.as_ref())
            .collect::<Vec<_>>(),
        ["a1"]
    );
}

#[test]
fn children_of_leaf_and_missing_are_empty() {
    let sessions = family();
    assert!(children(&sessions, "a1").is_empty());
    assert!(children(&sessions, "missing").is_empty());
}

#[test]
fn family_lists_root_first_with_depths() {
    let sessions = family();
    assert_eq!(
        super::family(&sessions, "a1")
            .into_iter()
            .map(|(depth, session)| (depth, session.id.as_ref()))
            .collect::<Vec<_>>(),
        [(0, "root"), (1, "a"), (2, "a1"), (1, "b")]
    );
}

#[test]
fn family_of_missing_session_is_empty() {
    assert!(super::family(&family(), "missing").is_empty());
}

#[test]
fn find_in_family_root_is_case_insensitive() {
    let sessions = family();
    assert_eq!(
        find_in_family(&sessions, "a1", "ROOT").unwrap().id.as_ref(),
        "root"
    );
}

#[test]
fn find_in_family_finds_current_session() {
    let sessions = family();
    assert_eq!(
        find_in_family(&sessions, "a", "ALPHA").unwrap().id.as_ref(),
        "a"
    );
}

#[test]
fn tangent_tree_single_root() {
    let sessions = vec![session("root", "Root", None, "2026-01-01T00:00:00Z")];
    assert_eq!(tangent_tree(&sessions, "root"), ["root [current]"]);
    assert!(tangent_tree(&sessions, "other").is_empty());
}

#[test]
fn tangent_tree_marks_deep_current() {
    let sessions = family();
    assert_eq!(
        tangent_tree(&sessions, "a"),
        [
            "root",
            "├─ alpha [current]",
            "│  └─ Alpha Deeper",
            "└─ beta"
        ]
    );
}

#[test]
fn tangent_tree_handles_three_levels() {
    let mut sessions = family();
    sessions.push(session("a1x", "Tiny", Some("a1"), "2026-01-01T00:05:00Z"));
    assert_eq!(
        tangent_tree(&sessions, "a1x"),
        [
            "root",
            "├─ alpha",
            "│  └─ Alpha Deeper",
            "│     └─ Tiny [current]",
            "└─ beta",
        ]
    );
}

#[test]
fn tangent_tree_unicode_titles() {
    let sessions = vec![
        session("root", "Main", None, "2026-01-01T00:00:00Z"),
        session("a", "日本 語", Some("root"), "2026-01-01T00:01:00Z"),
    ];
    assert_eq!(
        tangent_tree(&sessions, "a"),
        ["root", "└─ 日本 語 [current]"]
    );
}

#[test]
fn next_tangent_name_skips_gaps() {
    let sessions = vec![
        session("root", "root", None, "2026-01-01T00:00:00Z"),
        session("t2", "tangent-2", Some("root"), "2026-01-01T00:01:00Z"),
    ];
    assert_eq!(next_tangent_name(&sessions, "root"), "tangent-1");
}

#[test]
fn next_tangent_name_fills_middle_gap() {
    let sessions = vec![
        session("root", "root", None, "2026-01-01T00:00:00Z"),
        session("t1", "tangent-1", Some("root"), "2026-01-01T00:01:00Z"),
        session("t3", "tangent-3", Some("root"), "2026-01-01T00:02:00Z"),
    ];
    assert_eq!(next_tangent_name(&sessions, "root"), "tangent-2");
}

#[test]
fn next_tangent_name_counts_deeper_children() {
    let sessions = vec![
        session("root", "root", None, "2026-01-01T00:00:00Z"),
        session("a", "alpha", Some("root"), "2026-01-01T00:01:00Z"),
        session("t1", "tangent-1", Some("a"), "2026-01-01T00:02:00Z"),
    ];
    assert_eq!(next_tangent_name(&sessions, "root"), "tangent-2");
}

#[test]
fn parse_time_accepts_rfc3339_utc() {
    let time = parse_time("2026-01-01T00:00:00Z").unwrap();
    assert_eq!(time.offset().local_minus_utc(), 0);
}

#[test]
fn parse_time_accepts_offset() {
    let time = parse_time("2026-01-01T00:00:00+02:00").unwrap();
    assert_eq!(time.offset().local_minus_utc(), 7200);
}

#[test]
fn parse_time_accepts_fractional_seconds() {
    let time = parse_time("2026-01-01T00:00:00.123Z").unwrap();
    assert_eq!(time.timestamp_subsec_millis(), 123);
}

#[test]
fn parse_time_rejects_invalid_strings() {
    assert!(parse_time("").is_none());
    assert!(parse_time("not a time").is_none());
    assert!(parse_time("2026-01-01").is_none());
    assert!(parse_time("2026-01-01 00:00:00").is_none());
}

#[test]
fn quote_collapses_tabs_and_newlines() {
    assert_eq!(quote("a\tb\nc\r\nd"), "a b c d");
}

#[test]
fn quote_keeps_exactly_120_ascii_characters() {
    let text = "a".repeat(120);
    assert_eq!(quote(&text), text);
}

#[test]
fn quote_truncates_121_ascii_characters() {
    let text = "a".repeat(121);
    assert_eq!(quote(&text), format!("{}…", "a".repeat(120)));
}

#[test]
fn quote_counts_unicode_characters_not_bytes() {
    let text = "😀".repeat(120);
    assert_eq!(quote(&text), text);
}

#[test]
fn quote_only_whitespace_is_empty() {
    assert_eq!(quote(" \n\t "), "");
}

#[test]
fn merge_summary_prompt_branch_ignores_tangent_flag() {
    let tangent = merge_summary_prompt(Some("x"), true);
    let root = merge_summary_prompt(Some("x"), false);
    assert_eq!(tangent, root);
    assert!(tangent.starts_with(
        "This side conversation branched from a main conversation after the message: \"x\"."
    ));
}

#[test]
fn merge_summary_prompt_empty_branch_is_quoted() {
    assert!(merge_summary_prompt(Some(""), true).starts_with(
        "This side conversation branched from a main conversation after the message: \"\"."
    ));
}

#[test]
fn merge_summary_prompt_no_branch_root_conversation() {
    assert!(
        merge_summary_prompt(None, false).starts_with("Summarize what this conversation explored:")
    );
}

#[test]
fn merge_summary_prompt_no_branch_tangent() {
    assert!(
        merge_summary_prompt(None, true)
            .starts_with("Summarize what this side conversation explored:")
    );
}

#[test]
fn source_label_tangent_and_root() {
    assert_eq!(source_label("ddb", true), "tangent \"ddb\"");
    assert_eq!(source_label("ddb", false), "the root session");
}

#[test]
fn source_label_tangent_unicode() {
    assert_eq!(source_label("日本", true), "tangent \"日本\"");
}

#[test]
fn chat_subcommand_data_kind_without_data_is_null() {
    let answer = output(true, r#"{"kind":"exportSession"}"#, "");
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession").unwrap(),
        json!(null)
    );
}

#[test]
fn chat_subcommand_data_reads_message_on_error() {
    let answer = output(
        false,
        r#"{"kind":"error","data":{"message":"  disk full  "}}"#,
        "",
    );
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession")
            .unwrap_err()
            .to_string(),
        "disk full"
    );
}

#[test]
fn chat_subcommand_data_non_string_kind_reports_none() {
    let answer = output(true, r#"{"kind": 4, "data": {}}"#, "");
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession")
            .unwrap_err()
            .to_string(),
        "Unexpected response kind from kiro-cli: none"
    );
}

#[test]
fn chat_subcommand_data_reads_last_kind_line() {
    let answer = output(
        true,
        "{\"kind\":\"error\",\"data\":{\"message\":\"old\"}}\n{\"kind\":\"exportSession\",\"data\":{\"path\":\"new\"}}\n",
        "",
    );
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession").unwrap(),
        json!({"path": "new"})
    );
}

#[test]
fn chat_subcommand_data_ignores_json_without_kind() {
    let answer = output(
        true,
        "{\"noise\": true}\n{\"kind\":\"exportSession\",\"data\":{\"path\":\"ok\"}}\n",
        "",
    );
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession").unwrap(),
        json!({"path": "ok"})
    );
}

#[test]
fn chat_subcommand_data_ignores_invalid_json_lines() {
    let answer = output(
        true,
        "not json\n{\"kind\":\"exportSession\",\"data\":{\"path\":\"ok\"}}\ngarbage",
        "",
    );
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession").unwrap(),
        json!({"path": "ok"})
    );
}

#[test]
fn chat_subcommand_data_passes_through_non_object_data() {
    let answer = output(true, r#"{"kind":"exportSession","data":[1,2]}"#, "");
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession").unwrap(),
        json!([1, 2])
    );
}

#[test]
fn chat_subcommand_data_error_without_message_is_generic() {
    let answer = output(false, r#"{"kind":"error","data":{"message":"  "}}"#, "");
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession")
            .unwrap_err()
            .to_string(),
        "kiro-cli failed"
    );
}

#[test]
fn chat_subcommand_data_stdout_json_without_kind_falls_to_error_line() {
    let answer = output(false, r#"{"path":"x"}"#, "first error");
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession")
            .unwrap_err()
            .to_string(),
        "first error"
    );
}

#[test]
fn chat_subcommand_data_prefers_stderr_line_for_failure() {
    let answer = output(false, "stdout noise", "\n  stderr reason  \nmore");
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession")
            .unwrap_err()
            .to_string(),
        "stderr reason"
    );
}

#[test]
fn chat_subcommand_data_falls_to_stdout_when_stderr_blank() {
    let answer = output(false, "\n  stdout reason  \n", "\n ");
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession")
            .unwrap_err()
            .to_string(),
        "stdout reason"
    );
}

#[test]
fn chat_subcommand_data_empty_output_message() {
    let answer = output(false, " \n ", "");
    assert_eq!(
        chat_subcommand_data(&answer, "exportSession")
            .unwrap_err()
            .to_string(),
        "kiro-cli printed no answer"
    );
}

#[test]
fn plain_output_trims_stdout_on_success() {
    assert_eq!(
        plain_output(Ok(output(true, "\n  done  \n", "ignored"))).unwrap(),
        "done"
    );
}

#[test]
fn plain_output_success_empty_stdout_is_empty() {
    assert_eq!(plain_output(Ok(output(true, "", "noise"))).unwrap(), "");
}

#[test]
fn plain_output_failure_reads_stderr_first_line() {
    let result = plain_output(Ok(output(
        false,
        "stdout line",
        "\n\n  error: bad  \nlater",
    )));
    assert_eq!(result.unwrap_err().to_string(), "error: bad");
}

#[test]
fn plain_output_failure_falls_to_stdout_first_line() {
    let result = plain_output(Ok(output(false, "\n  stdout failure  \nlater", "\n ")));
    assert_eq!(result.unwrap_err().to_string(), "stdout failure");
}

#[test]
fn plain_output_failure_blank_output_is_generic() {
    let result = plain_output(Ok(output(false, " \n\t", "\n")));
    assert_eq!(result.unwrap_err().to_string(), "kiro-cli failed");
}

#[test]
fn plain_output_propagates_spawn_error() {
    let result = plain_output(Err(anyhow!("cannot spawn")));
    assert_eq!(result.unwrap_err().to_string(), "cannot spawn");
}

#[test]
fn split_arguments_quotes_middle_of_word() {
    assert_eq!(split_arguments("pre\"mid dle\"post"), ["premid dlepost"]);
}

#[test]
fn split_arguments_adjacent_quotes() {
    assert_eq!(split_arguments("\"a\"'b'"), ["ab"]);
}

#[test]
fn split_arguments_single_and_double_mixed() {
    assert_eq!(
        split_arguments("'one two' \"three four\""),
        ["one two", "three four"]
    );
}

#[test]
fn split_arguments_empty_quotes_produce_empty_word() {
    assert_eq!(split_arguments("\"\""), [""]);
    assert_eq!(split_arguments("a '' b"), ["a", "", "b"]);
}

#[test]
fn split_arguments_unterminated_quote_takes_rest() {
    assert_eq!(split_arguments("a \"b c"), ["a", "b c"]);
}

#[test]
fn split_arguments_backslash_is_literal() {
    assert_eq!(split_arguments("a\\ b"), ["a\\", "b"]);
}

#[test]
fn split_arguments_quotes_inside_other_quote_are_literal() {
    assert_eq!(split_arguments("'a \"b\" c'"), ["a \"b\" c"]);
}

#[test]
fn split_arguments_only_whitespace() {
    assert!(split_arguments(" \t\n\r ").is_empty());
}

#[test]
fn split_arguments_keeps_newlines_inside_quotes() {
    assert_eq!(
        split_arguments("\"line one\nline two\""),
        ["line one\nline two"]
    );
}

#[test]
fn split_arguments_unicode_words() {
    assert_eq!(
        split_arguments("日本語 ünïcode 'cødé'"),
        ["日本語", "ünïcode", "cødé"]
    );
}

#[test]
fn split_arguments_trailing_quote_and_word() {
    assert_eq!(split_arguments("\"a\"b"), ["ab"]);
}

#[test]
fn resolve_path_makes_absolute_paths_untouched() {
    assert_eq!(
        resolve_path("/var/tmp/a", Path::new("/code/app"), Path::new("/home/dev")),
        Path::new("/var/tmp/a")
    );
}

#[test]
fn resolve_path_expands_home_slash() {
    assert_eq!(
        resolve_path("~/a/b", Path::new("/code/app"), Path::new("/home/dev")),
        Path::new("/home/dev/a/b")
    );
}

#[test]
fn resolve_path_tilde_alone_is_home() {
    assert_eq!(
        resolve_path("~", Path::new("/code/app"), Path::new("/home/dev")),
        Path::new("/home/dev")
    );
}

#[test]
fn resolve_path_tilde_prefix_needs_slash() {
    assert_eq!(
        resolve_path("~bob", Path::new("/code/app"), Path::new("/home/dev")),
        Path::new("/code/app/~bob")
    );
}

#[test]
fn resolve_path_empty_is_base() {
    assert_eq!(
        resolve_path("", Path::new("/code/app"), Path::new("/home/dev")),
        Path::new("/code/app")
    );
}

#[test]
fn resolve_path_relative_nested() {
    assert_eq!(
        resolve_path("a/b/c", Path::new("/code/app"), Path::new("/home/dev")),
        Path::new("/code/app/a/b/c")
    );
}

#[test]
fn resolve_path_dotdot_not_normalized() {
    assert_eq!(
        resolve_path("../x", Path::new("/code/app"), Path::new("/home/dev")),
        Path::new("/code/app/../x")
    );
}

#[test]
fn spawn_arguments_quoted_name() {
    assert_eq!(
        spawn_arguments("task --name \"my session\""),
        ("task".into(), Some("my session".into()))
    );
}

#[test]
fn spawn_arguments_empty_quoted_name() {
    assert_eq!(
        spawn_arguments("task --name \"\""),
        ("task".into(), Some(String::new()))
    );
}

#[test]
fn spawn_arguments_joins_task_words() {
    assert_eq!(spawn_arguments("a b c"), ("a b c".into(), None));
}

#[test]
fn spawn_arguments_name_in_middle() {
    assert_eq!(
        spawn_arguments("a --name n b c"),
        ("a b c".into(), Some("n".into()))
    );
}

#[test]
fn spawn_arguments_only_second_name_counts_as_text() {
    assert_eq!(
        spawn_arguments("--name one --name two tail"),
        ("--name two tail".into(), Some("one".into()))
    );
}

#[test]
fn spawn_arguments_task_before_trailing_name_keeps_flag() {
    assert_eq!(spawn_arguments("task --name"), ("task --name".into(), None));
}

#[test]
fn spawn_arguments_quoted_flag_still_names_session() {
    assert_eq!(
        spawn_arguments("'--name' n"),
        (String::new(), Some("n".into()))
    );
}

#[test]
fn power_target_install_path_forms() {
    let directory = Path::new("/code/app");
    let home = Path::new("/home/dev");
    assert_eq!(
        power_target("install", "a/b", directory, home),
        "/code/app/a/b"
    );
    assert_eq!(power_target("install", "/abs/p", directory, home), "/abs/p");
    assert_eq!(
        power_target("install", "..", directory, home),
        "/code/app/.."
    );
    assert_eq!(
        power_target("install", ".hidden", directory, home),
        "/code/app/.hidden"
    );
    assert_eq!(power_target("install", "~", directory, home), "/home/dev");
}

#[test]
fn power_target_uninstall_keeps_typed_string() {
    let directory = Path::new("/code/app");
    let home = Path::new("/home/dev");
    assert_eq!(
        power_target("uninstall", "~/figma", directory, home),
        "~/figma"
    );
    assert_eq!(
        power_target("uninstall", "/abs/figma", directory, home),
        "/abs/figma"
    );
}

#[test]
fn power_target_other_subcommand_keeps_name() {
    assert_eq!(
        power_target(
            "list",
            "./figma",
            Path::new("/code/app"),
            Path::new("/home/dev")
        ),
        "./figma"
    );
}

#[test]
fn workflow_inputs_equals_form() {
    let inputs = workflow_inputs(&words("--goal=ship --mode=fast"));
    assert_eq!(
        Value::Object(inputs),
        json!({"goal": "ship", "mode": "fast"})
    );
}

#[test]
fn workflow_inputs_equals_allows_equals_in_value() {
    let inputs = workflow_inputs(&words("--expr=a=b=c"));
    assert_eq!(Value::Object(inputs), json!({"expr": "a=b=c"}));
}

#[test]
fn workflow_inputs_duplicate_flag_last_wins() {
    let inputs = workflow_inputs(&words("--goal one --goal two"));
    assert_eq!(Value::Object(inputs), json!({"goal": "two"}));
}

#[test]
fn workflow_inputs_flag_before_another_flag_is_empty() {
    let inputs = workflow_inputs(&words("--dry --verbose"));
    assert_eq!(Value::Object(inputs), json!({"dry": "", "verbose": ""}));
}

#[test]
fn workflow_inputs_short_flag_is_prompt_text() {
    let inputs = workflow_inputs(&words("-x value"));
    assert_eq!(Value::Object(inputs), json!({"prompt": "-x value"}));
}

#[test]
fn workflow_inputs_digit_flag_is_prompt_text() {
    let inputs = workflow_inputs(&words("--1 value"));
    assert_eq!(Value::Object(inputs), json!({"prompt": "--1 value"}));
}

#[test]
fn workflow_inputs_multiple_rest_words_join_as_prompt() {
    let inputs = workflow_inputs(&words("first second third"));
    assert_eq!(
        Value::Object(inputs),
        json!({"prompt": "first second third"})
    );
}

#[test]
fn workflow_inputs_explicit_prompt_keeps_rest_out() {
    let inputs = workflow_inputs(&words("rest --prompt explicit more"));
    assert_eq!(Value::Object(inputs), json!({"prompt": "explicit"}));
}

#[test]
fn workflow_inputs_explicit_empty_prompt_keeps_rest_out() {
    let inputs = workflow_inputs(&words("rest --prompt"));
    assert_eq!(Value::Object(inputs), json!({"prompt": ""}));
}

#[test]
fn workflow_inputs_unicode_flag_value() {
    let inputs = workflow_inputs(&words("--goal \"ship ✓\""));
    assert_eq!(Value::Object(inputs), json!({"goal": "ship ✓"}));
}

#[test]
fn workflow_runs_filters_failed_and_aborted_only() {
    let response = json!({"runs": [
        {"workflowId": "w1", "workflowName": "run", "status": "running"},
        {"workflowId": "w2", "workflowName": "bad", "status": "failed"},
        {"workflowId": "w3", "workflowName": "stopped", "status": "aborted"},
        {"workflowId": "w4", "workflowName": "done", "status": "completed"},
    ]});
    assert_eq!(workflow_runs(&response, false).len(), 4);
    assert_eq!(
        workflow_runs(&response, true),
        [
            "bad — failed · w2".to_string(),
            "stopped — aborted · w3".to_string(),
        ]
    );
}

#[test]
fn workflow_runs_name_fallback_to_name_field() {
    let response = json!({"runs": [{"workflowId": "w1", "name": "short", "status": "running"}]});
    assert_eq!(workflow_runs(&response, false), ["short — running · w1"]);
}

#[test]
fn workflow_runs_missing_name_allows_blank() {
    let response = json!({"runs": [{"workflowId": "w1", "status": "running"}]});
    assert_eq!(workflow_runs(&response, false), [" — running · w1"]);
}

#[test]
fn workflow_runs_steps_need_both_counts() {
    let response = json!({"runs": [
        {"workflowId": "w1", "status": "running", "stepsCompleted": 1, "stepsTotal": 4},
        {"workflowId": "w2", "status": "running", "stepsCompleted": 1},
        {"workflowId": "w3", "status": "running", "stepsTotal": 4},
    ]});
    assert_eq!(
        workflow_runs(&response, false),
        [
            " — running (1/4 steps) · w1",
            " — running · w2",
            " — running · w3",
        ]
    );
}

#[test]
fn workflow_runs_zero_steps_are_shown() {
    let response = json!({"runs": [{"workflowId": "w1", "status": "running", "stepsCompleted": 0, "stepsTotal": 0}]});
    assert_eq!(
        workflow_runs(&response, false),
        [" — running (0/0 steps) · w1"]
    );
}

#[test]
fn workflow_runs_missing_id_is_skipped() {
    let response = json!({"runs": [{"workflowName": "no id", "status": "failed"}]});
    assert!(workflow_runs(&response, false).is_empty());
    assert!(workflow_runs(&response, true).is_empty());
}

#[test]
fn workflow_runs_empty_shapes() {
    assert!(workflow_runs(&json!({}), false).is_empty());
    assert!(workflow_runs(&json!({"runs": {}}), false).is_empty());
    assert!(workflow_runs(&json!({"runs": null}), true).is_empty());
}

#[test]
fn workflow_runs_status_filter_is_case_sensitive() {
    let response = json!({"runs": [{"workflowId": "w1", "status": "FAILED"}]});
    assert!(workflow_runs(&response, true).is_empty());
    assert_eq!(workflow_runs(&response, false), [" — FAILED · w1"]);
}

#[test]
fn recipe_lines_missing_name_is_skipped() {
    assert!(recipe_lines(&[json!({"description": "nameless"})]).is_empty());
}

#[test]
fn recipe_lines_bare_name() {
    assert_eq!(recipe_lines(&[json!({"name": "plain"})]), ["plain"]);
}

#[test]
fn recipe_lines_description() {
    assert_eq!(
        recipe_lines(&[json!({"name": "plain", "description": "Does things"})]),
        ["plain — Does things"]
    );
}

#[test]
fn recipe_lines_validation_error_wins() {
    assert_eq!(
        recipe_lines(&[json!({
            "name": "bad",
            "description": "fine",
            "validationError": "no steps",
        })]),
        ["bad — invalid: no steps"]
    );
}

#[test]
fn recipe_lines_blank_validation_error_uses_description() {
    assert_eq!(
        recipe_lines(&[json!({
            "name": "bad",
            "description": "fine",
            "validationError": "  ",
        })]),
        ["bad — fine"]
    );
}

#[test]
fn recipe_lines_single_input() {
    assert_eq!(
        recipe_lines(&[json!({"name": "run", "inputs": {"brief": "string"}})]),
        ["run --brief …"]
    );
}

#[test]
fn recipe_lines_non_object_inputs_ignored() {
    assert_eq!(
        recipe_lines(&[json!({"name": "run", "inputs": ["brief"]})]),
        ["run"]
    );
}

#[test]
fn recipe_lines_preserves_recipe_order() {
    assert_eq!(
        recipe_lines(&[json!({"name": "a"}), json!({"name": "b"})]),
        ["a", "b"]
    );
}

#[test]
fn find_recipe_by_name_source_and_bundled_form() {
    let recipes = vec![
        json!({"name": "one", "source": "file:///one"}),
        json!({"name": "two", "source": "bundled://two"}),
        json!({"name": "three", "source": "custom"}),
    ];
    assert_eq!(find_recipe(&recipes, "one").unwrap()["name"], "one");
    assert_eq!(find_recipe(&recipes, "file:///one").unwrap()["name"], "one");
    assert_eq!(
        find_recipe(&recipes, "bundled://two").unwrap()["name"],
        "two"
    );
    assert_eq!(find_recipe(&recipes, "custom").unwrap()["name"], "three");
    assert!(find_recipe(&recipes, "missing").is_none());
}

#[test]
fn find_recipe_bundled_prefix_matches_source() {
    let recipes = vec![json!({"name": "alias", "source": "bundled://goal"})];
    assert_eq!(find_recipe(&recipes, "goal").unwrap()["name"], "alias");
}

#[test]
fn find_recipe_empty_list_is_none() {
    assert!(find_recipe(&[], "goal").is_none());
}

#[test]
fn find_recipe_is_case_sensitive() {
    let recipes = vec![json!({"name": "Goal", "source": "bundled://Goal"})];
    assert!(find_recipe(&recipes, "goal").is_none());
}

#[test]
fn memory_text_shapes() {
    assert_eq!(memory_text(&json!({})), "Kiro returned no memory.");
    assert_eq!(memory_text(&json!({"memory": {}})), "The memory is empty.");
    assert_eq!(memory_text(&json!({"memory": {"title": "T"}})), "T");
    assert_eq!(memory_text(&json!({"memory": {"summary": "S"}})), "S");
    assert_eq!(memory_text(&json!({"memory": {"content": "C"}})), "C");
    assert_eq!(
        memory_text(&json!({"memory": {"title": "T", "summary": "S", "content": "C"}})),
        "T\nS\nC"
    );
}

#[test]
fn memory_text_skips_empty_fields() {
    assert_eq!(
        memory_text(&json!({"memory": {"title": "  ", "summary": "S", "content": ""}})),
        "S"
    );
}

#[test]
fn memory_text_non_object_memory_is_empty() {
    assert_eq!(
        memory_text(&json!({"memory": "text"})),
        "The memory is empty."
    );
}

#[test]
fn memory_lines_variants() {
    let lines = memory_lines(&json!({"memories": [
        {"title": "Title only"},
        {"content": "Content title", "summary": "Same", "id": "id1"},
        {"title": "T", "summary": "S", "id": "i"},
        {"title": "Same", "summary": "Same"},
        {"summary": "orphan"},
        "bare",
    ]}));
    assert_eq!(
        lines,
        [
            "• Title only",
            "• Content title — Same · id1",
            "• T — S · i",
            "• Same",
        ]
    );
}

#[test]
fn memory_lines_empty_shapes() {
    assert!(memory_lines(&json!({})).is_empty());
    assert!(memory_lines(&json!({"memories": []})).is_empty());
    assert!(memory_lines(&json!({"memories": {}})).is_empty());
}

#[test]
fn memory_lines_blank_summary_is_omitted() {
    let lines = memory_lines(&json!({"memories": [{"title": "T", "summary": "  ", "id": "i"}]}));
    assert_eq!(lines, ["• T — i"]);
}

#[test]
fn approves_for_me_storage_shapes() {
    assert!(!approves_for_me(&json!({})));
    assert!(!approves_for_me(&json!({"stores": []})));
    assert!(!approves_for_me(&json!({"stores": {}})));
    assert!(!approves_for_me(
        &json!({"stores": [{"read": {"presets": []}}]})
    ));
    assert!(!approves_for_me(
        &json!({"stores": [{"read": {"presets": {}}}]})
    ));
}

#[test]
fn approves_for_me_matches_any_store() {
    let response = json!({"stores": [
        {"read": {"presets": [{"id": "ask-for-approval"}]}},
        {"read": {"presets": [{"id": "other"}, {"id": "approve-for-me"}]}},
    ]});
    assert!(approves_for_me(&response));
}

#[test]
fn approves_for_me_requires_string_id() {
    let response = json!({"stores": [{"read": {"presets": [{"id": 1}]}}]});
    assert!(!approves_for_me(&response));
}

#[test]
fn model_fallback_shapes() {
    assert_eq!(model_fallback(&json!({}), "k"), None);
    assert_eq!(model_fallback(&json!({"settings": {}}), "k"), None);
    assert_eq!(
        model_fallback(
            &json!({"settings": [{"krn": "k", "value": ["m1", "m2"]}]}),
            "k"
        )
        .as_deref(),
        Some("m1")
    );
    assert_eq!(
        model_fallback(&json!({"settings": [{"krn": "k", "value": []}]}), "k"),
        None
    );
    assert_eq!(
        model_fallback(&json!({"settings": [{"krn": "k", "value": [4, "m"]}]}), "k"),
        None
    );
    assert_eq!(
        model_fallback(&json!({"settings": [{"krn": "k", "value": "m"}]}), "k"),
        None
    );
}

#[test]
fn model_fallback_uses_first_matching_entry() {
    let state = json!({"settings": [
        {"krn": "k", "value": ["first"]},
        {"krn": "k", "value": ["second"]},
    ]});
    assert_eq!(model_fallback(&state, "k").as_deref(), Some("first"));
}

#[test]
fn model_fallback_skips_non_string_krn() {
    let state = json!({"settings": [{"krn": 4, "value": ["m"]}]});
    assert_eq!(model_fallback(&state, "k"), None);
}

#[test]
fn parse_job_defaults() {
    let job = parse_job(&json!({"id": "j1"})).unwrap();
    assert_eq!(job.id.as_ref(), "j1");
    assert_eq!(job.kind.as_ref(), "shell");
    assert_eq!(job.description.as_ref(), "");
    assert_eq!(job.status.as_ref(), "running");
}

#[test]
fn parse_job_reads_and_trims_fields() {
    let job = parse_job(&json!({
        "id": " j ",
        "kind": " subagent ",
        "description": " scan ",
        "status": " completed ",
    }))
    .unwrap();
    assert_eq!(
        (
            job.id.as_ref(),
            job.kind.as_ref(),
            job.description.as_ref(),
            job.status.as_ref()
        ),
        ("j", "subagent", "scan", "completed")
    );
}

#[test]
fn parse_job_blank_defaults() {
    let job =
        parse_job(&json!({"id": "j", "kind": " ", "status": "", "description": "  "})).unwrap();
    assert_eq!(
        (
            job.kind.as_ref(),
            job.status.as_ref(),
            job.description.as_ref()
        ),
        ("shell", "running", "")
    );
}

#[test]
fn parse_job_missing_or_blank_id_is_none() {
    assert!(parse_job(&json!({})).is_none());
    assert!(parse_job(&json!({"id": "  "})).is_none());
    assert!(parse_job(&json!({"id": 4})).is_none());
}

fn job(kind: &str, description: &str, status: &str) -> Job {
    Job {
        id: "j".into(),
        kind: kind.into(),
        description: description.into(),
        status: status.into(),
    }
}

#[test]
fn job_ended_notices_by_status() {
    assert_eq!(job_ended_notice(&job("shell", "ls", "running")), None);
    assert_eq!(
        job_ended_notice(&job("shell", "ls", "completed")),
        Some(("Background job ls completed".into(), false))
    );
    assert_eq!(
        job_ended_notice(&job("shell", "ls", "failed")),
        Some(("Background job ls failed".into(), true))
    );
    assert_eq!(
        job_ended_notice(&job("shell", "ls", "timed_out")),
        Some(("Background job ls timed out".into(), true))
    );
    assert_eq!(
        job_ended_notice(&job("shell", "ls", "cancelled")),
        Some(("Background job ls cancelled".into(), false))
    );
}

#[test]
fn job_ended_notice_blank_description_names_kind() {
    assert_eq!(
        job_ended_notice(&job("subagent", "", "failed")),
        Some(("Background subagent job failed".into(), true))
    );
}

#[test]
fn job_ended_notice_replaces_all_underscores() {
    assert_eq!(
        job_ended_notice(&job("shell", "x", "outcome_unknown_again")),
        Some(("Background job x outcome unknown again".into(), false))
    );
}

#[test]
fn jobs_report_formats_jobs() {
    assert_eq!(jobs_report(&[]), "No background jobs in this session.");
    assert_eq!(
        jobs_report(&[
            job("shell", "npm test", "running"),
            job("subagent", "", "timed_out")
        ]),
        "Background jobs:\nshell npm test — running · j\nsubagent  — timed out · j"
    );
}

#[test]
fn job_output_variants() {
    assert_eq!(job_output(&json!({})), "The job printed nothing yet.");
    assert_eq!(
        job_output(&json!({"lines": []})),
        "The job printed nothing yet."
    );
    assert_eq!(
        job_output(&json!({"lines": [1, 2]})),
        "The job printed nothing yet."
    );
    assert_eq!(job_output(&json!({"lines": ["a", 1, "", "b"]})), "a\n\nb");
}

#[test]
fn cancelled_jobs_counts_only_running() {
    assert_eq!(
        cancelled_jobs(&json!({"jobs": [{"wasRunning": true}, {"wasRunning": true}]})),
        "Cancelled 2 running jobs"
    );
    assert_eq!(
        cancelled_jobs(&json!({"jobs": [{"wasRunning": true}]})),
        "Cancelled 1 running job"
    );
    assert_eq!(
        cancelled_jobs(&json!({"jobs": [{}, {"wasRunning": "true"}, 3]})),
        "Cancelled 0 running jobs"
    );
    assert_eq!(cancelled_jobs(&json!({})), "Cancelled 0 running jobs");
}

#[test]
fn background_outcomes() {
    assert_eq!(
        background_outcome(Some("moved")),
        ("Moved to the background", false)
    );
    assert_eq!(
        background_outcome(Some("ended")),
        ("The command already ended", false)
    );
    assert_eq!(
        background_outcome(Some("move_failed")),
        ("Moving to the background failed", true)
    );
    assert_eq!(
        background_outcome(Some("MOVED")),
        ("This tool call cannot move to the background", true)
    );
    assert_eq!(
        background_outcome(Some("unknown")),
        ("This tool call cannot move to the background", true)
    );
    assert_eq!(
        background_outcome(None),
        ("This tool call cannot move to the background", true)
    );
}

#[test]
fn workflow_new_prompt_includes_description_verbatim() {
    let prompt = workflow_new_prompt("ship 日本語");
    assert!(prompt.starts_with("Create a reusable workflow recipe for this goal: ship 日本語\n\n"));
}

#[test]
fn workflow_new_prompt_names_creator_twice() {
    let prompt = workflow_new_prompt("");
    assert_eq!(prompt.matches("wf-workflow-creator").count(), 2);
}

#[test]
fn workflow_new_prompt_requires_validation() {
    let prompt = workflow_new_prompt("x");
    assert!(prompt.contains("validate it with"));
    assert!(prompt.contains("save_workflow_definition"));
    assert!(prompt.contains("not just a `generated://`"));
}

#[test]
fn workflow_new_prompt_ends_with_launch_hint() {
    let prompt = workflow_new_prompt("x");
    assert!(prompt.ends_with("with `/workflow run <name>`."));
    assert!(!prompt.ends_with('\n'));
}

#[test]
fn workflow_new_prompt_forbids_self_authoring_when_creator_absent() {
    let prompt = workflow_new_prompt("x");
    assert!(prompt.contains("If `wf-workflow-creator` is unavailable, do not author the"));
    assert!(prompt.contains("Tell me workflows cannot be created in this session and stop."));
}

#[test]
fn import_report_counts_and_failures() {
    let report = json!({
        "totalLines": 10,
        "added": [1, 2],
        "duplicates": [3],
        "skipped": [4, 5, 6],
        "failed": [
            {"line": 7, "detail": "bad json"},
            {"line": 8, "detail": "missing field"},
        ],
    });
    assert_eq!(
        import_report(&report),
        "Imported 2 of 10 lines (1 duplicates, 3 skipped, 2 failed)\nline 7: bad json\nline 8: missing field"
    );
}

#[test]
fn import_report_defaults_missing_fields() {
    assert_eq!(
        import_report(&json!({"failed": [{"detail": "no line"}]})),
        "Imported 0 of 0 lines (0 duplicates, 0 skipped, 1 failed)\nline 0: no line"
    );
}

#[test]
fn import_report_non_array_counts_are_zero() {
    let report = json!({"totalLines": "ten", "added": {}, "failed": "no"});
    assert_eq!(
        import_report(&report),
        "Imported 0 of 0 lines (0 duplicates, 0 skipped, 0 failed)"
    );
}

#[test]
fn import_report_failure_without_detail() {
    assert_eq!(
        import_report(&json!({"failed": [{"line": 3}]})),
        "Imported 0 of 0 lines (0 duplicates, 0 skipped, 1 failed)\nline 3: "
    );
}

#[test]
fn renamed_agent_markdown_replaces_every_name_line() {
    let text = "---\nname: one\nother: x\nname: two\n---\nBody";
    let renamed = renamed_agent(Path::new("a.md"), text, "new").unwrap();
    assert_eq!(renamed, "---\nname: new\nother: x\nname: new\n---\nBody");
}

#[test]
fn renamed_agent_markdown_only_first_front_matter_split() {
    let text = "---\nname: old\n---\nBody\n---\nname: body";
    let renamed = renamed_agent(Path::new("a.md"), text, "new").unwrap();
    assert_eq!(renamed, "---\nname: new\n---\nBody\n---\nname: body");
}

#[test]
fn renamed_agent_markdown_without_front_matter_is_unchanged() {
    let text = "name: not front";
    assert_eq!(renamed_agent(Path::new("a.md"), text, "new").unwrap(), text);
}

#[test]
fn renamed_agent_markdown_requires_name_prefix_at_line_start() {
    let text = "---\n name: old\nname: old\n---\nBody";
    let renamed = renamed_agent(Path::new("a.md"), text, "new").unwrap();
    assert_eq!(renamed, "---\n name: old\nname: new\n---\nBody");
}

#[test]
fn renamed_agent_json_pretty_prints_and_newlines() {
    let renamed = renamed_agent(
        Path::new("a.json"),
        r#"{"name":"old","nested":{"x":1}}"#,
        "new",
    )
    .unwrap();
    assert_eq!(
        renamed,
        "{\n  \"name\": \"new\",\n  \"nested\": {\n    \"x\": 1\n  }\n}\n"
    );
}

#[test]
fn renamed_agent_json_requires_object() {
    assert!(renamed_agent(Path::new("a.json"), "null", "new").is_err());
    assert!(renamed_agent(Path::new("a.json"), "\"text\"", "new").is_err());
    assert!(renamed_agent(Path::new("a.json"), "42", "new").is_err());
}

#[test]
fn renamed_agent_json_error_names_path() {
    let error = renamed_agent(Path::new("/tmp/x.json"), "[1]", "new")
        .unwrap_err()
        .to_string();
    assert_eq!(error, "Agent config at /tmp/x.json is not a JSON object");
}

#[test]
fn agent_directories_order() {
    assert_eq!(
        agent_directories(Path::new("/code/app"), Path::new("/home/dev")),
        [
            PathBuf::from("/code/app/.kiro/agents"),
            PathBuf::from("/home/dev/.kiro/agents"),
        ]
    );
}

#[test]
fn agent_candidates_name_with_spaces() {
    assert_eq!(
        agent_candidates("my agent", Path::new("/code/app"), Path::new("/home/dev")),
        [
            PathBuf::from("/code/app/.kiro/agents/my agent.json"),
            PathBuf::from("/code/app/.kiro/agents/my agent.md"),
            PathBuf::from("/home/dev/.kiro/agents/my agent.json"),
            PathBuf::from("/home/dev/.kiro/agents/my agent.md"),
        ]
    );
}

#[test]
fn agent_candidates_does_not_add_extension_twice() {
    assert_eq!(
        agent_candidates(
            "helper.json",
            Path::new("/code/app"),
            Path::new("/home/dev")
        )[0],
        PathBuf::from("/code/app/.kiro/agents/helper.json.json")
    );
}

#[test]
fn split_arguments_keeps_apostrophes_inside_words() {
    assert_eq!(
        split_arguments("fix the user's bug, don't break it"),
        ["fix", "the", "user's", "bug,", "don't", "break", "it"]
    );
    assert_eq!(
        split_arguments("save 'Bob chats/a.zip'"),
        ["save", "Bob chats/a.zip"]
    );
}
