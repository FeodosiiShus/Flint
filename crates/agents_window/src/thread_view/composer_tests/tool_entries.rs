use super::*;

pub(super) fn tool_entry(
    id: &str,
    title: &str,
    kind: ToolKind,
    status: ToolCallStatus,
    tool_name: Option<&str>,
    raw_input: Option<Value>,
    raw_output: Option<Value>,
) -> ToolEntry {
    ToolEntry {
        id: id.to_string().into(),
        title: title.to_string().into(),
        kind,
        status,
        paths: Vec::new(),
        diffs: Vec::new(),
        output: None,
        raw_output,
        raw_input,
        tool_name: tool_name.map(|name| name.to_string().into()),
        ..crate::tests::simple_tool()
    }
}
