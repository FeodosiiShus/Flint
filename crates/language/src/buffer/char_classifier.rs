use std::cmp;

use crate::LanguageScope;

use super::{CharKind, CharScopeContext};

#[derive(Clone, Default, Debug)]
pub struct CharClassifier {
    scope: Option<LanguageScope>,
    scope_context: Option<CharScopeContext>,
    ignore_punctuation: bool,
}

impl CharClassifier {
    pub fn new(scope: Option<LanguageScope>) -> Self {
        Self {
            scope,
            scope_context: None,
            ignore_punctuation: false,
        }
    }

    pub fn scope_context(self, scope_context: Option<CharScopeContext>) -> Self {
        Self {
            scope_context,
            ..self
        }
    }

    pub fn ignore_punctuation(self, ignore_punctuation: bool) -> Self {
        Self {
            ignore_punctuation,
            ..self
        }
    }

    pub fn is_whitespace(&self, c: char) -> bool {
        self.kind(c) == CharKind::Whitespace
    }

    pub fn is_word(&self, c: char) -> bool {
        self.kind(c) == CharKind::Word
    }

    pub fn is_punctuation(&self, c: char) -> bool {
        self.kind(c) == CharKind::Punctuation
    }

    /// Whether `c` is a combining mark (Unicode General Category Mark)
    /// that belongs to the base character it follows, such as U+0301 in
    /// decomposed `é` or U+0338 in `≪̸`. Variation selectors are excluded:
    /// they only select the presentation of a symbol (e.g. U+FE0F in ❤️),
    /// whose base is punctuation, so treating the selector as a word
    /// character would split the symbol in two.
    pub fn is_combining_mark(c: char) -> bool {
        // Marks start at U+0300, which keeps the lookup off the ASCII path.
        c >= '\u{300}'
            && !matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
            && unicode_normalization::char::is_combining_mark(c)
    }

    pub fn kind_with(&self, c: char, ignore_punctuation: bool) -> CharKind {
        if c.is_alphanumeric() || c == '_' {
            return CharKind::Word;
        }

        if let Some(scope) = &self.scope {
            let characters = match self.scope_context {
                Some(CharScopeContext::Completion) => scope.completion_query_characters(),
                Some(CharScopeContext::LinkedEdit) => scope.linked_edit_characters(),
                None => scope.word_characters(),
            };
            if let Some(characters) = characters
                && characters.contains(&c)
            {
                return CharKind::Word;
            }
        }

        if c.is_whitespace() {
            return CharKind::Whitespace;
        }

        if ignore_punctuation {
            CharKind::Word
        } else {
            CharKind::Punctuation
        }
    }

    pub fn kind(&self, c: char) -> CharKind {
        self.kind_with(c, self.ignore_punctuation)
    }

    /// The kind of `c` in context, where `base` is the last non-mark
    /// character before `c` (`None` when there is none). A combining mark
    /// belongs to its base, so it takes the base's kind: U+0301 after a
    /// letter is a word character, but U+0338 after `≪` is punctuation,
    /// and a mark with no base at all — at the start of the text or right
    /// after whitespace — is punctuation, never part of a whitespace run.
    /// Callers scanning a
    /// run of text track the latest non-mark character and pass it here;
    /// for any other character (including a mark's own base) `base` is
    /// ignored.
    pub fn kind_with_base(&self, c: char, base: Option<char>) -> CharKind {
        if Self::is_combining_mark(c) {
            return match base {
                Some(base) if !Self::is_combining_mark(base) && !base.is_whitespace() => {
                    self.kind(base)
                }
                _ => CharKind::Punctuation,
            };
        }
        self.kind(c)
    }

    /// The byte lengths of the run surrounding the cursor and its kind,
    /// given the characters before and after the cursor. A combining mark
    /// is part of the run of its base character, so the run is never cut
    /// between a base and its marks, whatever the base's kind: double-
    /// clicking `≪̸` or a decomposed `é` selects both characters whole.
    /// Scanning backwards buffers each mark run until its base is seen,
    /// so a run of marks is walked once, not once per mark.
    pub fn surrounding_word_range(
        &self,
        prev_chars: impl Iterator<Item = char>,
        next_chars: impl Iterator<Item = char>,
    ) -> (usize, usize, Option<CharKind>) {
        let mut prev_chars = prev_chars.peekable();
        let mut next_chars = next_chars.peekable();

        // Buffer the marks immediately left of the cursor together with
        // their base: their kind is the base's, which is only known once
        // the base is reached, and the same base classifies a mark
        // immediately right of the cursor.
        let mut prev_prefix = Vec::new();
        let mut base_before_cursor = None;
        for ch in prev_chars.by_ref() {
            let is_mark = Self::is_combining_mark(ch);
            prev_prefix.push(ch);
            if !is_mark {
                base_before_cursor = Some(ch);
                break;
            }
        }

        let prev_kind = prev_prefix
            .first()
            .map(|&ch| self.kind_with_base(ch, base_before_cursor));
        let next_kind = next_chars
            .peek()
            .map(|&ch| self.kind_with_base(ch, base_before_cursor));
        let word_kind = cmp::max(prev_kind, next_kind);

        let mut left_len = 0;
        let mut pending_mark_len = 0;
        // The non-mark character the backward scan stopped at. Pending
        // marks at that point are this character's marks (or base-less
        // marks when the scan ran out of text, leaving this `None`).
        let mut stop_base: Option<char> = None;
        for ch in prev_prefix.into_iter().chain(prev_chars.by_ref()) {
            if Self::is_combining_mark(ch) {
                pending_mark_len += ch.len_utf8();
                continue;
            }
            if Some(self.kind(ch)) == word_kind && ch != '\n' {
                left_len += pending_mark_len + ch.len_utf8();
                pending_mark_len = 0;
            } else {
                stop_base = Some(ch);
                break;
            }
        }
        if word_kind == Some(CharKind::Punctuation)
            && stop_base
                .is_none_or(|base| base.is_whitespace() || self.kind(base) == CharKind::Punctuation)
        {
            // Marks left pending belong to the punctuation run only when
            // their base classifies them as punctuation too: a stray
            // mark after whitespace, or marks at the start of the text,
            // join the run instead of being dropped. Marks whose base
            // is a word character complete that word (e.g. the acute in
            // `e\u{301}..`) and must not be stolen by the run after it.
            left_len += pending_mark_len;
        }

        let mut right_len = 0;
        let mut prev_non_mark = base_before_cursor;
        for ch in next_chars {
            if Some(self.kind_with_base(ch, prev_non_mark)) == word_kind && ch != '\n' {
                right_len += ch.len_utf8();
                if !Self::is_combining_mark(ch) {
                    prev_non_mark = Some(ch);
                }
            } else {
                break;
            }
        }

        (left_len, right_len, word_kind)
    }
}
