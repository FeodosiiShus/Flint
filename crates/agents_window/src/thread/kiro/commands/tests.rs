use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::thread::{ComputedDiff, FileDiff, kiro::fixtures};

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

fn diff(path: &str, old_text: Option<&str>, new_text: &str) -> ComputedDiff {
    ComputedDiff::new(FileDiff {
        path: PathBuf::from(path),
        old_text: old_text.map(str::to_string),
        new_text: new_text.to_string(),
    })
}

fn checkpoint(prompt: &str, tools: Vec<(&str, Vec<ComputedDiff>)>) -> Checkpoint {
    Checkpoint {
        entry_index: 0,
        prompt: prompt.to_string().into(),
        tools: tools
            .into_iter()
            .map(|(title, diffs)| (title.to_string().into(), diffs))
            .collect(),
    }
}

fn two_turns() -> Vec<Checkpoint> {
    vec![
        checkpoint(
            "make a",
            vec![("Write a.txt", vec![diff("/code/app/a.txt", None, "one\n")])],
        ),
        checkpoint(
            "edit a",
            vec![
                (
                    "Edit a.txt",
                    vec![diff("/code/app/a.txt", Some("one\n"), "two\n")],
                ),
                ("Write b.txt", vec![diff("/code/app/b.txt", None, "bee\n")]),
            ],
        ),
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
fn restoring_a_diff_puts_the_old_text_back() {
    let whole = diff("a", Some("one\n"), "two\n");
    assert_eq!(reverted("two\n", &whole).as_deref(), Some("one\n"));
    let created = diff("a", None, "new file\n");
    assert_eq!(reverted("new file\n", &created).as_deref(), Some(""));
    let part = diff("a", Some("let x = 1;"), "let x = 2;");
    assert_eq!(
        reverted("fn main() {\n    let x = 2;\n}\n", &part).as_deref(),
        Some("fn main() {\n    let x = 1;\n}\n"),
        "an edit inside a larger file is undone where it is"
    );
    assert_eq!(
        reverted("let x = 2; let x = 2;", &part),
        None,
        "an edit that is no longer unique is left alone"
    );
    assert_eq!(reverted("changed since", &part), None);
    assert_eq!(
        reverted("anything", &diff("a", Some("x"), "")),
        None,
        "a tool that emptied the file cannot be found again"
    );
}

#[test]
fn checkpoint_tags_count_turns_from_zero() {
    assert_eq!(checkpoint_tag("0", 2), Some(0));
    assert_eq!(checkpoint_tag("2", 2), Some(2));
    assert_eq!(checkpoint_tag("[1]", 2), Some(1));
    assert_eq!(checkpoint_tag("3", 2), None);
    assert_eq!(checkpoint_tag("-1", 2), None);
    assert_eq!(checkpoint_tag("1.1", 2), None);
    assert_eq!(checkpoint_tag("", 2), None);
    assert_eq!(checkpoint_tag("HEAD", 2), None);
}

#[test]
fn checkpoints_are_listed_expanded_and_compared() {
    let turns = two_turns();
    let report = |args: &str| checkpoint_report(&turns, &words(args));

    assert_eq!(
        report(""),
        (
            "Checkpoints:\n[2] edit a — 2 files (+2 −1)\n[1] make a — 1 file (+1 −0)".into(),
            false
        )
    );
    assert_eq!(
        report("list --limit 1").0,
        "Checkpoints:\n[2] edit a — 2 files (+2 −1)"
    );
    assert_eq!(
        report("list --limit x"),
        ("Usage: /checkpoint list [--limit N]".into(), true)
    );
    assert_eq!(report("list --limit 0").0, "Checkpoints:\n");
    assert_eq!(
        checkpoint_report(&[], &words("list")),
        ("No checkpoints yet.".into(), false)
    );
    assert_eq!(
        report("expand 2").0,
        "[2.1] Edit a.txt: /code/app/a.txt (+1 −1)\n[2.2] Write b.txt: /code/app/b.txt (+1 −0)"
    );
    for wrong in ["expand", "expand 0", "expand 3", "expand x"] {
        assert_eq!(
            report(wrong),
            ("Usage: /checkpoint expand <tag>".into(), true),
            "{wrong}"
        );
    }
    assert_eq!(
        checkpoint_report(&[checkpoint("chat only", Vec::new())], &words("expand 1")),
        ("[1] changed no files.".into(), false)
    );
    assert_eq!(
        report("diff 0").0,
        "Changes between [0] and [2]:\n/code/app/a.txt (+2 −1)\n/code/app/b.txt (+1 −0)"
    );
    assert_eq!(
        report("diff 2 1"),
        report("diff 1 2"),
        "tags compare either way"
    );
    assert_eq!(
        report("diff 1 HEAD").0,
        "Changes between [1] and [2]:\n/code/app/a.txt (+1 −1)\n/code/app/b.txt (+1 −0)"
    );
    assert_eq!(
        report("diff 2"),
        ("No file changes between [2] and [2].".into(), false)
    );
    for wrong in ["diff", "diff 9", "diff 1 9", "diff x HEAD"] {
        assert_eq!(
            report(wrong),
            ("Usage: /checkpoint diff <tag1> [tag2|HEAD]".into(), true),
            "{wrong}"
        );
    }
    assert!(!report("init").1);
    assert_eq!(
        report("frobnicate"),
        (
            "Unknown /checkpoint subcommand: frobnicate. Use init, list, expand, diff, restore or clean.".into(),
            true
        )
    );
}
