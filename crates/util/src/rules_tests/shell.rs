use std::ffi::OsStr;

use crate::shell::{Shell, ShellKind};
use crate::shell_builder::ShellBuilder;

#[test]
fn the_shell_kind_follows_from_the_program_name() {
    for (program, is_windows, expected) in [
        ("/bin/bash", false, ShellKind::Posix),
        ("zsh", false, ShellKind::Posix),
        ("sh", false, ShellKind::Posix),
        ("/usr/bin/fish", false, ShellKind::Fish),
        ("csh", false, ShellKind::Csh),
        ("tcsh", false, ShellKind::Tcsh),
        ("rc", false, ShellKind::Rc),
        ("nu", false, ShellKind::Nushell),
        ("pwsh.exe", false, ShellKind::Pwsh),
        ("powershell", false, ShellKind::PowerShell),
        ("cmd", false, ShellKind::Cmd),
        ("xonsh", false, ShellKind::Xonsh),
        ("elvish", false, ShellKind::Elvish),
        ("bash.exe", true, ShellKind::Posix),
        ("weird-shell", false, ShellKind::Posix),
        ("weird-shell", true, ShellKind::PowerShell),
    ] {
        assert_eq!(
            ShellKind::new(program, is_windows),
            expected,
            "{program}, Windows: {is_windows}"
        );
    }
}

#[test]
fn each_shell_gets_its_own_arguments_for_a_command() {
    for (kind, interactive, expected) in [
        (ShellKind::Posix, true, &["-i", "-c", "echo"][..]),
        (ShellKind::Posix, false, &["-c", "echo"][..]),
        (ShellKind::Fish, true, &["-i", "-c", "echo"][..]),
        (ShellKind::Nushell, true, &["-i", "-c", "echo"][..]),
        (ShellKind::PowerShell, true, &["-C", "echo"][..]),
        (ShellKind::Pwsh, false, &["-C", "echo"][..]),
        (ShellKind::Cmd, true, &["/S", "/C", "\"echo\""][..]),
    ] {
        assert_eq!(
            kind.args_for_shell(interactive, String::from("echo")),
            expected,
            "{kind} interactive: {interactive}"
        );
    }
}

#[test]
fn a_command_prefix_is_added_only_once() {
    for (kind, command, expected) in [
        (ShellKind::PowerShell, "echo", "&echo"),
        (ShellKind::PowerShell, "&echo", "&echo"),
        (ShellKind::Nushell, "ls", "^ls"),
        (ShellKind::Nushell, "^ls", "^ls"),
        (ShellKind::Posix, "ls", "ls"),
    ] {
        assert_eq!(kind.prepend_command_prefix(command), expected, "{kind}");
    }
    for (kind, command, expected) in [
        (ShellKind::Nushell, "'uname'", "^\"'uname'\""),
        (ShellKind::Nushell, "^'uname a'", "^'uname a'"),
        (ShellKind::Nushell, "uname", "uname"),
        (ShellKind::PowerShell, "echo hi", "&'echo hi'"),
        (ShellKind::PowerShell, "&echo", "&echo"),
    ] {
        assert_eq!(
            kind.try_quote_prefix_aware(command).unwrap(),
            expected,
            "{kind} {command}"
        );
    }
}

#[test]
fn variables_are_rewritten_for_the_shell() {
    for (kind, input, expected) in [
        (ShellKind::PowerShell, "$1", "$env:1"),
        (ShellKind::Cmd, "$FOO", "%FOO%"),
        (ShellKind::Cmd, "${FOO:-bar}", "${FOO:-bar}"),
        (ShellKind::Cmd, "${A:B}", "${A:B}"),
        (ShellKind::Cmd, "${日本}", "%日本%"),
        (ShellKind::Fish, "$FOO", "$FOO"),
        (ShellKind::Nushell, "$world", "$env.world"),
        (ShellKind::Nushell, "--$something", "--($env.something)"),
        (ShellKind::Nushell, "a${b}c", "a($env.b)c"),
        (ShellKind::Nushell, "$", "$"),
        (ShellKind::Nushell, "$env.FOO", "$env.FOO"),
    ] {
        assert_eq!(kind.to_shell_variable(input), expected, "{kind} {input}");
    }
}

#[test]
fn quoted_words_survive_posix_shell_splitting() {
    for kind in [
        ShellKind::Posix,
        ShellKind::Fish,
        ShellKind::Csh,
        ShellKind::Tcsh,
        ShellKind::Rc,
        ShellKind::Xonsh,
        ShellKind::Elvish,
    ] {
        for input in ["hello world", "a'b", "$HOME", "line1\nline2", ""] {
            let quoted = kind.try_quote(input).unwrap();
            assert_eq!(
                shlex::split(&quoted),
                Some(vec![input.to_string()]),
                "{kind} {input:?}"
            );
        }
    }
}

#[test]
fn a_command_line_is_split_into_words() {
    for (input, expected) in [
        ("a b c", Some(&["a", "b", "c"][..])),
        ("'a b' c", Some(&["a b", "c"][..])),
        ("\"a b\" c", Some(&["a b", "c"][..])),
        ("a\\ b", Some(&["a b"][..])),
        ("a\tb\nc", Some(&["a", "b", "c"][..])),
        ("", Some(&[][..])),
        ("'unclosed", None),
    ] {
        let words = ShellKind::Posix.split(input);
        let words = words
            .as_ref()
            .map(|words| words.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(words.as_deref(), expected, "{input:?}");
    }
}

#[test]
fn the_builder_quotes_arguments_for_its_shell() {
    let build = |program: &str, is_windows, arguments: &[&str]| {
        let arguments: Vec<String> = arguments.iter().map(|a| a.to_string()).collect();
        ShellBuilder::new(&Shell::Program(program.into()), is_windows)
            .build(Some("echo".into()), &arguments)
            .1
    };
    assert_eq!(build("sh", false, &[]), ["-i", "-c", "echo"]);
    assert_eq!(
        build("fish", false, &["hello world"]),
        ["-i", "-c", "echo 'hello world'"]
    );
    assert_eq!(
        build("powershell", true, &["hello world"]),
        ["-C", "echo 'hello world'"]
    );
    assert_eq!(
        build("cmd", true, &["hello world"]),
        ["/S", "/C", "\"echo ^\"hello world^\"\""]
    );
}

#[test]
fn the_builder_can_keep_arguments_as_they_are() {
    let builder = ShellBuilder::new(&Shell::Program("sh".into()), false).non_interactive();
    let (_, arguments) = builder.build_no_quote(Some("echo".into()), &[String::from("a b")]);
    assert_eq!(arguments, ["-c", "echo a b"]);
}

#[test]
fn without_a_command_the_builder_starts_the_shell_with_its_own_arguments() {
    let shell = Shell::WithArguments {
        program: String::from("sh"),
        args: vec![String::from("--login")],
        title_override: None,
    };
    let (program, arguments) =
        ShellBuilder::new(&shell, false).build(None, &[String::from("ignored")]);
    assert_eq!(program, "sh");
    assert_eq!(arguments, ["--login"]);
}

#[test]
fn the_builder_makes_a_process_command() {
    let command = ShellBuilder::new(&Shell::Program("sh".into()), false)
        .non_interactive()
        .build_std_command(Some("echo".into()), &[]);
    assert_eq!(command.get_program(), OsStr::new("sh"));
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["-c", "echo"]);
}

#[test]
fn the_command_label_shows_what_will_run() {
    for (program, interactive, command, expected) in [
        ("sh", true, "  ", "sh"),
        ("sh", true, "echo hi", "sh -i -c 'echo hi'"),
        ("sh", false, "echo hi", "sh -c 'echo hi'"),
        ("pwsh", true, "echo hi", "pwsh -C 'echo hi'"),
        ("cmd", true, "echo hi", "cmd /C \"echo hi\""),
    ] {
        let builder = ShellBuilder::new(&Shell::Program(program.into()), program == "cmd");
        let builder = if interactive {
            builder
        } else {
            builder.non_interactive()
        };
        assert_eq!(builder.command_label(command), expected, "{program}");
    }
}

#[test]
fn a_configured_shell_tells_its_program_arguments_and_kind() {
    let with_arguments = Shell::WithArguments {
        program: String::from("pwsh"),
        args: vec![String::from("-NoProfile")],
        title_override: None,
    };
    for (shell, program, arguments, kind) in [
        (
            Shell::Program(String::from("fish")),
            "fish",
            &[][..],
            ShellKind::Fish,
        ),
        (with_arguments, "pwsh", &["-NoProfile"][..], ShellKind::Pwsh),
    ] {
        assert_eq!(shell.program(), program);
        let (run, run_arguments) = shell.program_and_args();
        assert_eq!(run, program);
        assert_eq!(run_arguments, arguments);
        assert_eq!(shell.shell_kind(false), kind);
    }
    if cfg!(unix) {
        assert_eq!(crate::shell::get_default_system_shell(), "/bin/sh");
    }
}

#[test]
fn each_shell_has_its_own_words_to_activate_and_to_clear() {
    for (kind, activate, clear) in [
        (ShellKind::Posix, "source", "clear"),
        (ShellKind::Fish, "source", "clear"),
        (ShellKind::Nushell, "overlay use", "clear"),
        (ShellKind::Pwsh, ".", "clear"),
        (ShellKind::Cmd, "", "cls"),
    ] {
        assert_eq!(kind.activate_keyword(), activate, "{kind}");
        assert_eq!(kind.clear_screen_command(), clear, "{kind}");
    }
}
