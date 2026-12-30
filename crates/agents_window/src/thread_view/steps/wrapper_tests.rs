use serde_json::{Value, json};

use super::*;
use crate::thread::command_summary::untitled_command;

fn command_with_input(command: Value) -> ThreadEntry {
    ThreadEntry::Tool(ToolEntry {
        id: "command-1".into(),
        title: "command-1".into(),
        kind: ToolKind::Execute,
        status: ToolCallStatus::Completed,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output: None,
        raw_input: Some(json!({ "command": command })),
        tool_name: None,
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        files: Vec::new(),
        readings: Default::default(),
    })
}

#[test]
fn a_command_sent_as_one_string_names_the_command_not_the_shell() {
    let cases: &[(&str, &str)] = &[
        (
            "/bin/zsh -lc 'git diff -- README.md'",
            "Ran `git diff -- README.md`",
        ),
        ("/bin/bash -c \"git status\"", "Ran `git status`"),
        ("zsh -lc 'echo it'\\''s done'", "Ran `echo it's done`"),
        ("/bin/sh -c 'echo \"a b\"'", "Ran `echo \"a b\"`"),
        ("/usr/bin/bash -cl 'ls -la'", "Ran `ls -la`"),
        ("/bin/zsh -lc \"echo \\\"hi\\\"\"", "Ran `echo \"hi\"`"),
        (
            "/bin/zsh -lc 'git diff' extra",
            "Ran `/bin/zsh -lc 'git diff' extra`",
        ),
        ("/bin/fish -c 'ls'", "Ran `/bin/fish -c 'ls'`"),
        ("git -c user.name=x diff", "Ran `git -c user.name=x diff`"),
        ("/bin/zsh -l 'ls'", "Ran `/bin/zsh -l 'ls'`"),
        ("/bin/zsh -lc 'git diff", "Ran `/bin/zsh -lc 'git diff`"),
        ("bash --norc deploy.sh", "Ran `bash --norc deploy.sh`"),
        ("bash --rcfile setup.sh", "Ran `bash --rcfile setup.sh`"),
        (
            "bash -lc $'cd app\\ncargo test'",
            "Ran `bash -lc $'cd app\\ncargo test'`",
        ),
        ("bash -lc ls;pwd", "Ran `bash -lc ls;pwd`"),
        ("bash -lc echo$(whoami)", "Ran `bash -lc echo$(whoami)`"),
        ("bash -lc echo`whoami`", "Ran `bash -lc echo`whoami``"),
        ("git status", "Ran `git status`"),
    ];
    for (command, expected) in cases {
        let entries = vec![command_with_input(json!(command))];
        let line = line_text(&entries, 0..1, Path::new("/code/app"));
        assert_eq!(line.text.as_ref(), *expected, "{command}");
    }
    let entries = vec![command_with_input(json!([
        "/bin/zsh",
        "-lc",
        "git diff -- README.md"
    ]))];
    let line = line_text(&entries, 0..1, Path::new("/code/app"));
    assert_eq!(line.text.as_ref(), "Ran `git diff -- README.md`");
}

#[test]
fn a_multi_line_wrapped_title_names_its_first_script_line() {
    let ThreadEntry::Tool(mut tool) = command_with_input(json!("cargo check")) else {
        panic!("a tool entry");
    };
    tool.raw_input = None;
    tool.title = "/bin/zsh -lc 'cargo check\ncargo test'".into();
    let entries = vec![ThreadEntry::Tool(tool)];
    let line = line_text(&entries, 0..1, Path::new("/code/app"));
    assert_eq!(line.text.as_ref(), "Ran `cargo check`");
}

#[test]
fn a_wrapped_title_matching_the_raw_command_opens_the_command_section() {
    let raw = "bash -c 'echo \"a\"\nrm -rf \"build dir\"'";
    let ThreadEntry::Tool(mut tool) = command_with_input(json!(raw)) else {
        panic!("a tool entry");
    };
    tool.title = raw.into();
    assert_eq!(
        untitled_command(&tool).as_deref(),
        Some("echo \"a\"\nrm -rf \"build dir\"")
    );
}
