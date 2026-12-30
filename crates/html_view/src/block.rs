//! Which fenced code block holds a page or picture that stands on its own.

use crate::{Page, sandbox};

/// Elements that only the outermost part of a page starts with.
const PAGE_ROOTS: [&str; 4] = ["html", "head", "body", "svg"];

/// The page of the code block that `markdown` starts with, at the beginning of the line of its
/// opening fence. `None` while it is still being written and for code that is only a part of a
/// page.
pub fn page_in_block(markdown: &str) -> Option<Page> {
    let (language, source) = fenced(markdown)?;
    let is_page = match language.as_str() {
        "html" | "htm" => is_html_page(&source),
        "svg" => first_tag(&source).is_some_and(|tag| tag == "svg"),
        _ => false,
    };
    is_page.then(|| Page {
        title: sandbox::title(&source).unwrap_or("Page").to_string().into(),
        source: source.into(),
    })
}

/// The language and the code of a closed fenced block.
fn fenced(markdown: &str) -> Option<(String, String)> {
    let mut lines = markdown.lines();
    let opening = lines.next()?;
    let fence_start = opening.find(['`', '~'])?;
    let (prefix, fence) = opening.split_at(fence_start);
    let marker = fence.chars().next()?;
    let length = fence.chars().take_while(|&next| next == marker).count();
    if length < 3 {
        return None;
    }
    let is_quoted = prefix.contains('>');
    let language = fence[length..]
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut code = Vec::new();
    for line in lines {
        // A quoted block ends with its quote.
        if is_quoted && !line.trim_start().starts_with('>') {
            return None;
        }
        let line = unquoted(line, is_quoted);
        let closing = line.trim();
        if closing.len() >= length && closing.chars().all(|next| next == marker) {
            return Some((language, code.join("\n")));
        }
        code.push(line);
    }
    None
}

/// `line` without the marks of the quote it stands in.
fn unquoted(line: &str, is_quoted: bool) -> &str {
    if !is_quoted {
        return line;
    }
    let mut rest = line;
    while let Some(inner) = rest.trim_start().strip_prefix('>') {
        rest = inner.strip_prefix(' ').unwrap_or(inner);
    }
    rest
}

/// What follows the comments and declarations a file may start with.
fn without_prologue(source: &str) -> &str {
    let mut rest = source.trim_start_matches('\u{feff}').trim_start();
    loop {
        let end = if rest.starts_with("<!--") {
            "-->"
        } else if rest.starts_with("<?") {
            "?>"
        } else {
            return rest;
        };
        match rest.split_once(end) {
            Some((_, after)) => rest = after.trim_start(),
            None => return rest,
        }
    }
}

fn first_tag(source: &str) -> Option<String> {
    let rest = without_prologue(source);
    let rest = match rest.get(..9) {
        Some(start) if start.eq_ignore_ascii_case("<!doctype") => {
            without_prologue(rest.split_once('>')?.1)
        }
        _ => rest,
    };
    let name = rest.strip_prefix('<')?;
    let end = name.find(|next: char| next.is_whitespace() || next == '>' || next == '/')?;
    Some(name[..end].to_ascii_lowercase())
}

fn is_html_page(source: &str) -> bool {
    let rest = without_prologue(source);
    if !rest.starts_with('<') {
        return false;
    }
    let lowercase = rest.to_ascii_lowercase();
    lowercase.starts_with("<!doctype html")
        || first_tag(rest).is_some_and(|tag| PAGE_ROOTS.contains(&tag.as_str()))
        || lowercase.contains("<style")
        || lowercase.contains("<script")
}
