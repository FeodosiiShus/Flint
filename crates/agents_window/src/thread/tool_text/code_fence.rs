//! A code fence around a whole piece of text, and a trailing newline.

pub(crate) fn trim_newline(text: &str) -> String {
    text.strip_suffix('\n')
        .map(|text| text.strip_suffix('\r').unwrap_or(text))
        .unwrap_or(text)
        .to_string()
}

pub(crate) fn without_code_fence(text: &str) -> &str {
    let is_fence = |line: &str| line.starts_with("```");
    let trimmed = text.trim();
    let is_one_block = trimmed.lines().filter(|line| is_fence(line)).count() == 2
        && trimmed.lines().next().is_some_and(is_fence)
        && trimmed.lines().last().is_some_and(|line| line == "```");
    if !is_one_block {
        return text;
    }
    trimmed
        .split_once('\n')
        .and_then(|(_, rest)| rest.rsplit_once('\n').or(Some(("", rest))))
        .map_or(text, |(content, _)| content)
}
