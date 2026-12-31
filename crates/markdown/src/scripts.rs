//! Raised and lowered text in an answer. A run of text has no size or baseline of its own, so it
//! is drawn with the characters Unicode has for it, and, where one is missing, as `x^(ab)` or
//! `x_(ab)`, which still says what was meant.

use std::{borrow::Cow, ops::Range};

use crate::parser::{MarkdownEvent, MarkdownTag, MarkdownTagEnd};

type Events = Vec<(Range<usize>, MarkdownEvent)>;

#[derive(Clone, Copy)]
enum Script {
    Raised,
    Lowered,
}

impl Script {
    fn of_html(name: &str) -> Self {
        if name == "sup" {
            Self::Raised
        } else {
            Self::Lowered
        }
    }

    fn opening(self) -> &'static str {
        match self {
            Self::Raised => "^(",
            Self::Lowered => "_(",
        }
    }

    fn character(self, character: char) -> Option<char> {
        const PLAIN: &str = "0123456789+-−=()";
        const RAISED_PLAIN: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁻⁼⁽⁾";
        const LOWERED_PLAIN: &str = "₀₁₂₃₄₅₆₇₈₉₊₋₋₌₍₎";
        const RAISED: (&str, &str) = ("abcdefghijklmnoprstuvwxyz", "ᵃᵇᶜᵈᵉᶠᵍʰⁱʲᵏˡᵐⁿᵒᵖʳˢᵗᵘᵛʷˣʸᶻ");
        const LOWERED: (&str, &str) = ("aehijklmnoprstuvx", "ₐₑₕᵢⱼₖₗₘₙₒₚᵣₛₜᵤᵥₓ");

        let (plain, (letters, small)) = match self {
            Self::Raised => (RAISED_PLAIN, RAISED),
            Self::Lowered => (LOWERED_PLAIN, LOWERED),
        };
        PLAIN
            .chars()
            .zip(plain.chars())
            .chain(letters.chars().zip(small.chars()))
            .find_map(|(from, to)| (from == character).then_some(to))
    }

    /// `text` with every character raised or lowered, if each of them can be.
    fn converted(self, text: &str) -> Option<String> {
        text.chars()
            .map(|character| self.character(character))
            .collect()
    }
}

/// Draws the raised and lowered text of `events`.
pub(crate) fn draw_scripts(events: Events, source: &str) -> Events {
    let is_script = |event: &MarkdownEvent| {
        matches!(
            event,
            MarkdownEvent::Start(MarkdownTag::Superscript | MarkdownTag::Subscript)
        )
    };
    if !events.iter().any(|(_, event)| is_script(event)) {
        return events;
    }
    let mut drawn = Vec::with_capacity(events.len());
    let mut events = events.into_iter();
    while let Some((range, event)) = events.next() {
        let script = match event {
            MarkdownEvent::Start(MarkdownTag::Superscript) => Script::Raised,
            MarkdownEvent::Start(MarkdownTag::Subscript) => Script::Lowered,
            _ => {
                drawn.push((range, event));
                continue;
            }
        };
        let mut inner = Vec::new();
        let mut depth = 0usize;
        let mut end = None;
        for (range, event) in events.by_ref() {
            match event {
                MarkdownEvent::End(MarkdownTagEnd::Superscript | MarkdownTagEnd::Subscript)
                    if depth == 0 =>
                {
                    end = Some((range, event));
                    break;
                }
                MarkdownEvent::Start(_) => depth += 1,
                MarkdownEvent::End(_) => depth = depth.saturating_sub(1),
                _ => {}
            }
            inner.push((range, event));
        }
        let inner = draw_scripts(inner, source);
        drawn.push((range, event));
        draw_element(script, inner, source, &mut drawn);
        drawn.extend(end);
    }
    drawn
}

/// Adds what stands between the tags of a raised or lowered element. What is added beside it has
/// an empty range, so that the element's Markdown stays what a selection of it copies.
fn draw_element(script: Script, inner: Events, source: &str, drawn: &mut Events) {
    let Some(content) = inner
        .first()
        .zip(inner.last())
        .map(|(first, last)| first.0.start..last.0.end)
    else {
        return;
    };
    let is_convertible = inner.iter().all(|(range, event)| {
        matches!(event, MarkdownEvent::Text)
            && source
                .get(range.clone())
                .is_some_and(|text| script.converted(text).is_some())
    });
    let added = |at: usize, text: &str| (at..at, MarkdownEvent::SubstitutedText(text.to_string()));
    if !is_convertible {
        drawn.push(added(content.start, script.opening()));
        drawn.extend(inner);
        drawn.push(added(content.end, ")"));
        return;
    }
    // One event for each character, so that every offset in the source has its place.
    for (range, _) in inner {
        if let Some(text) = source.get(range.clone()) {
            for (offset, character) in text.char_indices() {
                let start = range.start.saturating_add(offset);
                if let Some(small) = script.character(character) {
                    let text = MarkdownEvent::SubstitutedText(small.to_string());
                    drawn.push((start..start.saturating_add(character.len_utf8()), text));
                }
            }
        }
    }
    drawn.push(added(content.end, ""));
}

/// The same for a block of HTML, whose renderer reads no tags of this kind.
pub(crate) fn in_html(html: &str) -> Cow<'_, str> {
    let mut read = Cow::Borrowed(html);
    for name in ["sup", "sub"] {
        let (open, close) = (format!("<{name}>"), format!("</{name}>"));
        while let Some((before, rest)) = read.split_once(&open)
            && let Some((text, after)) = rest.split_once(&close)
        {
            let script = Script::of_html(name);
            let small = script
                .converted(text)
                .unwrap_or_else(|| format!("{}{text})", script.opening()));
            read = format!("{before}{small}{after}").into();
        }
    }
    read
}

#[cfg(test)]
mod tests;
