use super::{CodeFence, parse_code_fence};

fn starts_with_thematic_break(text: &str) -> bool {
    let Some(line) = text.lines().find(|line| !line.trim().is_empty()) else {
        return false;
    };
    let trimmed = line.trim_end();
    let trimmed = trimmed.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let mut marker = None;
    let mut count = 0;
    for ch in trimmed.chars() {
        match ch {
            ' ' | '\t' => continue,
            '-' | '*' | '_' => {
                if marker.is_some_and(|marker| marker != ch) {
                    return false;
                }
                marker = Some(ch);
                count += 1;
            }
            _ => return false,
        }
    }
    count >= 3
}

pub(super) fn insert_hover_type_separator(markdown: String) -> String {
    let mut open_fence: Option<CodeFence> = None;
    let mut last_fence_end: Option<usize> = None;
    let mut offset = 0;
    for line in markdown.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some(open) = &open_fence {
            if let Some(fence) = parse_code_fence(trimmed)
                && fence.fence_char == open.fence_char
                && fence.len >= open.len
                && !fence.has_info
            {
                open_fence = None;
                offset += line.len();
                last_fence_end = Some(offset);
                continue;
            }
        } else if !trimmed.trim().is_empty() {
            if let Some(fence) = parse_code_fence(trimmed) {
                open_fence = Some(fence);
            } else {
                break;
            }
        }
        offset += line.len();
    }
    let Some(boundary) = last_fence_end else {
        return markdown;
    };
    if open_fence.is_some() {
        return markdown;
    }
    let rest = markdown[boundary..].trim_start_matches(['\r', '\n']);
    if rest.trim().is_empty() || starts_with_thematic_break(rest) {
        return markdown;
    }
    let head = markdown[..boundary].trim_end();
    format!("{head}\n\n---\n\n{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hover_type_separator_splits_leading_code_block_from_docs() {
        let markdown = "```rust\nfn sample() {}\n```\n\nDocumentation".to_string();
        assert_eq!(
            insert_hover_type_separator(markdown),
            "```rust\nfn sample() {}\n```\n\n---\n\nDocumentation"
        );
    }

    #[test]
    fn test_hover_type_separator_leaves_plain_markdown_alone() {
        let markdown = "Documentation only.".to_string();
        assert_eq!(insert_hover_type_separator(markdown.clone()), markdown);
        let code_only = "```rust\nfn sample() {}\n```\n".to_string();
        assert_eq!(insert_hover_type_separator(code_only.clone()), code_only);
    }

    #[test]
    fn test_hover_type_separator_skips_all_leading_fences() {
        let markdown =
            "```typescript\nsrc/app.ts\n```\n\n```typescript\nfunction f(): void\n```\n\nDocs."
                .to_string();
        assert_eq!(
            insert_hover_type_separator(markdown),
            "```typescript\nsrc/app.ts\n```\n\n```typescript\nfunction f(): void\n```\n\n---\n\nDocs."
        );
    }

    #[test]
    fn test_hover_type_separator_keeps_an_existing_rule() {
        let markdown = "```rust\nfn a() {}\n```\n\n---\n\nDocs.".to_string();
        assert_eq!(insert_hover_type_separator(markdown.clone()), markdown);
    }
}
