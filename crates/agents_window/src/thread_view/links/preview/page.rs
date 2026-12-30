//! What the head of a page says about it: Open Graph, `<title>` and the meta description.

use std::cell::RefCell;

use gpui::SharedString;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, states::RawKind,
};

const MAX_CHARACTERS: usize = 300;

#[derive(Default, Debug, PartialEq)]
pub(super) struct Said {
    pub(super) title: SharedString,
    pub(super) site: SharedString,
    pub(super) description: SharedString,
    pub(super) picture: Option<String>,
}

#[derive(Default)]
struct Found {
    in_title: bool,
    title: String,
    og_title: Option<String>,
    og_site: Option<String>,
    og_description: Option<String>,
    description: Option<String>,
    picture: Option<String>,
}

impl Found {
    fn meta(&mut self, tag: &Tag) {
        let attribute = |name: &str| {
            tag.attrs
                .iter()
                .find(|attribute| &*attribute.name.local == name)
                .map(|attribute| attribute.value.to_string())
        };
        let Some(content) = attribute("content") else {
            return;
        };
        let field = match attribute("property")
            .or_else(|| attribute("name"))
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "og:title" => &mut self.og_title,
            "og:site_name" => &mut self.og_site,
            "og:description" => &mut self.og_description,
            "og:image" => &mut self.picture,
            "description" => &mut self.description,
            _ => return,
        };
        field.get_or_insert(content);
    }
}

#[derive(Default)]
struct Sink(RefCell<Found>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut found = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) => {
                let starts = tag.kind == TagKind::StartTag;
                match &*tag.name {
                    "title" => {
                        found.in_title = starts && found.title.is_empty();
                        if starts {
                            return TokenSinkResult::RawData(RawKind::Rcdata);
                        }
                    }
                    "meta" if starts => found.meta(&tag),
                    // What stands in a script or a style is no tag of the page.
                    "script" if starts => return TokenSinkResult::RawData(RawKind::ScriptData),
                    "style" if starts => return TokenSinkResult::RawData(RawKind::Rawtext),
                    _ => {}
                }
            }
            Token::CharacterTokens(text) if found.in_title => found.title.push_str(&text),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// One line of plain text: without control characters and those that turn the direction of
/// writing around, and not longer than a preview needs.
fn plain(text: &str) -> SharedString {
    let visible: String = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .filter(|character| !matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let words = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    words
        .chars()
        .take(MAX_CHARACTERS)
        .collect::<String>()
        .into()
}

pub(super) fn read(html: &str) -> Said {
    let tokenizer = Tokenizer::new(Sink::default(), Default::default());
    let input = BufferQueue::default();
    input.push_back(html.into());
    // The sink never asks the tokenizer to stop for a script to run.
    let _ran_to_the_end = tokenizer.feed(&input);
    tokenizer.end();
    let found = tokenizer.sink.0.take();
    Said {
        title: plain(found.og_title.as_deref().unwrap_or(&found.title)),
        site: plain(found.og_site.as_deref().unwrap_or_default()),
        description: plain(
            found
                .og_description
                .or(found.description)
                .as_deref()
                .unwrap_or_default(),
        ),
        picture: found.picture.filter(|picture| !picture.is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_of_a_page_is_read_as_plain_text() {
        for (html, title, description) in [
            (
                "<title> A &amp; <b>B</b>\n page </title>",
                "A & <b>B</b> page",
                "",
            ),
            (
                r#"<script>"<meta property='og:title' content='no'>"</script><title>Yes</title>"#,
                "Yes",
                "",
            ),
            (
                r#"<meta name="description" content="one"><meta property="og:description" content="two"><title>T</title>"#,
                "T",
                "two",
            ),
            ("<title>a\u{202e}b</title>", "ab", ""),
        ] {
            let said = read(html);
            assert_eq!(
                (&*said.title, &*said.description),
                (title, description),
                "{html}"
            );
        }
    }
}
