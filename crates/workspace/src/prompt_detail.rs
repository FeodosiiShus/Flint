use gpui::App;
use settings::Settings as _;
use util::markdown::{MarkdownCodeBlock, MarkdownInlineCode, markdown_detail};

use crate::WorkspaceSettings;

pub fn code_block(tag: &str, code: &str, after: Option<&str>, cx: &App) -> String {
    if WorkspaceSettings::try_get(cx).is_some_and(|settings| settings.use_system_prompts) {
        joined(code, after)
    } else {
        markdown_detail(markdown(tag, code, after))
    }
}

/// A question that begins with a name: code in the app's own dialog, plain text in a system one,
/// which would show the backticks.
pub fn question_about(name: &str, question: &str, system_prompts: bool) -> String {
    if system_prompts {
        format!("{name} {question}")
    } else {
        markdown_detail(format!("{} {question}", MarkdownInlineCode(name)))
    }
}

fn joined(code: &str, after: Option<&str>) -> String {
    match after {
        Some(after) => format!("{code}\n\n{after}"),
        None => code.to_string(),
    }
}

fn markdown(tag: &str, code: &str, after: Option<&str>) -> String {
    let fenced = MarkdownCodeBlock { tag, text: code }.to_string();
    let fenced = fenced.strip_suffix('\n').unwrap_or(&fenced);
    joined(fenced, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_block_has_a_fence_longer_than_its_backticks() {
        assert_eq!(
            markdown("", "https://example.com/a", None),
            "```\nhttps://example.com/a\n```"
        );
        assert_eq!(
            markdown("", "https://example.com/a`b", None),
            "```\nhttps://example.com/a`b\n```"
        );
        assert_eq!(
            markdown("", "https://example.com/``", None),
            "```\nhttps://example.com/``\n```"
        );
        assert_eq!(
            markdown("", "https://example.com/```", None),
            "````\nhttps://example.com/```\n````"
        );
        assert_eq!(
            markdown("text", "a.txt\nb.txt", Some("This cannot be undone.")),
            "```text\na.txt\nb.txt\n```\n\nThis cannot be undone."
        );
    }
}
