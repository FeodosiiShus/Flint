//! Which words of a prompt are addresses, and which may name a file.

use std::{
    ops::Range,
    path::{Component, Path, PathBuf},
};

use linkify::{LinkFinder, LinkKind};
use message_code_blocks as code_blocks;

use crate::thread_view::links::{self, LinkTarget};

#[derive(Clone)]
pub(super) struct Link {
    pub(super) range: Range<usize>,
    /// Where it leads: an address with its scheme, or a path as it is written.
    pub(super) target: String,
}

/// A word that is a link if there is such a file.
pub(super) struct Candidate {
    range: Range<usize>,
    /// The word as it stands in the text.
    pub(super) written: String,
    path: String,
    pub(super) is_mention: bool,
}

impl Candidate {
    pub(super) fn into_link(self) -> Link {
        Link {
            range: self.range,
            target: self.path,
        }
    }

    /// The file it names, if that is in `root`.
    pub(super) fn path_within(&self, root: &Path) -> Option<PathBuf> {
        match links::link_target(&self.path, root)? {
            LinkTarget::File(file) => (file.path.starts_with(root)
                && !file
                    .path
                    .components()
                    .any(|part| part == Component::ParentDir))
            .then_some(file.path),
            LinkTarget::Web(_) => None,
        }
    }
}

/// The address in `word`, with the scheme it is followed by. A bare word with a dot is more
/// often a file than a site, so without a scheme only `www.` and mail addresses count.
fn address(kind: &LinkKind, word: &str) -> Option<String> {
    if *kind == LinkKind::Email {
        return Some(format!("mailto:{word}"));
    }
    if word.contains("://") || word.starts_with("mailto:") {
        return Some(word.to_string());
    }
    word.get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("www."))
        .then(|| format!("https://{word}"))
}

fn addresses(text: &str) -> impl Iterator<Item = Link> {
    let mut finder = LinkFinder::new();
    finder.url_must_have_scheme(false);
    finder
        .links(text)
        .filter_map(|link| {
            Some(Link {
                range: link.start()..link.end(),
                target: address(link.kind(), link.as_str())?,
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
}

/// `text` as an address, if it is nothing else.
pub(super) fn whole_address(text: &str) -> Option<String> {
    let text = text.trim();
    addresses(text)
        .find(|link| link.range == (0..text.len()))
        .map(|link| link.target)
}

/// Whether the selected `words` can become the words of a link.
pub(super) fn can_name_a_link(words: &str) -> bool {
    !words.trim().is_empty()
        && !words.contains(['\n', '[', ']'])
        && addresses(words).next().is_none()
}

const OPENING: [char; 7] = ['(', '[', '{', '<', '"', '\'', '`'];
const CLOSING: [char; 12] = [')', ']', '}', '>', '"', '\'', '`', '.', ',', ':', ';', '!'];

/// The words of `text`, a quoted mention with its spaces as one.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    let mut quote = None;
    for (offset, character) in text.char_indices() {
        if let Some(open) = quote {
            if character == open {
                quote = None;
            } else if character == '\n' {
                quote = None;
                words.extend(start.take().map(|start| start..offset));
            }
        } else if character.is_whitespace() {
            words.extend(start.take().map(|start| start..offset));
        } else {
            if matches!(character, '"' | '\'') && text[..offset].ends_with('@') {
                quote = Some(character);
            }
            start.get_or_insert(offset);
        }
    }
    words.extend(start.map(|start| start..text.len()));
    words
}

/// `word` of `text` without the brackets, quotes and punctuation around it, as a candidate.
fn candidate(text: &str, word: Range<usize>) -> Option<Candidate> {
    let whole = text.get(word.clone())?;
    let trimmed = whole.trim_start_matches(OPENING);
    let start = word.start + whole.len() - trimmed.len();
    let mention = trimmed.strip_prefix('@');
    let quoted = mention.and_then(|mention| {
        let quote = mention.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (path, _) = mention.get(1..)?.split_once(quote)?;
        Some(path)
    });
    let (written, path) = match quoted {
        Some(path) => (trimmed.get(..path.len() + 3)?, path),
        None => {
            let written = trimmed.trim_end_matches(CLOSING).trim_end_matches('?');
            (written, written.strip_prefix('@').unwrap_or(written))
        }
    };
    let looks_like_a_path = path.contains('/')
        || path
            .rsplit_once('.')
            .is_some_and(|(_, extension)| extension.starts_with(char::is_alphanumeric));
    (!path.is_empty() && (mention.is_some() || looks_like_a_path)).then(|| Candidate {
        range: start..start + written.len(),
        written: written.to_string(),
        path: path.to_string(),
        is_mention: mention.is_some(),
    })
}

/// The addresses of `text`, and the words that may name files. Code has neither.
pub(super) fn links(text: &str) -> (Vec<Link>, Vec<Candidate>) {
    let code = code_blocks::code_ranges(text);
    let is_code = |range: &Range<usize>| {
        code.iter()
            .any(|code| range.start < code.end && code.start < range.end)
    };
    let found: Vec<Link> = addresses(text)
        .filter(|link| !is_code(&link.range))
        .collect();
    let candidates = words(text)
        .into_iter()
        .filter_map(|word| candidate(text, word))
        .filter(|candidate| {
            let range = &candidate.range;
            !is_code(range)
                && !candidate.path.contains("://")
                && !found
                    .iter()
                    .any(|link| range.start < link.range.end && link.range.start < range.end)
        })
        .collect();
    (found, candidates)
}
