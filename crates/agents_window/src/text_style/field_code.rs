use gpui::{App, TextStyleRefinement};

use super::AgentText;

pub(super) fn row_text_styles(text: &str, cx: &App) -> Vec<Option<TextStyleRefinement>> {
    if !text.contains(['`', '~']) {
        return Vec::new();
    }
    let code_style = AgentText::Code.refinement(cx);
    let message_style = AgentText::Message.refinement(cx);
    let mut code_rows = Vec::new();
    let mut has_code = false;
    let mut open_fence: Option<(u8, usize)> = None;
    for line in text.split('\n') {
        let trimmed = line.trim_end_matches([' ', '\t']);
        let fence = fence_marker(trimmed);
        let mut is_code = open_fence.is_some();
        match (open_fence, fence) {
            (Some((open_marker, open_len)), Some((marker, run, rest)))
                if marker == open_marker && run >= open_len && rest.trim().is_empty() =>
            {
                open_fence = None;
                is_code = true;
            }
            (None, Some((marker, run, rest))) if marker == b'~' || !rest.contains('`') => {
                open_fence = Some((marker, run));
                is_code = true;
            }
            _ => {}
        }
        has_code |= is_code;
        code_rows.push(is_code);
    }
    if !has_code {
        return Vec::new();
    }
    code_rows
        .into_iter()
        .map(|is_code| {
            Some(if is_code {
                code_style.clone()
            } else {
                message_style.clone()
            })
        })
        .collect()
}

fn fence_marker(line: &str) -> Option<(u8, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let line = &line[indent..];
    let bytes = line.as_bytes();
    let marker = *bytes.first()?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let run = bytes.iter().take_while(|&&byte| byte == marker).count();
    (run >= 3).then_some((marker, run, &line[run..]))
}
