use agent_client_protocol_schema::v1::ToolCallContent;
use gpui::SharedString;

use super::{AgentImage, text_of};

pub(super) fn output_of(content: &[ToolCallContent]) -> Option<SharedString> {
    let text = content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Content(content) => text_of(&content.content),
            _ => None,
        })
        .map(|text| without_code_fence(&text).to_string())
        .collect::<Vec<_>>()
        .join("\n");
    (!text.trim().is_empty()).then(|| text.into())
}

pub(super) fn images_of(content: &[ToolCallContent], known: &[AgentImage]) -> Vec<AgentImage> {
    content
        .iter()
        .filter_map(|content| match content {
            ToolCallContent::Content(content) => AgentImage::of(&content.content, known),
            _ => None,
        })
        .collect()
}

/// The line to open a tool's file at. It is only used for a tool that is about one file.
pub(super) fn line_of(
    locations: &[agent_client_protocol_schema::v1::ToolCallLocation],
) -> Option<u32> {
    locations.iter().find_map(|location| location.line)
}

pub(crate) use code_fence::{trim_newline, without_code_fence};

mod code_fence;
