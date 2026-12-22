use super::*;
use serde_json::json;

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
