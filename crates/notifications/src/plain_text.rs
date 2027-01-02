pub fn plain_text(markup: &str) -> String {
    let mut text = String::with_capacity(markup.len());
    let mut remaining = markup;
    while let Some(open) = remaining.find('<') {
        let Some((before, from_tag)) = remaining.split_at_checked(open) else {
            break;
        };
        text.push_str(before);
        let Some((tag, after_tag)) = from_tag
            .strip_prefix('<')
            .and_then(|rest| rest.split_once('>'))
        else {
            remaining = from_tag;
            break;
        };
        if tag.trim_end_matches('/').trim().eq_ignore_ascii_case("br") {
            text.push('\n');
        }
        remaining = after_tag;
    }
    text.push_str(remaining);
    text.lines().map(str::trim).collect::<Vec<_>>().join("\n")
}
