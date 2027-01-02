#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
pub mod detect;
mod glob_patterns;
#[cfg(any(test, feature = "test-support"))]
pub use detect::CLEARED_BLOCKS;
pub use detect::DetectBuffers;
pub use glob_patterns::split_glob_patterns;
#[cfg(test)]
mod search_query_tests;

use aho_corasick::{AhoCorasick, AhoCorasickBuilder};
use anyhow::Result;
use client::proto;
use fancy_regex::{Captures, Regex, RegexBuilder, RegexInput, RuntimeError};
use gpui::Entity;
use itertools::Itertools as _;
use language::{Buffer, BufferSnapshot, CharKind};
use smol::future::yield_now;
use std::{
    borrow::Cow,
    collections::BTreeSet,
    io::Read,
    iter,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use text::Anchor;
use util::{
    ResultExt as _,
    paths::{PathMatcher, PathStyle},
    rel_path::RelPath,
};

#[derive(Debug)]
pub enum SearchResult {
    Buffer {
        buffer: Entity<Buffer>,
        ranges: Vec<Range<Anchor>>,
    },
    LimitReached,
    WaitingForScan,
    Searching,
}

#[derive(Clone, Copy, PartialEq)]
pub enum SearchInputKind {
    Query,
    Include,
    Exclude,
}

#[derive(Clone, Debug)]
pub struct SearchInputs {
    query: Arc<str>,
    files_to_include: PathMatcher,
    files_to_exclude: PathMatcher,
    match_full_paths: bool,
    buffers: Option<Vec<Entity<Buffer>>>,
    gave_up: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchPositionHint {
    Line(u32),
    ByteOffset(usize),
}

impl Default for MatchPositionHint {
    fn default() -> Self {
        Self::Line(0)
    }
}

impl SearchInputs {
    pub fn as_str(&self) -> &str {
        self.query.as_ref()
    }
    pub fn files_to_include(&self) -> &PathMatcher {
        &self.files_to_include
    }
    pub fn files_to_exclude(&self) -> &PathMatcher {
        &self.files_to_exclude
    }
    pub fn buffers(&self) -> &Option<Vec<Entity<Buffer>>> {
        &self.buffers
    }
}
#[derive(Clone, Debug)]
pub enum SearchQuery {
    Text {
        search: AhoCorasick,
        replacement: Option<String>,
        whole_word: bool,
        case_sensitive: bool,
        include_ignored: bool,
        inner: SearchInputs,
    },
    Regex {
        regex: Regex,
        replacement: Option<String>,
        whole_word: bool,
        case_sensitive: bool,
        include_ignored: bool,
        one_match_per_line: bool,
        inner: SearchInputs,
        escaped: bool,
    },
}

impl SearchQuery {
    /// Create a text query
    ///
    /// If `match_full_paths` is true, include/exclude patterns will always be matched against fully qualified project paths beginning with a project root.
    /// If `match_full_paths` is false, patterns will be matched against worktree-relative paths.
    pub fn text(
        query: impl ToString,
        whole_word: bool,
        case_sensitive: bool,
        include_ignored: bool,
        files_to_include: PathMatcher,
        files_to_exclude: PathMatcher,
        match_full_paths: bool,
        buffers: Option<Vec<Entity<Buffer>>>,
    ) -> Result<Self> {
        let mut query = query.to_string();
        text::LineEnding::normalize(&mut query);
        if !case_sensitive && !query.is_ascii() {
            // AhoCorasickBuilder doesn't support case-insensitive search with unicode characters
            // Fallback to regex search as recommended by
            // https://docs.rs/aho-corasick/1.1/aho_corasick/struct.AhoCorasickBuilder.html#method.ascii_case_insensitive
            return Self::escaped_regex(
                query,
                whole_word,
                case_sensitive,
                include_ignored,
                files_to_include,
                files_to_exclude,
                match_full_paths,
                buffers,
            );
        }
        let search = AhoCorasickBuilder::new()
            .ascii_case_insensitive(!case_sensitive)
            .build([&query])?;
        let inner = SearchInputs {
            query: query.into(),
            files_to_exclude,
            files_to_include,
            match_full_paths,
            buffers,
            gave_up: Arc::default(),
        };
        Ok(Self::Text {
            search,
            replacement: None,
            whole_word,
            case_sensitive,
            include_ignored,
            inner,
        })
    }

    /// Create a regex query
    ///
    /// If `match_full_paths` is true, include/exclude patterns will be matched against fully qualified project paths
    /// beginning with a project root name. If false, they will be matched against project-relative paths (which don't start
    /// with their respective project root).
    pub fn regex(
        query: impl ToString,
        whole_word: bool,
        case_sensitive: bool,
        include_ignored: bool,
        one_match_per_line: bool,
        files_to_include: PathMatcher,
        files_to_exclude: PathMatcher,
        match_full_paths: bool,
        buffers: Option<Vec<Entity<Buffer>>>,
    ) -> Result<Self> {
        let query = query.to_string();
        let inner = SearchInputs {
            query: Arc::from(query.as_str()),
            files_to_include,
            files_to_exclude,
            match_full_paths,
            buffers,
            gave_up: Arc::default(),
        };
        Self::build_regex(
            query,
            whole_word,
            case_sensitive,
            include_ignored,
            one_match_per_line,
            inner,
            false,
        )
    }

    /// Create a regex query from a literal string, escaping any regex
    /// metacharacters so that the resulting query matches the literal text.
    ///
    /// Unlike `regex`, the query stored on the resulting `SearchQuery` is the
    /// original unescaped text, so `as_str` returns what the user typed.
    pub fn escaped_regex(
        query: impl ToString,
        whole_word: bool,
        case_sensitive: bool,
        include_ignored: bool,
        files_to_include: PathMatcher,
        files_to_exclude: PathMatcher,
        match_full_paths: bool,
        buffers: Option<Vec<Entity<Buffer>>>,
    ) -> Result<Self> {
        let mut query = query.to_string();
        text::LineEnding::normalize(&mut query);
        let inner = SearchInputs {
            query: Arc::from(query.as_str()),
            files_to_include,
            files_to_exclude,
            match_full_paths,
            buffers,
            gave_up: Arc::default(),
        };
        Self::build_regex(
            regex::escape(&query),
            whole_word,
            case_sensitive,
            include_ignored,
            false,
            inner,
            true,
        )
    }

    fn build_regex(
        mut pattern: String,
        whole_word: bool,
        mut case_sensitive: bool,
        include_ignored: bool,
        one_match_per_line: bool,
        inner: SearchInputs,
        escaped: bool,
    ) -> Result<Self> {
        if let Some((case_sensitive_from_pattern, new_pattern)) =
            Self::case_sensitive_from_pattern(&pattern)
        {
            case_sensitive = case_sensitive_from_pattern;
            pattern = new_pattern
        }

        if whole_word {
            // Rejects a match edge only when the characters on both sides of it are word
            // characters, whichever alternative of the pattern matched.
            const EDGE: &str = r"(?:\b{start-half}|\b{end-half})";
            pattern = format!("{EDGE}(?:{pattern}){EDGE}");
        }

        let regex = compile_regex(&pattern, case_sensitive, DEFAULT_BACKTRACK_LIMIT)?;
        Ok(Self::Regex {
            regex,
            replacement: None,
            whole_word,
            case_sensitive,
            include_ignored,
            inner,
            one_match_per_line,
            escaped,
        })
    }

    /// Extracts case sensitivity settings from pattern items in the provided
    /// query and returns the same query, with the pattern items removed.
    ///
    /// The following pattern modifiers are supported:
    ///
    /// - `\c` (case_sensitive: false)
    /// - `\C` (case_sensitive: true)
    ///
    /// If no pattern item were found, `None` will be returned.
    fn case_sensitive_from_pattern(query: &str) -> Option<(bool, String)> {
        if !(query.contains("\\c") || query.contains("\\C")) {
            return None;
        }

        let mut was_escaped = false;
        let mut new_query = String::new();
        let mut is_case_sensitive = None;

        for c in query.chars() {
            if was_escaped {
                if c == 'c' {
                    is_case_sensitive = Some(false);
                } else if c == 'C' {
                    is_case_sensitive = Some(true);
                } else {
                    new_query.push('\\');
                    new_query.push(c);
                }
                was_escaped = false
            } else if c == '\\' {
                was_escaped = true
            } else {
                new_query.push(c);
            }
        }

        is_case_sensitive.map(|c| (c, new_query))
    }

    pub fn from_proto(message: proto::SearchQuery, path_style: PathStyle) -> Result<Self> {
        let files_to_include = if message.files_to_include.is_empty() {
            message
                .files_to_include_legacy
                .split(',')
                .map(str::trim)
                .filter(|&glob_str| !glob_str.is_empty())
                .map(|s| s.to_string())
                .collect()
        } else {
            message.files_to_include
        };

        let files_to_exclude = if message.files_to_exclude.is_empty() {
            message
                .files_to_exclude_legacy
                .split(',')
                .map(str::trim)
                .filter(|&glob_str| !glob_str.is_empty())
                .map(|s| s.to_string())
                .collect()
        } else {
            message.files_to_exclude
        };

        if message.regex {
            Self::regex(
                message.query,
                message.whole_word,
                message.case_sensitive,
                message.include_ignored,
                false,
                PathMatcher::new(files_to_include, path_style)?,
                PathMatcher::new(files_to_exclude, path_style)?,
                message.match_full_paths,
                None, // search opened only don't need search remote
            )
        } else {
            Self::text(
                message.query,
                message.whole_word,
                message.case_sensitive,
                message.include_ignored,
                PathMatcher::new(files_to_include, path_style)?,
                PathMatcher::new(files_to_exclude, path_style)?,
                message.match_full_paths,
                None, // search opened only don't need search remote
            )
        }
    }

    pub fn with_replacement(mut self, new_replacement: String) -> Self {
        match self {
            Self::Text {
                ref mut replacement,
                ..
            }
            | Self::Regex {
                ref mut replacement,
                ..
            } => {
                *replacement = Some(new_replacement);
                self
            }
        }
    }

    pub fn to_proto(&self) -> proto::SearchQuery {
        let mut files_to_include = self.files_to_include().sources();
        let mut files_to_exclude = self.files_to_exclude().sources();
        proto::SearchQuery {
            query: self.as_str().to_string(),
            regex: self.is_regex(),
            whole_word: self.whole_word(),
            case_sensitive: self.case_sensitive(),
            include_ignored: self.include_ignored(),
            files_to_include: files_to_include.clone().map(ToOwned::to_owned).collect(),
            files_to_exclude: files_to_exclude.clone().map(ToOwned::to_owned).collect(),
            match_full_paths: self.match_full_paths(),
            // Populate legacy fields for backwards compatibility
            files_to_include_legacy: files_to_include.join(","),
            files_to_exclude_legacy: files_to_exclude.join(","),
        }
    }

    pub async fn detect(
        &self,
        reader: &mut (dyn Read + Send),
    ) -> Result<Option<MatchPositionHint>> {
        self.detect_with_buffers(reader, &mut DetectBuffers::default())
            .await
    }

    /// Like [`Self::detect`], but without allocating and clearing memory again for every file.
    pub async fn detect_with_buffers(
        &self,
        reader: &mut (dyn Read + Send),
        buffers: &mut DetectBuffers,
    ) -> Result<Option<MatchPositionHint>> {
        let query_str = self.as_str();
        if query_str.is_empty() {
            return Ok(None);
        }

        match self {
            Self::Text { search, .. } if !query_str.contains('\n') => {
                detect::detect_single_line(search, reader, buffers).await
            }
            Self::Text { search, .. } => detect_multiline_text(search, reader).await,
            Self::Regex { regex, .. } => detect_regex(self, regex, reader).await,
        }
    }
    /// Returns the replacement text for this `SearchQuery`.
    pub fn replacement(&self) -> Option<&str> {
        match self {
            SearchQuery::Text { replacement, .. } | SearchQuery::Regex { replacement, .. } => {
                replacement.as_deref()
            }
        }
    }
    /// Returns what replaces `hit` in `text`, or `None` if `hit` is not a match.
    ///
    /// When [`Self::replacement_requires_context`] is true, `text` has to be the whole buffer,
    /// because the pattern can depend on what surrounds the match.
    pub fn replacement_for(&self, text: &str, hit: Range<usize>) -> Option<String> {
        let hit_text = text.get(hit.clone())?;
        match self {
            SearchQuery::Text {
                search,
                replacement,
                ..
            } => {
                let found = search.find(hit_text)?;
                if found.range() == (0..hit_text.len()) {
                    replacement.clone()
                } else {
                    None
                }
            }

            SearchQuery::Regex {
                regex,
                replacement: Some(replacement),
                escaped,
                ..
            } => {
                let input = RegexInput::new(text);
                // A search within a selection ends its last match at the end of the selection,
                // where the pattern alone would go on.
                let captures = [input.clone(), input.range(hit.clone())]
                    .into_iter()
                    .find_map(|input| {
                        regex
                            .captures_input(input.from_pos(hit.start).anchored(true))
                            .log_err()
                            .flatten()
                            .filter(|captures| captures.get(0).is_some_and(|m| m.range() == hit))
                    })?;
                if *escaped {
                    Some(replacement.clone())
                } else {
                    Some(expand_replacement(replacement, regex, &captures))
                }
            }

            SearchQuery::Regex {
                replacement: None, ..
            } => None,
        }
    }

    pub async fn search(
        &self,
        buffer: &BufferSnapshot,
        subrange: Option<Range<usize>>,
    ) -> Vec<Range<usize>> {
        const YIELD_INTERVAL: usize = 20000;

        if self.as_str().is_empty() {
            return Default::default();
        }

        let range = subrange.unwrap_or(0..buffer.len());
        let range_offset = range.start;
        let rope = buffer.as_rope().slice(range.clone());

        let mut matches = Vec::new();
        match self {
            Self::Text {
                search, whole_word, ..
            } => {
                for (ix, mat) in search
                    .stream_find_iter(rope.bytes_in_range(0..rope.len()))
                    .enumerate()
                {
                    if (ix + 1) % YIELD_INTERVAL == 0 {
                        yield_now().await;
                    }

                    let mat = match mat {
                        Ok(mat) => mat,
                        Err(error) => {
                            log::error!("A text search ended early: {error}");
                            break;
                        }
                    };
                    if *whole_word {
                        let start = range_offset + mat.start();
                        let end = range_offset + mat.end();
                        let classifier = buffer.char_classifier_at(start);
                        let text = buffer.as_rope();

                        let prev_kind = text
                            .reversed_chars_at(start)
                            .next()
                            .map(|c| classifier.kind(c));
                        let start_kind = text.chars_at(start).next().map(|c| classifier.kind(c));
                        let end_kind = text
                            .reversed_chars_at(end)
                            .next()
                            .map(|c| classifier.kind(c));
                        let next_kind = text.chars_at(end).next().map(|c| classifier.kind(c));
                        if (start_kind == prev_kind && start_kind == Some(CharKind::Word))
                            || (end_kind == next_kind && end_kind == Some(CharKind::Word))
                        {
                            continue;
                        }
                    }
                    matches.push(mat.start()..mat.end())
                }
            }

            Self::Regex {
                regex,
                one_match_per_line,
                case_sensitive,
                ..
            } => {
                // The whole buffer is the haystack so that anchors, word boundaries and
                // lookarounds see the text around the searched range.
                let text = buffer.as_rope().to_string();
                let mut seen_lines = BTreeSet::default();
                let input = RegexInput::new(text.as_str())
                    .range(range.clone())
                    .from_pos(range.start);
                let mut regex = Cow::Borrowed(regex);
                loop {
                    let mut failure = None;
                    for (ix, mat) in regex.find_iter_input(input.clone()).enumerate() {
                        if (ix + 1) % YIELD_INTERVAL == 0 {
                            yield_now().await;
                        }

                        let mat = match mat {
                            Ok(mat) => mat,
                            Err(error) => {
                                failure = Some(error);
                                break;
                            }
                        };
                        let should_push = if *one_match_per_line {
                            // ensure that only one match per line is returned.
                            let pos = buffer.offset_to_point(mat.start());
                            seen_lines.insert(pos.row)
                        } else {
                            true
                        };
                        if should_push {
                            matches.push(mat.start() - range_offset..mat.end() - range_offset);
                        }
                    }

                    let Some(error) = failure else {
                        break;
                    };
                    if matches!(regex, Cow::Borrowed(_))
                        && is_backtrack_limit_error(&error)
                        && let Some(raised) =
                            raise_backtrack_limit(&regex, *case_sensitive, text.len()).log_err()
                    {
                        regex = Cow::Owned(raised);
                        matches.clear();
                        seen_lines.clear();
                    } else {
                        self.give_up("A regex search ended early", &error);
                        break;
                    }
                }
            }
        }

        matches
    }

    fn give_up(&self, message: &str, error: &fancy_regex::Error) {
        log::error!("{message}: {error}");
        self.as_inner().gave_up.store(true, Ordering::Relaxed);
    }

    /// Whether a search with this query or a clone of it ended before the end of a text, because
    /// the pattern needed too much backtracking. Matches can be missing then.
    pub fn gave_up(&self) -> bool {
        self.as_inner().gave_up.load(Ordering::Relaxed)
    }

    pub fn is_empty(&self) -> bool {
        self.as_str().is_empty()
    }

    pub fn as_str(&self) -> &str {
        self.as_inner().as_str()
    }

    pub fn whole_word(&self) -> bool {
        match self {
            Self::Text { whole_word, .. } => *whole_word,
            Self::Regex { whole_word, .. } => *whole_word,
        }
    }

    pub fn case_sensitive(&self) -> bool {
        match self {
            Self::Text { case_sensitive, .. } => *case_sensitive,
            Self::Regex { case_sensitive, .. } => *case_sensitive,
        }
    }

    pub fn include_ignored(&self) -> bool {
        match self {
            Self::Text {
                include_ignored, ..
            } => *include_ignored,
            Self::Regex {
                include_ignored, ..
            } => *include_ignored,
        }
    }

    pub fn is_regex(&self) -> bool {
        matches!(self, Self::Regex { .. })
    }

    pub fn replacement_requires_context(&self) -> bool {
        matches!(self, Self::Regex { escaped: false, .. })
    }

    pub fn files_to_include(&self) -> &PathMatcher {
        self.as_inner().files_to_include()
    }

    pub fn files_to_exclude(&self) -> &PathMatcher {
        self.as_inner().files_to_exclude()
    }

    pub fn buffers(&self) -> Option<&Vec<Entity<Buffer>>> {
        self.as_inner().buffers().as_ref()
    }

    pub fn is_opened_only(&self) -> bool {
        self.as_inner().buffers.is_some()
    }

    pub fn filters_path(&self) -> bool {
        !(self.files_to_exclude().sources().next().is_none()
            && self.files_to_include().sources().next().is_none())
    }

    pub fn match_full_paths(&self) -> bool {
        self.as_inner().match_full_paths
    }

    /// Check match full paths to determine whether you're required to pass a fully qualified
    /// project path (starts with a project root).
    pub fn match_path(&self, file_path: &RelPath) -> bool {
        let mut is_included = self.files_to_include().sources().next().is_none();
        let mut path = file_path.to_rel_path_buf();
        loop {
            if self.files_to_exclude().is_match(&path) {
                return false;
            }
            is_included = is_included || self.files_to_include().is_match(&path);
            if !path.pop() || path.is_empty() {
                return is_included;
            }
        }
    }
    pub fn as_inner(&self) -> &SearchInputs {
        match self {
            Self::Regex { inner, .. } | Self::Text { inner, .. } => inner,
        }
    }

    pub fn search_str(&self, text: &str) -> Vec<Range<usize>> {
        if self.as_str().is_empty() {
            return Vec::new();
        }
        match self {
            Self::Text {
                search, whole_word, ..
            } => search_text_matches(search, *whole_word, text),
            Self::Regex { regex, .. } => regex
                .find_iter(text)
                .flatten()
                .map(|mat| mat.start()..mat.end())
                .collect(),
        }
    }
}

fn search_text_matches(search: &AhoCorasick, whole_word: bool, text: &str) -> Vec<Range<usize>> {
    let mut matches = Vec::new();
    for mat in search.find_iter(text.as_bytes()) {
        if !whole_word || matches_whole_word(text, mat.start(), mat.end()) {
            matches.push(mat.start()..mat.end());
        }
    }
    matches
}

fn matches_whole_word(text: &str, start: usize, end: usize) -> bool {
    let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
    let prev_char = text.get(..start).and_then(|s| s.chars().last());
    let next_char = text.get(end..).and_then(|s| s.chars().next());
    !(prev_char.is_some_and(&is_word_char) || next_char.is_some_and(&is_word_char))
}

async fn detect_multiline_text(
    search: &AhoCorasick,
    reader: &mut (dyn Read + Send),
) -> Result<Option<MatchPositionHint>> {
    let mut text = detect::read_to_string(reader).await?;
    text::LineEnding::normalize(&mut text);
    if search.is_match(&text) {
        Ok(Some(MatchPositionHint::default()))
    } else {
        Ok(None)
    }
}

async fn detect_regex(
    query: &SearchQuery,
    regex: &Regex,
    reader: &mut (dyn Read + Send),
) -> Result<Option<MatchPositionHint>> {
    let mut text = detect::read_to_string(reader).await?;
    text::LineEnding::normalize(&mut text);
    let found = match regex.find(&text) {
        Err(error) if is_backtrack_limit_error(&error) => {
            raise_backtrack_limit(regex, query.case_sensitive(), text.len())?
                .find(&text)
                .inspect_err(|error| query.give_up("Skipped a file in a regex search", error))
        }
        result => result,
    };
    if let Some(m) = found? {
        Ok(Some(MatchPositionHint::ByteOffset(m.start())))
    } else {
        Ok(None)
    }
}

const DEFAULT_BACKTRACK_LIMIT: usize = 1_000_000;

fn compile_regex(pattern: &str, case_sensitive: bool, backtrack_limit: usize) -> Result<Regex> {
    Ok(RegexBuilder::new(pattern)
        .case_insensitive(!case_sensitive)
        .multi_line(true)
        .crlf(true)
        .backtrack_limit(backtrack_limit)
        .build()?)
}

fn is_backtrack_limit_error(error: &fancy_regex::Error) -> bool {
    matches!(
        error,
        fancy_regex::Error::RuntimeError(RuntimeError::BacktrackLimitExceeded)
    )
}

/// Patterns with lookarounds, backreferences or whole-word edges backtrack a few times at every
/// position without a match, so the default limit ends the search of a large file early. A limit
/// that grows with the text lets it finish and still stops patterns that never would.
fn raise_backtrack_limit(regex: &Regex, case_sensitive: bool, text_len: usize) -> Result<Regex> {
    const BACKTRACKS_PER_BYTE: usize = 32;
    compile_regex(
        regex.as_str(),
        case_sensitive,
        DEFAULT_BACKTRACK_LIMIT.saturating_add(text_len.saturating_mul(BACKTRACKS_PER_BYTE)),
    )
}

/// Expands `\\`, `\n`, `\t`, `$$` and the references to capture groups.
///
/// References to groups that the pattern doesn't have stay as they were typed, so that replacing
/// with text such as `$name` or `$5` doesn't delete the match.
fn expand_replacement(replacement: &str, regex: &Regex, captures: &Captures<str>) -> String {
    let mut expanded = String::new();
    let mut rest = replacement;
    while let Some(index) = rest.find(['\\', '$']) {
        let Some((literal, sequence)) = rest.split_at_checked(index) else {
            break;
        };
        expanded.push_str(literal);
        let (value, sequence_len) = if sequence.starts_with(r"\\") {
            ("\\", 2)
        } else if sequence.starts_with(r"\n") {
            ("\n", 2)
        } else if sequence.starts_with(r"\t") {
            ("\t", 2)
        } else if sequence.starts_with("$$") {
            ("$", 2)
        } else if let Some(reference) = expand_group_reference(sequence, regex, captures) {
            reference
        } else {
            let first_char_len = sequence.chars().next().map_or(0, |c| c.len_utf8());
            (sequence.get(..first_char_len).unwrap_or(""), first_char_len)
        };
        expanded.push_str(value);
        rest = sequence.get(sequence_len..).unwrap_or("");
    }
    expanded.push_str(rest);
    expanded
}

/// Returns the text of the group that `sequence` starts with a reference to, and the length of
/// that reference.
fn expand_group_reference<'a>(
    sequence: &str,
    regex: &Regex,
    captures: &'a Captures<str>,
) -> Option<(&'a str, usize)> {
    let group_text = |name: &str| {
        let group = if name.bytes().all(|byte| byte.is_ascii_digit()) {
            let index = name.parse::<usize>().ok()?;
            if index >= regex.captures_len() {
                return None;
            }
            captures.get(index)
        } else {
            if !regex.capture_names().flatten().any(|group| group == name) {
                return None;
            }
            captures.name(name)
        };
        Some(group.map_or("", |group| group.as_str()))
    };

    let reference = sequence.strip_prefix('$')?;
    if let Some(braced) = reference.strip_prefix('{') {
        let (name, _) = braced.split_once('}')?;
        return Some((group_text(name)?, name.len() + "${}".len()));
    }
    let name_len = reference
        .find(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .unwrap_or(reference.len());
    let digit_count = reference
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    // In `$1rem` and `$10` the reference ends where the pattern has a group for it.
    iter::once(name_len)
        .chain((1..=digit_count).rev())
        .find_map(|len| Some((group_text(reference.get(..len)?)?, len + "$".len())))
}
