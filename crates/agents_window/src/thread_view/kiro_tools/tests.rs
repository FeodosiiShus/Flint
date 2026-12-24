use std::path::PathBuf;

use serde_json::json;

use super::*;
use crate::thread::{ComputedDiff, FileDiff};

fn blank_tool(kind: ToolKind, status: ToolCallStatus) -> ToolEntry {
    ToolEntry {
        id: "k".into(),
        title: String::new().into(),
        kind,
        status,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output: None,
        raw_input: None,
        tool_name: None,
        failure: None,
        readings: Default::default(),
    }
}

#[test]
fn kiro_fallback_ran_run_command_done() {
    let mut tool = blank_tool(ToolKind::Execute, ToolCallStatus::Completed);
    tool.title = "run command".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Ran command");
}

#[test]
fn kiro_fallback_run_command_running() {
    let mut tool = blank_tool(ToolKind::Execute, ToolCallStatus::InProgress);
    tool.title = "run command".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Running command");
}

#[test]
fn kiro_fallback_read_file_done() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    tool.title = "Read file".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Read file");
}

#[test]
fn kiro_fallback_read_file_running() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::InProgress);
    tool.title = "read file".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Reading file");
}

#[test]
fn kiro_fallback_write_file_done() {
    let mut tool = blank_tool(ToolKind::Edit, ToolCallStatus::Completed);
    tool.title = "Write file".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Wrote file");
}

#[test]
fn kiro_fallback_write_file_running() {
    let mut tool = blank_tool(ToolKind::Edit, ToolCallStatus::Pending);
    tool.title = "write file".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Writing file");
}

#[test]
fn kiro_fallback_edit_file_done() {
    let mut tool = blank_tool(ToolKind::Edit, ToolCallStatus::Completed);
    tool.title = "Edit file".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Edited file");
}

#[test]
fn kiro_fallback_edit_file_running() {
    let mut tool = blank_tool(ToolKind::Edit, ToolCallStatus::InProgress);
    tool.title = "edit file".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Editing file");
}

#[test]
fn kiro_fallback_unknown_title_stays() {
    let mut tool = blank_tool(ToolKind::Other, ToolCallStatus::Completed);
    tool.title = "Do something".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Do something");
}

#[test]
fn kiro_fallback_failed_command_counts_as_done() {
    let mut tool = blank_tool(ToolKind::Execute, ToolCallStatus::Failed);
    tool.title = "ran run command".into();
    assert_eq!(kiro_fallback_label(&tool).as_ref(), "Ran command");
}

#[test]
fn kiro_parsed_none_stays_none() {
    assert_eq!(kiro_parsed(None), None);
}

#[test]
fn kiro_parsed_null_is_none() {
    assert_eq!(kiro_parsed(Some(&Value::Null)), None);
}

#[test]
fn kiro_parsed_plain_string() {
    assert_eq!(
        kiro_parsed(Some(&Value::String("hello".into()))),
        Some(Value::String("hello".into()))
    );
}

#[test]
fn kiro_parsed_json_object_string() {
    assert_eq!(
        kiro_parsed(Some(&Value::String("  {\"a\":1} ".into()))),
        Some(json!({"a": 1}))
    );
}

#[test]
fn kiro_parsed_json_array_string() {
    assert_eq!(
        kiro_parsed(Some(&Value::String("[1,2]".into()))),
        Some(json!([1, 2]))
    );
}

#[test]
fn kiro_parsed_malformed_object_string_is_kept() {
    let text = "{not json";
    assert_eq!(
        kiro_parsed(Some(&Value::String(text.into()))),
        Some(Value::String(text.into()))
    );
}

#[test]
fn kiro_parsed_passes_through_other_json() {
    let value = json!({"x": true});
    assert_eq!(kiro_parsed(Some(&value)), Some(value));
}

#[test]
fn kiro_value_text_finds_first_non_empty_string() {
    let value = json!({"a": "", "b": "second", "c": "third"});
    assert_eq!(
        kiro_value_text(&value, &["a", "b", "c"]).as_deref(),
        Some("second")
    );
}

#[test]
fn kiro_value_text_skips_null_fields() {
    let value = json!({"a": null, "b": "ok"});
    assert_eq!(kiro_value_text(&value, &["a", "b"]).as_deref(), Some("ok"));
}

#[test]
fn kiro_value_text_reads_nested_text() {
    let value = json!({"out": {"text": "nested text", "output": "other"}});
    assert_eq!(
        kiro_value_text(&value, &["out"]).as_deref(),
        Some("nested text")
    );
}

#[test]
fn kiro_value_text_reads_nested_output_when_text_missing() {
    let value = json!({"out": {"output": "nested out"}});
    assert_eq!(
        kiro_value_text(&value, &["out"]).as_deref(),
        Some("nested out")
    );
}

#[test]
fn kiro_value_text_stringifies_object_without_text() {
    let value = json!({"out": {"x": 1}});
    assert_eq!(
        kiro_value_text(&value, &["out"]).as_deref(),
        Some("{\"x\":1}")
    );
}

#[test]
fn kiro_value_text_number_is_stringified() {
    let value = json!({"n": 42});
    assert_eq!(kiro_value_text(&value, &["n"]).as_deref(), Some("42"));
}

#[test]
fn kiro_value_text_missing_is_none() {
    let value = json!({"a": "x"});
    assert_eq!(kiro_value_text(&value, &["b"]), None);
}

#[test]
fn kiro_number_reads_u64() {
    let value = json!({"n": 7});
    assert_eq!(kiro_number(&value, &["n"]), Some(7));
}

#[test]
fn kiro_number_reads_positive_i64() {
    let value = json!({"n": 12});
    assert_eq!(kiro_number(&value, &["n"]), Some(12));
}

#[test]
fn kiro_number_rejects_negative_integer() {
    let value = json!({"n": -1});
    assert_eq!(kiro_number(&value, &["n"]), None);
}

#[test]
fn kiro_number_rounds_positive_float() {
    let value = json!({"n": 3.6});
    assert_eq!(kiro_number(&value, &["n"]), Some(4));
}

#[test]
fn kiro_number_rejects_negative_float() {
    let value = json!({"n": -0.5});
    assert_eq!(kiro_number(&value, &["n"]), None);
}

#[test]
fn kiro_number_ignores_strings() {
    let value = json!({"n": "7"});
    assert_eq!(kiro_number(&value, &["n"]), None);
}

#[test]
fn kiro_number_falls_back_to_later_key() {
    let value = json!({"a": "x", "b": 9});
    assert_eq!(kiro_number(&value, &["a", "b"]), Some(9));
}

#[test]
fn clean_kiro_command_output_removes_output_headers() {
    assert_eq!(
        clean_kiro_command_output("Output:\nhello\noutput\nworld"),
        "hello\nworld"
    );
}

#[test]
fn clean_kiro_command_output_removes_exit_code_lines() {
    assert_eq!(clean_kiro_command_output("Exit Code: 0\nresult"), "result");
    assert_eq!(clean_kiro_command_output("result\nExit code: 2"), "result");
}

#[test]
fn clean_kiro_command_output_trims_blank_edges() {
    assert_eq!(clean_kiro_command_output("\n\n  text\n\n\n"), "  text");
}

#[test]
fn clean_kiro_command_output_keeps_inner_blank_lines() {
    assert_eq!(clean_kiro_command_output("a\n\nb"), "a\n\nb");
}

#[test]
fn clean_kiro_command_output_empty_stays_empty() {
    assert_eq!(clean_kiro_command_output(""), "");
    assert_eq!(clean_kiro_command_output("\n\n"), "");
}

#[test]
fn clean_kiro_command_output_plain_text_unchanged() {
    assert_eq!(clean_kiro_command_output("one\ntwo"), "one\ntwo");
}

#[test]
fn kiro_exit_code_reads_camel_case() {
    let mut tool = blank_tool(ToolKind::Execute, ToolCallStatus::Failed);
    tool.raw_output = Some(json!({"exitCode": 3}));
    assert_eq!(kiro_exit_code(&tool), Some(3));
}

#[test]
fn kiro_exit_code_reads_snake_case() {
    let mut tool = blank_tool(ToolKind::Execute, ToolCallStatus::Failed);
    tool.raw_output = Some(json!({"exit_code": 2}));
    assert_eq!(kiro_exit_code(&tool), Some(2));
}

#[test]
fn kiro_exit_code_rejects_negative() {
    let mut tool = blank_tool(ToolKind::Execute, ToolCallStatus::Failed);
    tool.raw_output = Some(json!({"exitCode": -1}));
    assert_eq!(kiro_exit_code(&tool), None);
}

#[test]
fn kiro_exit_code_ignores_non_object_output() {
    let mut tool = blank_tool(ToolKind::Execute, ToolCallStatus::Failed);
    tool.raw_output = Some(json!("exit 1"));
    assert_eq!(kiro_exit_code(&tool), None);
}

#[test]
fn kiro_exit_code_missing_raw_output_is_none() {
    let tool = blank_tool(ToolKind::Execute, ToolCallStatus::Failed);
    assert_eq!(kiro_exit_code(&tool), None);
}

#[test]
fn extract_kiro_file_content_reads_tagged_body() {
    assert_eq!(
        extract_kiro_file_content("prefix <content>hello\nworld</content> suffix").as_deref(),
        Some("hello\nworld")
    );
}

#[test]
fn extract_kiro_file_content_trims_crlf_edges() {
    assert_eq!(
        extract_kiro_file_content("<content>\r\nline\r\n</content>").as_deref(),
        Some("line")
    );
}

#[test]
fn extract_kiro_file_content_without_close_takes_rest() {
    assert_eq!(
        extract_kiro_file_content("x<content>rest of text").as_deref(),
        Some("rest of text")
    );
}

#[test]
fn extract_kiro_file_content_without_open_is_none() {
    assert_eq!(extract_kiro_file_content("plain text"), None);
}

#[test]
fn extract_kiro_file_content_empty_tag_is_empty_string() {
    assert_eq!(
        extract_kiro_file_content("<content></content>").as_deref(),
        Some("")
    );
}

#[test]
fn extract_kiro_file_content_keeps_unicode() {
    assert_eq!(
        extract_kiro_file_content("<content>строка 1\nстрока 2</content>").as_deref(),
        Some("строка 1\nстрока 2")
    );
}

#[test]
fn kiro_read_lines_extracts_content_from_object_message() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    tool.raw_output = Some(json!({"message": "<content>a\nb</content>"}));
    assert_eq!(kiro_read_lines(&tool), ["a", "b"]);
}

#[test]
fn kiro_read_lines_falls_back_to_plain_lines() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    tool.output = Some("first\nsecond".into());
    assert_eq!(kiro_read_lines(&tool), ["first", "second"]);
}

#[test]
fn kiro_read_lines_skip_plain_json_candidates() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    tool.raw_output = Some(json!({"other": 1}));
    assert!(kiro_read_lines(&tool).is_empty());
}

#[test]
fn kiro_read_lines_empty_output_is_empty() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    tool.output = Some("   \n".into());
    assert!(kiro_read_lines(&tool).is_empty());
}

#[test]
fn kiro_read_lines_reads_json_string_candidate() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    tool.raw_output = Some(json!("one\ntwo"));
    assert_eq!(kiro_read_lines(&tool), ["one", "two"]);
}

#[test]
fn kiro_read_lines_prefers_content_tag_over_plain() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    tool.raw_output = Some(json!({"content": "<content>tagged</content>"}));
    tool.output = Some("plain".into());
    assert_eq!(kiro_read_lines(&tool), ["tagged"]);
}

#[test]
fn kiro_read_lines_object_output_key() {
    let mut tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    tool.raw_output = Some(json!({"output": "line1\nline2"}));
    assert_eq!(kiro_read_lines(&tool), ["line1", "line2"]);
}

#[test]
fn kiro_file_name_reads_plain_path() {
    assert_eq!(kiro_file_name("/a/b/main.rs"), "main.rs");
}

#[test]
fn kiro_file_name_strips_file_uri() {
    assert_eq!(kiro_file_name("file:///a/b/lib.rs"), "lib.rs");
}

#[test]
fn kiro_file_name_strips_query_and_fragment() {
    assert_eq!(kiro_file_name("/a/b/notes.md?x=1#top"), "notes.md");
}

#[test]
fn kiro_file_name_handles_trailing_separator() {
    assert_eq!(kiro_file_name("/a/b/folder/"), "folder");
}

#[test]
fn kiro_file_name_handles_windows_separator() {
    assert_eq!(kiro_file_name(r"C:\code\app\main.rs"), "main.rs");
}

#[test]
fn kiro_file_name_root_trims_to_empty() {
    assert_eq!(kiro_file_name("/"), "");
}

#[test]
fn kiro_file_name_unicode() {
    assert_eq!(kiro_file_name("/док/файл.md"), "файл.md");
}

#[test]
fn kiro_file_name_empty_is_empty() {
    assert_eq!(kiro_file_name(""), "");
}

#[test]
fn kiro_truncate_short_text_unchanged() {
    assert_eq!(kiro_truncate("hello", 10), "hello");
}

#[test]
fn kiro_truncate_exact_length_unchanged() {
    assert_eq!(kiro_truncate("hello", 5), "hello");
}

#[test]
fn kiro_truncate_long_text_adds_ellipsis() {
    assert_eq!(kiro_truncate("hello world", 5), "hell…");
}

#[test]
fn kiro_truncate_one_char_limit() {
    assert_eq!(kiro_truncate("hello", 1), "…");
}

#[test]
fn kiro_truncate_zero_limit_still_yields_ellipsis() {
    assert_eq!(kiro_truncate("hello", 0), "…");
}

#[test]
fn kiro_truncate_counts_unicode_chars() {
    assert_eq!(kiro_truncate("привет мир", 6), "приве…");
}

#[test]
fn kiro_truncate_emoji_not_split() {
    assert_eq!(kiro_truncate("a🎉b🎉c", 3), "a🎉…");
}

#[test]
fn kiro_range_summary_offset_and_limit() {
    assert_eq!(
        kiro_range_summary(&json!({"offset": 10, "limit": 5})).as_deref(),
        Some("lines 10-14")
    );
}

#[test]
fn kiro_range_summary_offset_only() {
    assert_eq!(
        kiro_range_summary(&json!({"offset": 3})).as_deref(),
        Some("from line 3")
    );
}

#[test]
fn kiro_range_summary_limit_one_is_singular() {
    assert_eq!(
        kiro_range_summary(&json!({"limit": 1})).as_deref(),
        Some("1 line")
    );
}

#[test]
fn kiro_range_summary_limit_many_is_plural() {
    assert_eq!(
        kiro_range_summary(&json!({"limit": 4})).as_deref(),
        Some("4 lines")
    );
}

#[test]
fn kiro_range_summary_zero_limit_with_offset_uses_from_line() {
    assert_eq!(
        kiro_range_summary(&json!({"offset": 2, "limit": 0})).as_deref(),
        Some("from line 2")
    );
}

#[test]
fn kiro_range_summary_no_range_is_none() {
    assert_eq!(kiro_range_summary(&json!({})), None);
}

#[test]
fn kiro_range_summary_saturates_large_offset() {
    assert_eq!(
        kiro_range_summary(&json!({"offset": u64::MAX, "limit": 2})).as_deref(),
        Some("lines 18446744073709551615-18446744073709551614")
    );
}

#[test]
fn kiro_line_count_summary_zero() {
    assert_eq!(kiro_line_count_summary(0).as_ref(), "0 lines");
}

#[test]
fn kiro_line_count_summary_one() {
    assert_eq!(kiro_line_count_summary(1).as_ref(), "1 line");
}

#[test]
fn kiro_line_count_summary_many() {
    assert_eq!(kiro_line_count_summary(25).as_ref(), "25 lines");
}

fn kiro_tool_input(input: Value) -> ToolEntry {
    let mut tool = blank_tool(ToolKind::Execute, ToolCallStatus::Completed);
    tool.raw_input = Some(input);
    tool
}

#[test]
fn kiro_tool_view_reads_simple_command() {
    let tool = kiro_tool_input(json!({"command": "ls -la"}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.kind, KiroToolKind::Command);
    assert_eq!(view.label.as_ref(), "$ ls -la");
    assert_eq!(view.command.as_deref(), Some("ls -la"));
    assert_eq!(view.summary, None);
}

#[test]
fn kiro_tool_view_command_label_uses_first_line() {
    let tool = kiro_tool_input(json!({"command": "first\nsecond"}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.label.as_ref(), "$ first");
    assert_eq!(view.command.as_deref(), Some("first\nsecond"));
}

#[test]
fn kiro_tool_view_command_is_trimmed() {
    let tool = kiro_tool_input(json!({"command": "  pnpm test  "}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.label.as_ref(), "$ pnpm test");
}

#[test]
fn kiro_tool_view_command_nonzero_exit_is_summary() {
    let mut tool = kiro_tool_input(json!({"command": "false"}));
    tool.status = ToolCallStatus::Failed;
    tool.raw_output = Some(json!({"exitCode": 2}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.summary.as_deref(), Some("exit 2"));
}

#[test]
fn kiro_tool_view_command_zero_exit_has_no_summary() {
    let mut tool = kiro_tool_input(json!({"command": "true"}));
    tool.raw_output = Some(json!({"exitCode": 0}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.summary, None);
}

#[test]
fn kiro_tool_view_command_output_from_raw() {
    let mut tool = kiro_tool_input(json!({"command": "echo hi"}));
    tool.raw_output = Some(json!({"output": "Output:\nhi\n"}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.output.as_deref(), Some("hi"));
}

#[test]
fn kiro_tool_view_command_output_falls_back_to_output_field() {
    let mut tool = kiro_tool_input(json!({"command": "echo hi"}));
    tool.output = Some("plain output".into());
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.output.as_deref(), Some("plain output"));
}

#[test]
fn kiro_tool_view_command_long_line_is_truncated() {
    let command = format!("echo {}", "x".repeat(150));
    let tool = kiro_tool_input(json!({"command": command}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert!(view.label.ends_with('…'), "{}", view.label);
    assert!(view.label.chars().count() <= 98);
}

#[test]
fn kiro_tool_view_read_by_kind() {
    let mut tool = kiro_tool_input(json!({"path": "/a/src/main.rs"}));
    tool.kind = ToolKind::Read;
    tool.raw_output = Some(json!({"content": "<content>fn main() {}</content>"}));
    let view = kiro_tool_view(&tool).expect("a read view");
    assert_eq!(view.kind, KiroToolKind::Read);
    assert_eq!(view.label.as_ref(), "Read main.rs");
    assert_eq!(view.lines, ["fn main() {}"]);
}

#[test]
fn kiro_tool_view_read_running_label() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.kind = ToolKind::Read;
    tool.status = ToolCallStatus::InProgress;
    let view = kiro_tool_view(&tool).expect("a read view");
    assert_eq!(view.label.as_ref(), "Reading x.rs");
}

#[test]
fn kiro_tool_view_read_offset_summary_and_line_start() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs", "offset": 5, "limit": 3}));
    tool.kind = ToolKind::Read;
    tool.output = Some("a\nb\nc".into());
    let view = kiro_tool_view(&tool).expect("a read view");
    assert_eq!(view.summary.as_deref(), Some("lines 5-7"));
    assert_eq!(view.line_start, 5);
}

#[test]
fn kiro_tool_view_read_offset_zero_clamps_to_one() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs", "offset": 0}));
    tool.kind = ToolKind::Read;
    tool.output = Some("a".into());
    let view = kiro_tool_view(&tool).expect("a read view");
    assert_eq!(view.line_start, 1);
}

#[test]
fn kiro_tool_view_write_with_text() {
    let mut tool = kiro_tool_input(json!({"path": "/a/new.txt", "text": "a\nb\nc"}));
    tool.tool_name = Some("write_file".into());
    let view = kiro_tool_view(&tool).expect("a write view");
    assert_eq!(view.kind, KiroToolKind::Write);
    assert_eq!(view.label.as_ref(), "Wrote new.txt");
    assert_eq!(view.summary.as_deref(), Some("3 lines"));
    assert_eq!(view.text.as_deref(), Some("a\nb\nc"));
}

#[test]
fn kiro_tool_view_write_running_label() {
    let mut tool = kiro_tool_input(json!({"path": "/a/new.txt", "text": "x"}));
    tool.tool_name = Some("write_file".into());
    tool.status = ToolCallStatus::InProgress;
    let view = kiro_tool_view(&tool).expect("a write view");
    assert_eq!(view.label.as_ref(), "Writing new.txt");
    assert_eq!(view.summary.as_deref(), Some("1 line"));
}

#[test]
fn kiro_tool_view_edit_with_diffs() {
    let mut tool = kiro_tool_input(json!({"path": "/a/main.rs"}));
    tool.kind = ToolKind::Edit;
    tool.diffs.push(ComputedDiff::new(FileDiff {
        path: PathBuf::from("/a/main.rs"),
        old_text: Some("a".into()),
        new_text: "b".into(),
    }));
    let view = kiro_tool_view(&tool).expect("an edit view");
    assert_eq!(view.kind, KiroToolKind::Edit);
    assert_eq!(view.label.as_ref(), "Edited main.rs");
}

#[test]
fn kiro_tool_view_edit_running_label() {
    let mut tool = kiro_tool_input(json!({"path": "/a/main.rs"}));
    tool.kind = ToolKind::Edit;
    tool.status = ToolCallStatus::InProgress;
    tool.diffs.push(ComputedDiff::new(FileDiff {
        path: PathBuf::from("/a/main.rs"),
        old_text: Some("a".into()),
        new_text: "b".into(),
    }));
    let view = kiro_tool_view(&tool).expect("an edit view");
    assert_eq!(view.kind, KiroToolKind::Edit);
    assert_eq!(view.label.as_ref(), "Editing main.rs");
}

#[test]
fn kiro_tool_view_new_file_diff_is_a_write() {
    let mut tool = kiro_tool_input(json!({"path": "/a/new.rs"}));
    tool.diffs.push(ComputedDiff::new(FileDiff {
        path: PathBuf::from("/a/new.rs"),
        old_text: None,
        new_text: "x".into(),
    }));
    let view = kiro_tool_view(&tool).expect("a write view");
    assert_eq!(view.kind, KiroToolKind::Write);
}

#[test]
fn kiro_tool_view_without_raw_input_is_none() {
    let tool = blank_tool(ToolKind::Read, ToolCallStatus::Completed);
    assert_eq!(kiro_tool_view(&tool), None);
}

#[test]
fn kiro_tool_view_non_object_input_is_none() {
    let tool = kiro_tool_input(json!([1, 2]));
    assert_eq!(kiro_tool_view(&tool), None);
}

#[test]
fn kiro_tool_view_missing_path_and_command_is_none() {
    let tool = kiro_tool_input(json!({"other": "x"}));
    assert_eq!(kiro_tool_view(&tool), None);
}

#[test]
fn kiro_tool_view_command_wins_over_path() {
    let tool = kiro_tool_input(json!({"command": "ls", "path": "/a/x.rs"}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.kind, KiroToolKind::Command);
}

#[test]
fn kiro_tool_view_write_content_key_used_when_text_missing() {
    let mut tool = kiro_tool_input(json!({"path": "/a/f.txt", "content": "one\ntwo"}));
    tool.tool_name = Some("create_file".into());
    let view = kiro_tool_view(&tool).expect("a write view");
    assert_eq!(view.text.as_deref(), Some("one\ntwo"));
    assert_eq!(view.kind, KiroToolKind::Write);
}

#[test]
fn kiro_tool_view_path_only_without_file_kind_is_none() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.kind = ToolKind::Other;
    assert_eq!(kiro_tool_view(&tool), None);
}

#[test]
fn kiro_tool_view_read_detected_from_tool_name() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.kind = ToolKind::Other;
    tool.tool_name = Some("read_file".into());
    let view = kiro_tool_view(&tool).expect("a read view");
    assert_eq!(view.kind, KiroToolKind::Read);
}

#[test]
fn kiro_tool_view_edit_detected_from_title() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.kind = ToolKind::Other;
    tool.title = "Edit file".into();
    tool.diffs.push(ComputedDiff::new(FileDiff {
        path: PathBuf::from("/a/x.rs"),
        old_text: Some("a".into()),
        new_text: "b".into(),
    }));
    let view = kiro_tool_view(&tool).expect("an edit view");
    assert_eq!(view.kind, KiroToolKind::Edit);
}

#[test]
fn kiro_tool_has_details_command_with_command_only() {
    let tool = kiro_tool_input(json!({"command": "ls"}));
    let view = kiro_tool_view(&tool).expect("a command view");
    assert!(kiro_tool_has_details(&view, &tool));
}

#[test]
fn kiro_tool_has_details_read_without_lines_is_false() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.kind = ToolKind::Read;
    let view = kiro_tool_view(&tool).expect("a read view");
    assert!(!kiro_tool_has_details(&view, &tool));
}

#[test]
fn kiro_tool_has_details_read_with_lines_is_true() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.kind = ToolKind::Read;
    tool.output = Some("line".into());
    let view = kiro_tool_view(&tool).expect("a read view");
    assert!(kiro_tool_has_details(&view, &tool));
}

#[test]
fn kiro_tool_has_details_write_with_text_is_true() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs", "text": "x"}));
    tool.tool_name = Some("write".into());
    let view = kiro_tool_view(&tool).expect("a write view");
    assert!(kiro_tool_has_details(&view, &tool));
}

#[test]
fn kiro_tool_has_details_write_without_any_body_is_false() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.tool_name = Some("write".into());
    let view = kiro_tool_view(&tool).expect("a write view");
    assert!(!kiro_tool_has_details(&view, &tool));
}

#[test]
fn kiro_tool_has_details_write_with_output_is_true() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.tool_name = Some("write".into());
    tool.output = Some("done".into());
    let view = kiro_tool_view(&tool).expect("a write view");
    assert!(kiro_tool_has_details(&view, &tool));
}

#[test]
fn kiro_tool_has_details_write_with_diff_is_true() {
    let mut tool = kiro_tool_input(json!({"path": "/a/x.rs"}));
    tool.tool_name = Some("write".into());
    tool.diffs.push(ComputedDiff::new(FileDiff {
        path: PathBuf::from("/a/x.rs"),
        old_text: Some("a".into()),
        new_text: "b".into(),
    }));
    let view = kiro_tool_view(&tool).expect("a write view");
    assert!(kiro_tool_has_details(&view, &tool));
}

#[test]
fn kiro_number_negative_integer_falls_back_to_later_key() {
    assert_eq!(kiro_number(&json!({"a": -1, "b": 5}), &["a", "b"]), Some(5));
}

#[test]
fn kiro_number_negative_float_falls_back_to_later_key() {
    assert_eq!(
        kiro_number(&json!({"a": -1.5, "b": 7}), &["a", "b"]),
        Some(7)
    );
}

#[test]
fn kiro_number_negative_integer_without_fallback_is_none() {
    assert_eq!(kiro_number(&json!({"a": -1}), &["a"]), None);
}

#[test]
fn kiro_range_summary_offset_zero_limit_starts_at_line_one() {
    assert_eq!(
        kiro_range_summary(&json!({"offset": 0, "limit": 3})).as_deref(),
        Some("lines 1-3")
    );
}

#[test]
fn kiro_range_summary_offset_zero_without_limit_starts_at_line_one() {
    assert_eq!(
        kiro_range_summary(&json!({"offset": 0})).as_deref(),
        Some("from line 1")
    );
}

#[test]
fn kiro_range_summary_offset_zero_with_zero_limit_starts_at_line_one() {
    assert_eq!(
        kiro_range_summary(&json!({"offset": 0, "limit": 0})).as_deref(),
        Some("from line 1")
    );
}

#[test]
fn kiro_tool_view_offset_zero_summary_matches_numbered_lines() {
    let tool = ToolEntry {
        id: "read-1".into(),
        title: "Read File".into(),
        kind: ToolKind::Read,
        status: ToolCallStatus::Completed,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: Some("first\nsecond".into()),
        raw_output: None,
        raw_input: Some(json!({"path": "/code/app/a.rs", "offset": 0, "limit": 2})),
        tool_name: Some("read_file".into()),
        failure: None,
        readings: Default::default(),
    };
    let view = kiro_tool_view(&tool).expect("a read view");
    assert_eq!(view.line_start, 1);
    assert_eq!(view.summary.as_deref(), Some("lines 1-2"));
}

#[test]
fn kiro_range_summary_positive_offset_is_unchanged() {
    assert_eq!(
        kiro_range_summary(&json!({"offset": 4, "limit": 2})).as_deref(),
        Some("lines 4-5")
    );
}

#[test]
fn kiro_tool_view_command_output_keeps_full_text() {
    let output = (0..500)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let tool = ToolEntry {
        id: "cmd-1".into(),
        title: "Run Command".into(),
        kind: ToolKind::Execute,
        status: ToolCallStatus::Completed,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output: Some(json!({"output": output, "exitCode": 0})),
        raw_input: Some(json!({"command": "run"})),
        tool_name: Some("run_command".into()),
        failure: None,
        readings: Default::default(),
    };
    let view = kiro_tool_view(&tool).expect("a command view");
    assert_eq!(view.kind, KiroToolKind::Command);
    let text = view.output.expect("output");
    assert!(text.starts_with("line 0\n"));
    assert!(text.ends_with("\nline 499"));
}

#[test]
fn failed_changes_do_not_claim_to_have_happened() {
    let view_label = |title: &str, raw_input: Value| {
        let mut tool = blank_tool(ToolKind::Edit, ToolCallStatus::Failed);
        tool.title = title.to_string().into();
        tool.raw_input = Some(raw_input);
        kiro_tool_view(&tool).expect("a view").label
    };
    assert_eq!(
        view_label(
            "Replace in File",
            json!({"path": "/code/app/sum.py", "oldStr": "a", "newStr": "b"})
        )
        .as_ref(),
        "Editing sum.py"
    );
    assert_eq!(
        view_label(
            "Write File",
            json!({"path": "/code/app/new.txt", "text": "red"})
        )
        .as_ref(),
        "Writing new.txt"
    );

    let mut unnamed = blank_tool(ToolKind::Edit, ToolCallStatus::Failed);
    unnamed.title = "Edit file".into();
    assert_eq!(kiro_fallback_label(&unnamed).as_ref(), "Editing file");

    let mut denied = blank_tool(ToolKind::Execute, ToolCallStatus::Failed);
    denied.title = "run command".into();
    denied.failure = Some(crate::thread::ToolFailure::Denied);
    assert_eq!(kiro_fallback_label(&denied).as_ref(), "Running command");
}
