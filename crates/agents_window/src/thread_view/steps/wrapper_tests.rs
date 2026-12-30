use serde_json::{Value, json};

use super::*;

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
