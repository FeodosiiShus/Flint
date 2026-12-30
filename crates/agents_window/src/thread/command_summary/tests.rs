use super::*;

fn assert_summaries(cases: &[(&str, &str)]) {
    for (command, expected) in cases {
        assert_eq!(
            command_summary(command, true).as_deref(),
            Some(*expected),
            "{command}"
        );
    }
}

fn assert_not_summarized(commands: &[&str]) {
    for command in commands {
        assert_eq!(command_summary(command, true), None, "{command}");
    }
}

#[test]
fn reading_names_each_file_once() {
    assert_summaries(&[
        ("cat src/a.rs src/b.rs", "Read a.rs, b.rs"),
        ("cat x/a.rs y/a.rs", "Read a.rs"),
        ("cat a b c d e", "Read a, b, c and 2 more"),
        ("head -n 20 src/a.rs", "Read a.rs"),
        ("tail -20 a.log", "Read a.log"),
        ("less a.rs && nl -w3 b.rs", "Read a.rs, b.rs"),
        ("bat --line-range 1:5 a.rs", "Read a.rs"),
        ("awk '/fn/ {print NR}' src/a.rs", "Read a.rs"),
        (
            "git show HEAD~1:crates/x/src/lib.rs | head -20",
            "Read lib.rs",
        ),
        ("/bin/cat < a.rs", "Read a.rs"),
    ]);
}

#[test]
fn a_range_of_lines_is_named_for_a_single_file() {
    assert_summaries(&[
        (
            "sed -n 195,332p src/thread_view/tool_body.rs",
            "Read tool_body.rs lines 195–332",
        ),
        ("sed -n '7p' a.rs", "Read a.rs line 7"),
        ("sed -n '/start/,/end/p' a.rs", "Read a.rs"),
        ("sed -n 1,5p a.rs; sed -n 9,12p a.rs", "Read a.rs"),
        ("sed -n 1,5p a.rs; sed -n 1,5p b.rs", "Read a.rs, b.rs"),
        ("sed -n 1,5p a.rs b.rs", "Read a.rs, b.rs"),
    ]);
}

#[test]
fn searching_shows_the_pattern_and_the_place() {
    assert_summaries(&[
        (
            r#"git grep -n "fn shown_output\|shown_output(" -- crates/x/src/thread_view"#,
            "Searched for “fn shown_output|shown_output(” in thread_view",
        ),
        ("grep -rn 'a;b|c' src/", "Searched for “a;b|c” in src"),
        (r#"rg -n "say \"hi\"" ."#, "Searched for “say \"hi\"”"),
        ("rg foo a b c", "Searched for “foo” in 3 places"),
        (
            "rg -g '*.rs' -e foo src/thread",
            "Searched for “foo” in thread",
        ),
        (
            "grep -rnA 3 --include=*.rs foo src",
            "Searched for “foo” in src",
        ),
        ("ag foo lib", "Searched for “foo” in lib"),
        ("fd -e rs omp src", "Searched for “omp” in src"),
        (
            "find crates -name '*.rs' -type f",
            "Searched for “*.rs” in crates",
        ),
        (r"grep a\ b x.rs", "Searched for “a b” in x.rs"),
        (
            "git -C /repo grep -n foo HEAD -- crates",
            "Searched for “foo” in crates",
        ),
    ]);
}

#[test]
fn a_long_pattern_is_cut_at_a_character() {
    let command = format!("grep '{}' src", "ы".repeat(80));
    assert_eq!(
        command_summary(&command, true),
        Some(format!("Searched for “{}…” in src", "ы".repeat(59)))
    );
}

#[test]
fn listing_and_git_are_named() {
    assert_summaries(&[
        ("ls -la crates/x/src/thread_view/", "Listed thread_view"),
        ("ls", "Listed files"),
        ("tree -L 2 src", "Listed src"),
        ("find src -maxdepth 1 -type f", "Listed src"),
        ("rg --files crates", "Listed crates"),
        ("git status --short", "Checked git status"),
        ("git --no-pager log --oneline -5", "Looked at the git log"),
        ("git diff --stat HEAD", "Looked at the git diff"),
        (
            "git status && git log -3; git diff",
            "Checked git status · Looked at the git log · Looked at the git diff",
        ),
    ]);
}

#[test]
fn kinds_join_and_equal_ones_merge() {
    assert_summaries(&[
        (
            "cat omp.rs; grep -rn 'fn read_tool' .",
            "Read omp.rs · Searched for “fn read_tool”",
        ),
        (
            "cat a.rs\nrg one src\ncat b.rs\nrg two",
            "Read a.rs, b.rs · Searched for “one” in src, “two”",
        ),
    ]);
}

#[test]
fn a_running_command_reads_in_the_present() {
    assert_eq!(
        command_summary("cat a; rg b; ls; git status; git log; git diff", false).as_deref(),
        Some(
            "Reading a · Searching for “b” · Listing files · Checking git status · \
             Looking at the git log · Looking at the git diff"
        )
    );
}

#[test]
fn preparation_and_filters_say_nothing() {
    assert_summaries(&[
        (
            "cd /repo && export A=1; set -e; B=2 C=3; true; sleep 2; echo ----; \
             echo \"=== a ===\"; echo; cat a || true",
            "Read a",
        ),
        (
            "cat a | sed -n 1,5p | head | tail | cut -c1 | sort | uniq | wc -l",
            "Read a",
        ),
        (
            "ls src | tr a b | awk '{print $1}' | grep x | jq . | cat | less | column",
            "Listed src",
        ),
        ("LANG=C ls src 2>/dev/null", "Listed src"),
        ("cat a 2>&1 >/dev/null &>/dev/null", "Read a"),
        ("# look\ncat a # the file\n", "Read a"),
        ("cat a |\n  grep x", "Read a"),
        ("cat \\\n  a b", "Read a, b"),
    ]);
}

#[test]
fn a_heredoc_body_is_not_a_command() {
    assert_summaries(&[
        ("cat a <<'E'\nrm -rf /\nE\nls src", "Read a · Listed src"),
        ("cat a <<-E | head\n\tpush\n\tE\ncat b", "Read a, b"),
    ]);
}

#[test]
fn what_is_not_recognized_is_not_summarized() {
    assert_not_summarized(&[
        "cargo check -p x",
        "cat a && git push",
        "python3 - <<'E'\nprint(1)\nE",
        "rm a",
        "echo hello && ls",
        "cd /repo",
        "",
        "cat",
        "cat \"$file\"",
        "out=$(cargo test); cat a",
        "cat a | xargs rm",
        "cat a | python3 -",
        "for f in *; do cat $f; done",
        "(cd x && ls)",
        "{ ls; }",
        "[[ -f a && -f b ]]",
        "sed 's/a/b/' a",
        "git show HEAD",
        "git commit -m 'cat a'",
    ]);
}

#[test]
fn a_statement_that_writes_is_never_a_read() {
    assert_not_summarized(&[
        "cat a > b",
        "cat a >> b",
        "cat a 2>errors.log",
        "cat a >& b",
        "cat a &> b",
        "cat <<'E' > a\ntext\nE",
        "ls | tee out",
        "cat a | sort -o a",
        "sed -i 's/a/b/' a",
        "sed -n -i.bak p a",
        "awk '{print $1 > \"out\"}' a",
        "find . -name '*.orig' -delete",
        r"find . -name x -exec rm {} \;",
        "fd x -x rm",
        "git diff --output=patch",
        "> a",
    ]);
}

#[test]
fn what_cannot_be_split_safely_is_not_summarized() {
    assert_not_summarized(&[
        "cat 'a",
        "cat \"a",
        "cat $(ls",
        "cat `ls",
        "cat a \\",
        "cat <<E\nbody",
        "cat <(ls)",
        "cat a >",
        "cat a |",
        "| cat a",
    ]);
}

#[test]
fn a_command_that_is_not_summarized_shows_its_first_telling_statement() {
    let cases = [
        ("cargo check -p x", "$ cargo check -p x"),
        ("cd x && cargo   test\n  ; git push", "$ cargo test +1 more"),
        (
            "git grep -n \"a\\|b\" -- dir; python3 - <<'E'\nimport os\nE",
            "$ git grep -n \"a\\|b\" -- dir +1 more",
        ),
        ("python3 - <<'E'\nprint(1)\nE", "$ python3 - <<'E'"),
        (
            "git commit -m \"$(cat <<'EOF'\nfix: it's (done)\nEOF\n)\" && git push",
            "$ git commit -m \"$(cat <<'EOF' +1 more",
        ),
        (
            "cd x && for f in a b; do echo $f; done",
            "$ for f in a b; do echo $f; done",
        ),
        ("echo 'unterminated\nrm a", "$ echo 'unterminated"),
        ("true", "$ true"),
        ("   ", "$ "),
    ];
    for (command, expected) in cases {
        assert_eq!(command_label(command, true), expected, "{command}");
    }
}

#[test]
fn a_long_statement_keeps_room_for_the_count() {
    let command = format!("echo {}; rm a", "x".repeat(150));
    assert_eq!(
        command_label(&command, true),
        format!("$ echo {}… +1 more", "x".repeat(90))
    );
}

#[test]
fn a_shell_wrapped_command_is_named_by_its_script() {
    let cases: &[(&str, &str)] = &[
        (
            "/bin/zsh -lc 'git diff -- README.md'",
            "git diff -- README.md",
        ),
        ("/bin/bash -c \"git status\"", "git status"),
        ("zsh -lc 'echo it'\\''s done'", "echo it's done"),
        ("/bin/sh -c 'echo \"a b\"'", "echo \"a b\""),
        ("/usr/bin/bash -cl 'ls -la'", "ls -la"),
        ("/bin/zsh -lc \"echo \\\"hi\\\"\"", "echo \"hi\""),
    ];
    for (wrapped, script) in cases {
        assert_eq!(
            command_label(wrapped, true),
            command_label(script, true),
            "{wrapped}"
        );
    }
}

#[test]
fn cutting_counts_characters() {
    let cases = [
        ("hello", 10, "hello"),
        ("hello", 5, "hello"),
        ("hello world", 5, "hell…"),
        ("hello", 1, "…"),
        ("hello", 0, "…"),
        ("привет мир", 6, "приве…"),
        ("a🎉b🎉c", 3, "a🎉…"),
    ];
    for (text, max_chars, expected) in cases {
        assert_eq!(cut_to(text.to_string(), max_chars), expected, "{text}");
    }
}
