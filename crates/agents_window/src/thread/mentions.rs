//! Files mentioned in a prompt as `@path`: finding them while the user types,
//! and handing them to the agent the way it reads them best.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1505 lines")
)]

use std::{
    collections::{HashSet, VecDeque},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use agent_client_protocol_schema::v1::{self as schema, ContentBlock};
use fs::Fs;
use futures::StreamExt as _;
use fuzzy::{StringMatch, StringMatchCandidate};
use gpui::BackgroundExecutor;

use crate::harness::Harness;

/// How many files the picker knows of. Past this, monorepos keep their
/// shallowest files, which are the ones people mention most.
pub const MAX_INDEXED_FILES: usize = 200_000;
/// Bounds the walk of a folder that is not a git repository.
const MAX_WALKED_DIRECTORIES: usize = 20_000;
/// Larger files are linked instead of sent along with the prompt.
pub const MAX_EMBEDDED_BYTES: u64 = 256 * 1024;
const MAX_MENTIONS_PER_PROMPT: usize = 32;
const SKIPPED_DIRECTORIES: [&str; 5] = [".git", ".hg", ".svn", "node_modules", "target"];
/// What may stand right before an `@` that starts a mention.
const OPENING_CHARACTERS: &str = "([{<\"'`";
/// Sentence punctuation that ends a mention without belonging to the path.
const TRAILING_PUNCTUATION: [char; 13] = [
    '.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '"', '\'', '`',
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub range: Range<usize>,
    pub path: String,
}

/// Every `@path` in `text`, the way omp reads them: `@` starts a word, and a
/// path with spaces is quoted, as in `@"my notes.md"`.
pub fn mentions(text: &str) -> Vec<Mention> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices('@') {
        // An `@` inside a quoted path is part of that path.
        if found
            .last()
            .is_some_and(|mention: &Mention| at < mention.range.end)
        {
            continue;
        }
        let before = text[..at].chars().next_back();
        if before.is_some_and(|character| {
            !character.is_whitespace() && !OPENING_CHARACTERS.contains(character)
        }) {
            continue;
        }
        let rest = &text[at + 1..];
        let quote = rest
            .chars()
            .next()
            .filter(|character| *character == '"' || *character == '\'');
        let (path, length) = match quote {
            Some(quote) => {
                let quoted = &rest[1..];
                let Some(close) = closing_quote(quoted, quote) else {
                    continue;
                };
                (&quoted[..close], close + 2)
            }
            None => {
                let end = rest
                    .find(|character: char| character.is_whitespace() || character == '@')
                    .unwrap_or(rest.len());
                let path = rest[..end].trim_end_matches(TRAILING_PUNCTUATION);
                (path, path.len())
            }
        };
        if path.trim().is_empty() {
            continue;
        }
        found.push(Mention {
            range: at..at + 1 + length,
            path: path.to_string(),
        });
    }
    found
}

fn closing_quote(quoted: &str, quote: char) -> Option<usize> {
    quoted
        .match_indices(quote)
        .map(|(index, _)| index)
        .find(|index| {
            quoted[index + quote.len_utf8()..]
                .chars()
                .next()
                .is_none_or(|next| {
                    next.is_whitespace() || next == '@' || TRAILING_PUNCTUATION.contains(&next)
                })
        })
        .or_else(|| quoted.find(quote))
}

/// The word starting with `sigil` that the cursor is in: its range, to be
/// replaced by a completion, and what was typed after the sigil.
pub fn query_at(text: &str, cursor: usize, sigil: char) -> Option<(Range<usize>, String)> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let before = &text[..cursor];
    let word_start = before
        .char_indices()
        .rev()
        .find(|(_, character)| character.is_whitespace())
        .map(|(index, character)| index + character.len_utf8())
        .unwrap_or(0);
    let word = &before[word_start..];
    let unopened = word.trim_start_matches(|character| OPENING_CHARACTERS.contains(character));
    let start = word_start + word.len() - unopened.len();
    let query = unopened.strip_prefix(sigil)?;
    if query.contains(sigil) {
        return None;
    }
    let end = text[cursor..]
        .find(char::is_whitespace)
        .map(|offset| cursor + offset)
        .unwrap_or(text.len());
    Some((start..end, query.to_string()))
}

/// How a file mentioned as `@path` gets to the agent.
pub fn mention_text(path: &str) -> String {
    // Quoted whenever the bare word would read back as another path, such
    // as `icon@2x.png` stopping at its `@` or `notes.` losing its dot.
    let reads_back_bare = !path
        .contains(|character: char| character.is_whitespace() || character == '@')
        && !path.starts_with(['"', '\''])
        && !path.ends_with(TRAILING_PUNCTUATION);
    if reads_back_bare {
        format!("@{path} ")
    } else if path.contains('"') {
        format!("@'{path}' ")
    } else {
        format!("@\"{path}\" ")
    }
}

/// How mentioned files reach the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MentionDelivery {
    /// omp reads `@path` in the text itself, as its terminal does.
    InText,
    /// The file's text travels with the prompt, as Claude Code and Codex
    /// accept.
    Embedded,
    /// The prompt links to the file, which every agent accepts.
    Linked,
}

pub fn delivery(harness: Harness, accepts_embedded_context: bool) -> MentionDelivery {
    match harness {
        Harness::Omp => MentionDelivery::InText,
        _ if accepts_embedded_context => MentionDelivery::Embedded,
        _ => MentionDelivery::Linked,
    }
}

/// The prompt for `text`: the text as typed, then each mentioned file or folder that
/// exists. A mention of anything else stays plain text.
pub async fn prompt_blocks(
    text: &str,
    directory: &Path,
    delivery: MentionDelivery,
    fs: Option<Arc<dyn Fs>>,
) -> Vec<ContentBlock> {
    let mut blocks = vec![ContentBlock::Text(schema::TextContent::new(
        text.to_string(),
    ))];
    let Some(fs) = fs.filter(|_| delivery != MentionDelivery::InText) else {
        return blocks;
    };
    let mut seen = HashSet::new();
    for mention in mentions(text).into_iter().take(MAX_MENTIONS_PER_PROMPT) {
        let path = directory.join(&mention.path);
        if !seen.insert(path.clone()) {
            continue;
        }
        let metadata = match fs.metadata(&path).await {
            Ok(Some(metadata)) => metadata,
            _ => continue,
        };
        let Ok(uri) = url::Url::from_file_path(&path) else {
            continue;
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| mention.path.clone());
        if metadata.is_dir {
            // Claude Code names a link after what follows its last `/`, and a replayed session
            // is read by that name.
            let Ok(uri) = url::Url::from_file_path(path.components().collect::<PathBuf>()) else {
                continue;
            };
            blocks.push(ContentBlock::ResourceLink(
                schema::ResourceLink::new(name, uri.to_string()).title(mention.path),
            ));
            continue;
        }
        let contents =
            if delivery == MentionDelivery::Embedded && metadata.len <= MAX_EMBEDDED_BYTES {
                // Files that are not text are linked instead.
                fs.load(&path).await.ok()
            } else {
                None
            };
        blocks.push(match contents {
            Some(contents) => ContentBlock::Resource(schema::EmbeddedResource::new(
                schema::EmbeddedResourceResource::TextResourceContents(
                    schema::TextResourceContents::new(contents, uri.to_string()),
                ),
            )),
            None => ContentBlock::ResourceLink(
                schema::ResourceLink::new(name, uri.to_string())
                    .title(mention.path)
                    .size(i64::try_from(metadata.len).ok()),
            ),
        });
    }
    blocks
}

/// The files and folders of a session's folder, for the `@` picker. Built once in the
/// background; searching it runs in the background too.
pub struct FileIndex {
    candidates: Vec<StringMatchCandidate>,
    #[cfg(test)]
    pub truncated: bool,
}

impl FileIndex {
    pub async fn build(fs: Arc<dyn Fs>, root: PathBuf, limit: usize) -> Self {
        let mut paths = match git_files(&fs, &root).await {
            Some(paths) => paths,
            None => walk(&fs, &root, limit.saturating_add(1)).await,
        };
        let folders = paths
            .iter()
            .flat_map(|path| {
                path.match_indices('/')
                    .map(|(end, _)| path[..=end].to_string())
            })
            .collect::<HashSet<_>>();
        paths.extend(folders);
        // A folder ends in `/`, which is no level of its own.
        let level = |path: &str| depth(path.trim_end_matches('/'));
        paths.sort_by(|left, right| level(left).cmp(&level(right)).then_with(|| left.cmp(right)));
        paths.dedup();
        #[cfg(test)]
        let truncated = paths.len() > limit;
        paths.truncate(limit);
        Self {
            candidates: paths
                .iter()
                .enumerate()
                .map(|(id, path)| StringMatchCandidate::new(id, path))
                .collect(),
            #[cfg(test)]
            truncated,
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.candidates.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.candidates.is_empty()
    }

    /// The best `max_results` files for `query`; shallow files first when
    /// nothing is typed yet.
    pub async fn search(
        &self,
        query: &str,
        max_results: usize,
        cancel: &AtomicBool,
        executor: BackgroundExecutor,
    ) -> Vec<StringMatch> {
        if query.is_empty() {
            return self
                .candidates
                .iter()
                .take(max_results)
                .map(|candidate| StringMatch {
                    candidate_id: candidate.id,
                    score: 0.,
                    positions: Vec::new(),
                    string: candidate.string.clone(),
                })
                .collect();
        }
        fuzzy::match_strings(
            &self.candidates,
            query,
            false,
            true,
            max_results,
            cancel,
            executor,
        )
        .await
    }
}

fn depth(path: &str) -> usize {
    path.matches('/').count()
}

/// The files git tracks or would track in `root`, which honours the
/// repository's ignore rules. `None` when `root` is not in a repository.
async fn git_files(fs: &Arc<dyn Fs>, root: &Path) -> Option<Vec<String>> {
    git_listing(fs, root, &["--cached", "--others", "--exclude-standard"]).await
}

pub(crate) async fn git_listing(
    fs: &Arc<dyn Fs>,
    root: &Path,
    options: &[&str],
) -> Option<Vec<String>> {
    let mut in_repository = false;
    for ancestor in root.ancestors() {
        if matches!(fs.metadata(&ancestor.join(".git")).await, Ok(Some(_))) {
            in_repository = true;
            break;
        }
    }
    if !in_repository || fs.is_fake() {
        return None;
    }
    let output = util::command::new_command("git")
        .args([&["ls-files", "-z"], options].concat())
        .current_dir(root)
        .stdin(util::command::Stdio::null())
        .output()
        .await;
    match output {
        Ok(output) if output.status.success() => Some(
            String::from_utf8_lossy(&output.stdout)
                .split_terminator('\0')
                .map(str::to_owned)
                .collect(),
        ),
        Ok(output) => {
            log::info!(
                "git could not list the files of {}: {}",
                root.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
            None
        }
        Err(error) => {
            log::info!(
                "git could not list the files of {}: {error}",
                root.display()
            );
            None
        }
    }
}

/// A breadth-first walk that stops at `limit` files, so the shallow files
/// come first and a huge folder cannot keep it busy.
async fn walk(fs: &Arc<dyn Fs>, root: &Path, limit: usize) -> Vec<String> {
    let mut files = Vec::new();
    let mut directories = VecDeque::from([root.to_path_buf()]);
    let mut walked = 0;
    while let Some(directory) = directories.pop_front() {
        walked += 1;
        if walked > MAX_WALKED_DIRECTORIES {
            break;
        }
        let Ok(mut entries) = fs.read_dir(&directory).await else {
            continue;
        };
        let mut children = Vec::new();
        while let Some(entry) = entries.next().await {
            match entry {
                Ok(path) => children.push(path),
                Err(error) => log::debug!("skipping an unreadable entry: {error}"),
            }
        }
        children.sort();
        for path in children {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Ok(Some(metadata)) = fs.metadata(&path).await else {
                continue;
            };
            if metadata.is_dir {
                // A linked folder can lead back up the tree.
                if !metadata.is_symlink && !SKIPPED_DIRECTORIES.contains(&name) {
                    directories.push_back(path);
                }
            } else if let Ok(relative) = path.strip_prefix(root) {
                files.push(relative.to_string_lossy().into_owned());
                if files.len() >= limit {
                    return files;
                }
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use fs::FakeFs;
    use gpui::TestAppContext;
    use serde_json::json;

    fn paths(text: &str) -> Vec<String> {
        mentions(text)
            .into_iter()
            .map(|mention| mention.path)
            .collect()
    }

    #[test]
    fn mentions_start_a_word_and_drop_sentence_punctuation() {
        assert_eq!(
            paths("look at @src/main.rs, then (@lib.rs) and @\"my notes.md\"."),
            ["src/main.rs", "lib.rs", "my notes.md"]
        );
        assert!(paths("mail me@example.com or @ alone").is_empty());
        assert_eq!(paths("@a@b"), ["a"]);
        assert!(paths("@\"unclosed").is_empty());
        assert_eq!(paths("`@src/x.ts`"), ["src/x.ts"]);
        let text = "ёж @файл.rs";
        let mention = &mentions(text)[0];
        assert_eq!(&text[mention.range.clone()], "@файл.rs");
    }

    #[test]
    fn the_query_is_the_word_under_the_cursor() {
        assert_eq!(
            query_at("fix @src/ma", 11, '@'),
            Some((4..11, "src/ma".into()))
        );
        assert_eq!(
            query_at("fix @src/ma please", 8, '@'),
            Some((4..11, "src".into()))
        );
        assert_eq!(query_at("(@li", 4, '@'), Some((1..4, "li".into())));
        assert_eq!(query_at("@", 1, '@'), Some((0..1, String::new())));
        assert_eq!(query_at("me@example", 10, '@'), None);
        assert_eq!(query_at("@src now", 8, '@'), None);
        assert_eq!(
            query_at("^anthropic/", 11, '^'),
            Some((0..11, "anthropic/".into()))
        );
        assert_eq!(query_at("ab", 7, '@'), None);
        assert_eq!(query_at("ж@", 1, '@'), None, "not a character boundary");
    }

    #[test]
    fn paths_with_spaces_are_quoted() {
        assert_eq!(mention_text("src/main.rs"), "@src/main.rs ");
        assert_eq!(mention_text("my notes.md"), "@\"my notes.md\" ");
        assert_eq!(paths(&mention_text("my notes.md")), ["my notes.md"]);
    }

    #[test]
    fn each_harness_gets_files_its_own_way() {
        assert_eq!(delivery(Harness::Omp, true), MentionDelivery::InText);
        assert_eq!(
            delivery(Harness::ClaudeCode, true),
            MentionDelivery::Embedded
        );
        assert_eq!(delivery(Harness::Codex, true), MentionDelivery::Embedded);
        assert_eq!(delivery(Harness::KiroCli, false), MentionDelivery::Linked);
        assert_eq!(
            delivery(Harness::ClaudeCode, false),
            MentionDelivery::Linked
        );
    }

    fn ranges(text: &str) -> Vec<&str> {
        mentions(text)
            .into_iter()
            .map(|mention| &text[mention.range])
            .collect()
    }

    #[test]
    fn text_without_mentions_has_none() {
        assert!(mentions("").is_empty());
        assert!(mentions("no at sign here").is_empty());
        assert!(mentions("@").is_empty());
        assert!(mentions("@ @  @\n").is_empty());
    }

    #[test]
    fn a_mention_may_open_the_text_or_follow_any_whitespace() {
        assert_eq!(paths("@a.rs"), ["a.rs"]);
        assert_eq!(paths("x\n@b.rs"), ["b.rs"]);
        assert_eq!(paths("x\t@c.rs"), ["c.rs"]);
    }

    #[test]
    fn a_mention_may_follow_an_opening_bracket_or_quote() {
        for opening in ["(", "[", "{", "<", "\"", "'", "`"] {
            assert_eq!(paths(&format!("{opening}@a.rs")), ["a.rs"], "{opening}");
        }
    }

    #[test]
    fn an_at_inside_a_word_is_no_mention() {
        for text in ["me@example.com", "a)@b", "x.@y", "1@2", "ж@файл"] {
            assert!(paths(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn sentence_punctuation_after_a_mention_is_dropped() {
        for (text, path) in [
            ("@a.rs.", "a.rs"),
            ("@a.rs,", "a.rs"),
            ("@a.rs;", "a.rs"),
            ("@a.rs:", "a.rs"),
            ("@a.rs!?", "a.rs"),
            ("@a.rs)]}>", "a.rs"),
            ("@a.rs\"'`", "a.rs"),
        ] {
            assert_eq!(paths(text), [path], "{text}");
        }
    }

    #[test]
    fn punctuation_inside_a_path_is_kept() {
        assert_eq!(paths("@src/a.b.rs"), ["src/a.b.rs"]);
        assert_eq!(paths("@../up/x"), ["../up/x"]);
        assert_eq!(paths("@a(1).txt"), ["a(1).txt"]);
    }

    #[test]
    fn a_mention_of_punctuation_only_is_none() {
        assert!(paths("@... @, @!").is_empty());
    }

    #[test]
    fn the_range_covers_the_at_and_any_quotes() {
        assert_eq!(ranges("see @a.rs, ok"), ["@a.rs"]);
        assert_eq!(ranges("see @\"b c.rs\" ok"), ["@\"b c.rs\""]);
        assert_eq!(ranges("@'d e.md'"), ["@'d e.md'"]);
    }

    #[test]
    fn quoted_mentions_take_either_quote_and_must_close() {
        assert_eq!(paths("@'single quoted.md'"), ["single quoted.md"]);
        assert_eq!(paths("@\"mixed ' quote\""), ["mixed ' quote"]);
        assert!(paths("@'unclosed").is_empty());
        assert!(paths("@\"\"").is_empty(), "empty quotes");
        assert!(paths("@\"   \"").is_empty(), "blank quotes");
    }

    #[test]
    fn mentions_end_at_the_next_at() {
        assert_eq!(paths("@a@b @c"), ["a", "c"]);
    }

    #[test]
    fn many_mentions_are_all_found_in_order() {
        let text = (0..100)
            .map(|index| format!("@f{index}.rs"))
            .collect::<Vec<_>>()
            .join(" ");
        let found = paths(&text);
        assert_eq!(found.len(), 100);
        assert_eq!(found[0], "f0.rs");
        assert_eq!(found[99], "f99.rs");
    }

    #[test]
    fn unicode_and_emoji_paths_keep_their_ranges() {
        let text = "смотри @доки/🎉.md и @\"мои заметки.txt\"";
        assert_eq!(paths(text), ["доки/🎉.md", "мои заметки.txt"]);
        assert_eq!(ranges(text), ["@доки/🎉.md", "@\"мои заметки.txt\""]);
    }

    #[test]
    fn a_very_long_path_is_kept_whole() {
        let path = "d/".repeat(5_000) + "f.rs";
        assert_eq!(paths(&format!("@{path}")), [path]);
    }

    #[test]
    fn no_query_past_the_end_or_inside_a_character() {
        assert_eq!(query_at("", 0, '@'), None);
        assert_eq!(query_at("@a", 3, '@'), None);
        assert_eq!(query_at("ж", 1, '@'), None);
    }

    #[test]
    fn the_query_needs_its_sigil_at_the_start_of_the_word() {
        assert_eq!(query_at("abc", 3, '@'), None);
        assert_eq!(query_at("a@b", 3, '@'), None);
        assert_eq!(
            query_at("@a@b", 4, '@'),
            None,
            "a second sigil ends the query"
        );
        assert_eq!(query_at("x @", 1, '@'), None, "the cursor is before it");
    }

    #[test]
    fn the_query_follows_opening_brackets() {
        assert_eq!(query_at("([@sr", 5, '@'), Some((2..5, "sr".into())));
        assert_eq!(query_at("\"@x", 3, '@'), Some((1..3, "x".into())));
    }

    #[test]
    fn the_query_starts_after_any_whitespace() {
        assert_eq!(query_at("a\n@b", 4, '@'), Some((2..4, "b".into())));
        assert_eq!(
            query_at("a\u{3000}@b", 6, '@'),
            Some((4..6, "b".into())),
            "ideographic space"
        );
    }

    #[test]
    fn the_query_range_runs_to_the_end_of_the_word() {
        assert_eq!(
            query_at("@src/main.rs tail", 1, '@'),
            Some((0..12, String::new()))
        );
        assert_eq!(query_at("@ab", 2, '@'), Some((0..3, "a".into())));
    }

    #[test]
    fn unicode_queries_are_kept() {
        let text = "@доки";
        assert_eq!(
            query_at(text, text.len(), '@'),
            Some((0..text.len(), "доки".into()))
        );
    }

    #[test]
    fn other_sigils_work_the_same_way() {
        assert_eq!(query_at("^open", 5, '^'), Some((0..5, "open".into())));
        assert_eq!(query_at("@open", 5, '^'), None);
    }

    #[test]
    fn paths_with_any_whitespace_are_quoted() {
        assert_eq!(mention_text("a\tb"), "@\"a\tb\" ");
        assert_eq!(mention_text("файл.rs"), "@файл.rs ");
        assert_eq!(mention_text(""), "@ ");
    }

    proptest::proptest! {
        #[test]
        fn every_mentionable_path_reads_back(path in "[^\\x00]{1,40}") {
            let representable = !path.trim().is_empty()
                && !(path.contains('"') && path.contains('\''));
            proptest::prop_assume!(representable);
            let text = mention_text(&path);
            let found = mentions(&text);
            proptest::prop_assert_eq!(found.len(), 1, "{:?}", text);
            proptest::prop_assert_eq!(&found[0].path, &path);
            proptest::prop_assert_eq!(found[0].range.clone(), 0..text.len() - 1);
        }

        #[test]
        fn mentions_point_at_their_text(text in "\\PC{0,80}") {
            let mut previous_end = 0;
            for mention in mentions(&text) {
                proptest::prop_assert!(mention.range.start >= previous_end);
                proptest::prop_assert!(mention.range.end <= text.len());
                let written = text.get(mention.range.clone());
                proptest::prop_assert!(written.is_some_and(|written| written.starts_with('@')));
                proptest::prop_assert!(written.is_some_and(|written| written.contains(&mention.path)));
                proptest::prop_assert!(!mention.path.trim().is_empty());
                previous_end = mention.range.end;
            }
        }

        #[test]
        fn mentions_in_a_sentence_are_found_where_they_were_put(
            before in "[a-z ,.]{0,20}",
            path in "[A-Za-z0-9_./@ -]{1,20}",
            after in "[a-z ,.]{0,20}",
        ) {
            proptest::prop_assume!(!path.trim().is_empty());
            let text = format!("{before} {}{after}", mention_text(&path));
            proptest::prop_assert!(paths(&text).contains(&path), "{:?}", text);
        }

        #[test]
        fn queries_cover_the_cursor(text in "\\PC{0,40}", cursor in 0usize..60) {
            if let Some((range, query)) = query_at(&text, cursor, '@') {
                proptest::prop_assert!(range.start < cursor);
                proptest::prop_assert!(cursor <= range.end && range.end <= text.len());
                let word = text.get(range.clone());
                proptest::prop_assert!(word.is_some_and(|word| word.starts_with('@')));
                proptest::prop_assert!(word.is_some_and(|word| !word.contains(char::is_whitespace)));
                proptest::prop_assert_eq!(text.get(range.start + 1..cursor), Some(query.as_str()));
                proptest::prop_assert!(!query.contains('@'));
            }
        }

        #[test]
        fn typing_after_a_sigil_is_the_query(before in "[a-z]{0,8}( [a-z]{0,8})?", query in "[a-z0-9_./-]{0,12}") {
            let text = format!("{before} @{query}");
            let start = before.len() + 1;
            proptest::prop_assert_eq!(
                query_at(&text, text.len(), '@'),
                Some((start..text.len(), query))
            );
        }
    }

    #[test]
    fn an_at_sign_inside_a_quoted_path_starts_no_mention() {
        assert_eq!(paths("@\"a @b\" and @c"), ["a @b", "c"]);
        assert_eq!(paths("@'x @y.md'"), ["x @y.md"]);
    }

    #[test]
    fn paths_that_would_read_back_short_are_quoted() {
        for (path, text) in [
            ("assets/icon@2x.png", "@\"assets/icon@2x.png\" "),
            ("notes.", "@\"notes.\" "),
            ("draft)", "@\"draft)\" "),
            ("\"quoted\".md", "@'\"quoted\".md' "),
            ("'single'", "@\"'single'\" "),
            ("it's here.md", "@\"it's here.md\" "),
            ("say \"hi\".txt", "@'say \"hi\".txt' "),
        ] {
            assert_eq!(mention_text(path), text, "{path:?}");
            assert_eq!(paths(&mention_text(path)), [path], "{path:?}");
        }
    }

    #[test]
    fn each_quoted_mention_reads_back_as_its_path() {
        for path in ["a b.rs", "dir/with space/x", "мои заметки.md"] {
            assert_eq!(paths(&mention_text(path)), [path]);
        }
    }

    #[test]
    fn depth_counts_folders() {
        assert_eq!(depth("a.rs"), 0);
        assert_eq!(depth("src/a.rs"), 1);
        assert_eq!(depth("a/b/c/d.rs"), 3);
        assert_eq!(depth(""), 0);
    }

    async fn fake_fs(cx: &mut TestAppContext) -> Arc<FakeFs> {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/app",
            json!({
                "README.md": "# App",
                "src": {"main.rs": "fn main() {}", "lib.rs": "pub fn lib() {}"},
                "node_modules": {"left-pad": {"index.js": "module.exports = 1"}},
                "target": {"debug": {"app": "binary"}},
            }),
        )
        .await;
        fs.insert_file("/code/app/logo.png", vec![0xff, 0xd8, 0xff, 0x00])
            .await;
        fs.insert_file(
            "/code/app/big.log",
            vec![b'a'; MAX_EMBEDDED_BYTES as usize + 1],
        )
        .await;
        fs
    }

    #[gpui::test]
    async fn mentioned_files_travel_with_the_prompt(cx: &mut TestAppContext) {
        let fs: Arc<dyn Fs> = fake_fs(cx).await;
        let text = "compare @src/main.rs with @src/lib.rs, @src/main.rs again, @logo.png, \
            @big.log, @src and @missing.rs";
        let blocks = prompt_blocks(
            text,
            Path::new("/code/app"),
            MentionDelivery::Embedded,
            Some(fs.clone()),
        )
        .await;
        let summary = blocks
            .iter()
            .map(|block| match block {
                ContentBlock::Text(text) => format!("text: {}", text.text),
                ContentBlock::Resource(resource) => match &resource.resource {
                    schema::EmbeddedResourceResource::TextResourceContents(contents) => {
                        format!("embedded: {} {}", contents.uri, contents.text)
                    }
                    _ => "embedded blob".to_string(),
                },
                ContentBlock::ResourceLink(link) => {
                    format!("link: {} {} {:?}", link.name, link.uri, link.title)
                }
                _ => "other".to_string(),
            })
            .collect::<Vec<_>>();
        assert_eq!(
            summary,
            [
                format!("text: {text}"),
                "embedded: file:///code/app/src/main.rs fn main() {}".to_string(),
                "embedded: file:///code/app/src/lib.rs pub fn lib() {}".to_string(),
                "link: logo.png file:///code/app/logo.png Some(\"logo.png\")".to_string(),
                "link: big.log file:///code/app/big.log Some(\"big.log\")".to_string(),
                "link: src file:///code/app/src Some(\"src\")".to_string(),
            ]
        );

        let linked = prompt_blocks(
            "read @src/main.rs",
            Path::new("/code/app"),
            MentionDelivery::Linked,
            Some(fs.clone()),
        )
        .await;
        assert!(matches!(&linked[1], ContentBlock::ResourceLink(link)
            if link.uri == "file:///code/app/src/main.rs" && link.size == Some(12)));
        assert_eq!(linked.len(), 2);

        for (delivery, fs) in [
            (MentionDelivery::InText, Some(fs.clone())),
            (MentionDelivery::Embedded, None),
        ] {
            let blocks =
                prompt_blocks("read @src/main.rs", Path::new("/code/app"), delivery, fs).await;
            assert_eq!(blocks.len(), 1, "{delivery:?}");
        }
    }

    #[gpui::test]
    async fn the_index_skips_build_output_and_stays_bounded(cx: &mut TestAppContext) {
        let fs: Arc<dyn Fs> = fake_fs(cx).await;
        let index = FileIndex::build(fs.clone(), PathBuf::from("/code/app"), 100).await;
        let cancel = AtomicBool::new(false);
        let all = index
            .search("", 100, &cancel, cx.executor())
            .await
            .into_iter()
            .map(|found| found.string)
            .collect::<Vec<_>>();
        assert_eq!(
            all,
            [
                "README.md",
                "big.log",
                "logo.png",
                "src/",
                "src/lib.rs",
                "src/main.rs"
            ]
        );
        assert!(!index.truncated);

        let found = index.search("mainrs", 10, &cancel, cx.executor()).await;
        assert_eq!(found[0].string, "src/main.rs");
        assert!(!found[0].positions.is_empty());

        let small = FileIndex::build(fs.clone(), PathBuf::from("/code/app"), 2).await;
        assert_eq!(small.len(), 2);
        assert!(small.truncated);
        assert_eq!(
            small
                .search("", 10, &cancel, cx.executor())
                .await
                .into_iter()
                .map(|found| found.string)
                .collect::<Vec<_>>(),
            ["README.md", "big.log"]
        );

        let missing = FileIndex::build(fs, PathBuf::from("/nowhere"), 100).await;
        assert!(missing.is_empty());
    }

    #[gpui::test]
    async fn a_huge_folder_is_walked_only_up_to_the_limit(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        let mut tree = serde_json::Map::new();
        for directory in 0..30 {
            let files = (0..100)
                .map(|file| (format!("file{file}.rs"), json!("")))
                .collect::<serde_json::Map<_, _>>();
            tree.insert(format!("module{directory}"), json!(files));
        }
        fs.insert_tree("/mono", serde_json::Value::Object(tree))
            .await;
        let fs: Arc<dyn Fs> = fs;
        let index = FileIndex::build(fs.clone(), PathBuf::from("/mono"), 250).await;
        assert_eq!(index.len(), 250);
        assert!(index.truncated);
        let walked = walk(&fs, Path::new("/mono"), 250).await;
        assert_eq!(walked.len(), 250, "the walk stops at the limit");

        let cancel = AtomicBool::new(true);
        let cancelled = index.search("file", 10, &cancel, cx.executor()).await;
        assert!(cancelled.len() <= 10);
    }

    macro_rules! men_ext_paths {
        ($name:ident, $text:expr, $expected:expr) => {
            #[test]
            fn $name() {
                let expected: &[&str] = &$expected;
                let found = paths($text);
                let actual: Vec<&str> = found.iter().map(String::as_str).collect();
                assert_eq!(actual.as_slice(), expected, "{:?}", $text);
            }
        };
    }

    men_ext_paths!(men_ext_single_path, "@a.rs", ["a.rs"]);
    men_ext_paths!(men_ext_after_text, "see @a.rs", ["a.rs"]);
    men_ext_paths!(men_ext_after_space, "see @a.rs now", ["a.rs"]);
    men_ext_paths!(men_ext_after_at_start, "@a.rs", ["a.rs"]);
    men_ext_paths!(men_ext_at_inside_word_rejected, "see@a.rs", []);
    men_ext_paths!(men_ext_after_paren_before_comma, "(@a.rs),", ["a.rs"]);
    men_ext_paths!(men_ext_inside_brackets, "[@a.rs]", ["a.rs"]);
    men_ext_paths!(men_ext_inside_braces, "{@b.rs}", ["b.rs"]);
    men_ext_paths!(men_ext_inside_angles, "<@c.rs>", ["c.rs"]);
    men_ext_paths!(men_ext_inside_double_quotes, "\"@d.rs\"", ["d.rs"]);
    men_ext_paths!(men_ext_inside_single_quotes, "'@e.rs'", ["e.rs"]);
    men_ext_paths!(men_ext_inside_backticks, "`@f.rs`", ["f.rs"]);
    men_ext_paths!(men_ext_dot_punctuation_trimmed, "@a.rs.", ["a.rs"]);
    men_ext_paths!(
        men_ext_colon_punctuation_trimmed,
        "@src/a.rs:",
        ["src/a.rs"]
    );
    men_ext_paths!(men_ext_exclamation_trimmed, "@a.rs!", ["a.rs"]);
    men_ext_paths!(men_ext_question_trimmed, "@a.rs?", ["a.rs"]);
    men_ext_paths!(men_ext_mixed_punctuation_trimmed, "@a.rs,;:!?)", ["a.rs"]);
    men_ext_paths!(men_ext_dash_inside_kept, "@my-file.rs", ["my-file.rs"]);
    men_ext_paths!(
        men_ext_dots_inside_kept,
        "@src/lib.v2.rs",
        ["src/lib.v2.rs"]
    );
    men_ext_paths!(men_ext_parent_kept, "@../shared/a.rs", ["../shared/a.rs"]);
    men_ext_paths!(men_ext_trailing_dot_only_trimmed, "@notes.", ["notes"]);
    men_ext_paths!(
        men_ext_quoted_space_path,
        "@\"my notes.md\"",
        ["my notes.md"]
    );
    men_ext_paths!(men_ext_quoted_at_inside, "@\"a@b.md\"", ["a@b.md"]);
    men_ext_paths!(men_ext_quoted_single, "@'a b.md'", ["a b.md"]);
    men_ext_paths!(
        men_ext_quoted_unicode,
        "@\"мои заметки.md\"",
        ["мои заметки.md"]
    );
    men_ext_paths!(men_ext_quoted_empty_rejected, "@\"\"", []);
    men_ext_paths!(men_ext_quoted_blank_rejected, "@\"   \"", []);
    men_ext_paths!(men_ext_unclosed_quote_rejected, "@\"a b", []);
    men_ext_paths!(men_ext_two_mentions, "@a.rs @b.rs", ["a.rs", "b.rs"]);
    men_ext_paths!(
        men_ext_two_mentions_newline,
        "@a.rs\n@b.rs",
        ["a.rs", "b.rs"]
    );
    men_ext_paths!(men_ext_mention_after_tab, "a\t@b.rs", ["b.rs"]);
    men_ext_paths!(
        men_ext_mention_after_ideographic_space,
        "a\u{3000}@b.rs",
        ["b.rs"]
    );
    men_ext_paths!(men_ext_unicode_path, "@файл/🎉.md", ["файл/🎉.md"]);
    men_ext_paths!(men_ext_at_only, "@", []);
    men_ext_paths!(men_ext_at_then_space, "@ a.rs", []);
    men_ext_paths!(men_ext_mail_address_ignored, "mail@host.com", []);
    men_ext_paths!(men_ext_mail_then_mention, "mail@host.com @ok.rs", ["ok.rs"]);
    men_ext_paths!(men_ext_punctuation_only, "@... @,", []);
    men_ext_paths!(men_ext_two_ats_adjacent, "@@b", []);
    men_ext_paths!(
        men_ext_quoted_then_adjacent_mention,
        "@\"a b\"@c",
        ["a b", "c"]
    );
    men_ext_paths!(men_ext_edge_trailing_quote_kept, "@a\")", ["a"]);

    macro_rules! men_ext_query {
        ($name:ident, $text:expr, $cursor:expr, $sigil:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(query_at($text, $cursor, $sigil), $expected, "{:?}", $text);
            }
        };
    }

    men_ext_query!(men_ext_query_empty_text, "", 0, '@', None);
    men_ext_query!(
        men_ext_query_lone_sigil,
        "@",
        1,
        '@',
        Some((0..1, String::new()))
    );
    men_ext_query!(
        men_ext_query_empty_query_midword,
        "@a",
        1,
        '@',
        Some((0..2, String::new()))
    );
    men_ext_query!(
        men_ext_query_complete_word,
        "@a",
        2,
        '@',
        Some((0..2, "a".into()))
    );
    men_ext_query!(
        men_ext_query_after_paren,
        "(@a",
        3,
        '@',
        Some((1..3, "a".into()))
    );
    men_ext_query!(
        men_ext_query_range_to_whitespace,
        "[@a/b]",
        5,
        '@',
        Some((1..6, "a/b".into()))
    );
    men_ext_query!(
        men_ext_query_empty_after_sigil_before_word,
        "a @b c",
        3,
        '@',
        Some((2..4, String::new()))
    );
    men_ext_query!(
        men_ext_query_typed_letter,
        "a @b c",
        4,
        '@',
        Some((2..4, "b".into()))
    );
    men_ext_query!(
        men_ext_query_after_tab,
        "a\t@b",
        4,
        '@',
        Some((2..4, "b".into()))
    );
    men_ext_query!(
        men_ext_query_unicode_word,
        "ж @п",
        6,
        '@',
        Some((3..6, "п".into()))
    );
    men_ext_query!(men_ext_query_past_end, "abc", 4, '@', None);
    men_ext_query!(men_ext_query_mid_character, "ж", 1, '@', None);
    men_ext_query!(men_ext_query_word_without_sigil, "abc", 3, '@', None);
    men_ext_query!(men_ext_query_sigil_in_middle, "a@b", 3, '@', None);
    men_ext_query!(men_ext_query_second_sigil, "@a@b", 4, '@', None);
    men_ext_query!(
        men_ext_query_caret_sigil,
        "^open",
        5,
        '^',
        Some((0..5, "open".into()))
    );
    men_ext_query!(men_ext_query_wrong_sigil, "@open", 5, '^', None);
    men_ext_query!(
        men_ext_query_bare_caret,
        "x ^",
        3,
        '^',
        Some((2..3, String::new()))
    );
    men_ext_query!(
        men_ext_query_slash_sigil,
        "x /abc tail",
        6,
        '/',
        Some((2..6, "abc".into()))
    );
    men_ext_query!(
        men_ext_query_multiple_openers,
        "([{@x",
        5,
        '@',
        Some((3..5, "x".into()))
    );
    men_ext_query!(
        men_ext_query_backtick_opener,
        "`@y",
        3,
        '@',
        Some((1..3, "y".into()))
    );
    men_ext_query!(men_ext_query_cursor_before_sigil, " @", 0, '@', None);
    men_ext_query!(
        men_ext_query_cursor_right_after_space,
        " @",
        2,
        '@',
        Some((1..2, String::new()))
    );
    men_ext_query!(men_ext_query_sigil_not_at_word_start, "a b@c", 5, '@', None);

    macro_rules! men_ext_mention_text {
        ($name:ident, $path:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(mention_text($path), $expected);
                assert_eq!(paths(&mention_text($path)), [$path], "{:?}", $path);
            }
        };
    }

    men_ext_mention_text!(men_ext_text_plain, "a.rs", "@a.rs ");
    men_ext_mention_text!(men_ext_text_nested, "src/lib.rs", "@src/lib.rs ");
    men_ext_mention_text!(men_ext_text_space, "a b.rs", "@\"a b.rs\" ");
    men_ext_mention_text!(men_ext_text_tab, "a\tb", "@\"a\tb\" ");
    men_ext_mention_text!(men_ext_text_newline, "a\nb", "@\"a\nb\" ");
    men_ext_mention_text!(men_ext_text_trailing_dot, "a.", "@\"a.\" ");
    men_ext_mention_text!(men_ext_text_trailing_comma, "a,", "@\"a,\" ");
    men_ext_mention_text!(men_ext_text_trailing_paren, "a)", "@\"a)\" ");
    men_ext_mention_text!(men_ext_text_trailing_at, "a@b", "@\"a@b\" ");
    men_ext_mention_text!(men_ext_text_leading_quote, "\"a", "@'\"a' ");
    men_ext_mention_text!(men_ext_text_double_quote_inside, "a\"b", "@a\"b ");
    men_ext_mention_text!(men_ext_text_single_quote_inside, "a'b", "@a'b ");
    men_ext_mention_text!(men_ext_text_single_quoted_path, "'a'", "@\"'a'\" ");
    men_ext_mention_text!(men_ext_text_unicode_plain, "ж/файл", "@ж/файл ");

    macro_rules! men_ext_delivery {
        ($name:ident, $harness:expr, $embedded:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(delivery($harness, $embedded), $expected);
            }
        };
    }

    men_ext_delivery!(
        men_ext_delivery_omp_embedded,
        Harness::Omp,
        true,
        MentionDelivery::InText
    );
    men_ext_delivery!(
        men_ext_delivery_omp_linked,
        Harness::Omp,
        false,
        MentionDelivery::InText
    );
    men_ext_delivery!(
        men_ext_delivery_claude_embedded,
        Harness::ClaudeCode,
        true,
        MentionDelivery::Embedded
    );
    men_ext_delivery!(
        men_ext_delivery_claude_linked,
        Harness::ClaudeCode,
        false,
        MentionDelivery::Linked
    );
    men_ext_delivery!(
        men_ext_delivery_codex_embedded,
        Harness::Codex,
        true,
        MentionDelivery::Embedded
    );
    men_ext_delivery!(
        men_ext_delivery_codex_linked,
        Harness::Codex,
        false,
        MentionDelivery::Linked
    );
    men_ext_delivery!(
        men_ext_delivery_kiro_embedded,
        Harness::KiroCli,
        true,
        MentionDelivery::Embedded
    );
    men_ext_delivery!(
        men_ext_delivery_kiro_linked,
        Harness::KiroCli,
        false,
        MentionDelivery::Linked
    );

    macro_rules! men_ext_depth {
        ($name:ident, $path:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(depth($path), $expected);
            }
        };
    }

    men_ext_depth!(men_ext_depth_root_file, "a.rs", 0);
    men_ext_depth!(men_ext_depth_one_folder, "src/a.rs", 1);
    men_ext_depth!(men_ext_depth_two_folders, "src/foo/a.rs", 2);
    men_ext_depth!(men_ext_depth_three_folders, "a/b/c/d.rs", 3);
    men_ext_depth!(men_ext_depth_empty, "", 0);
    men_ext_depth!(men_ext_depth_leading_slash, "/a.rs", 1);
    men_ext_depth!(men_ext_depth_trailing_slash, "src/", 1);
    men_ext_depth!(men_ext_depth_double_slash, "src//a.rs", 2);

    #[test]
    fn men_ext_ranges_include_the_at_and_quotes() {
        assert_eq!(ranges("see (@a.rs), ok"), ["@a.rs"]);
        assert_eq!(ranges("see @'b c.rs' ok"), ["@'b c.rs'"]);
        assert_eq!(ranges("see @доки/🎉.md ok"), ["@доки/🎉.md"]);
        assert_eq!(ranges("a @b.rs @c.rs"), ["@b.rs", "@c.rs"]);
    }

    #[gpui::test]
    async fn men_ext_embedded_deduplicates_repeated_mentions(cx: &mut TestAppContext) {
        let fs: Arc<dyn Fs> = fake_fs(cx).await;
        let blocks = prompt_blocks(
            "compare @src/main.rs and @src/main.rs again",
            Path::new("/code/app"),
            MentionDelivery::Embedded,
            Some(fs),
        )
        .await;
        assert_eq!(blocks.len(), 2);
        assert!(matches!(&blocks[1], ContentBlock::Resource(_)));
    }

    #[gpui::test]
    async fn men_ext_folders_are_linked_and_missing_paths_stay_text(cx: &mut TestAppContext) {
        let fs: Arc<dyn Fs> = fake_fs(cx).await;
        for delivery in [MentionDelivery::Embedded, MentionDelivery::Linked] {
            let blocks = prompt_blocks(
                "look at @src/ and @src and @missing.rs",
                Path::new("/code/app"),
                delivery,
                Some(fs.clone()),
            )
            .await;
            assert_eq!(blocks.len(), 2, "{delivery:?}");
            let ContentBlock::ResourceLink(link) = &blocks[1] else {
                panic!("expected a resource link, got {:?}", blocks[1]);
            };
            assert_eq!(link.name, "src");
            assert_eq!(link.uri, "file:///code/app/src");
            assert_eq!(link.size, None);
        }
    }

    #[gpui::test]
    async fn men_ext_linked_small_file_names_uri_and_size(cx: &mut TestAppContext) {
        let fs: Arc<dyn Fs> = fake_fs(cx).await;
        let blocks = prompt_blocks(
            "read @README.md",
            Path::new("/code/app"),
            MentionDelivery::Linked,
            Some(fs),
        )
        .await;
        assert_eq!(blocks.len(), 2);
        let ContentBlock::ResourceLink(link) = &blocks[1] else {
            panic!("expected a resource link, got {:?}", blocks[1]);
        };
        assert_eq!(link.name, "README.md");
        assert_eq!(link.uri, "file:///code/app/README.md");
        assert_eq!(link.title.as_deref(), Some("README.md"));
        assert_eq!(link.size, Some(5));
    }

    #[gpui::test]
    async fn men_ext_embedded_embeds_text_contents_and_uri(cx: &mut TestAppContext) {
        let fs: Arc<dyn Fs> = fake_fs(cx).await;
        let blocks = prompt_blocks(
            "read @src/main.rs",
            Path::new("/code/app"),
            MentionDelivery::Embedded,
            Some(fs),
        )
        .await;
        assert_eq!(blocks.len(), 2);
        let ContentBlock::Resource(resource) = &blocks[1] else {
            panic!("expected an embedded resource, got {:?}", blocks[1]);
        };
        match &resource.resource {
            schema::EmbeddedResourceResource::TextResourceContents(contents) => {
                assert_eq!(contents.uri, "file:///code/app/src/main.rs");
                assert_eq!(contents.text, "fn main() {}");
            }
            other => panic!("expected text contents, got {other:?}"),
        }
    }

    #[gpui::test]
    async fn men_ext_oversized_file_is_linked_even_when_embedded(cx: &mut TestAppContext) {
        let fs: Arc<dyn Fs> = fake_fs(cx).await;
        let blocks = prompt_blocks(
            "read @big.log",
            Path::new("/code/app"),
            MentionDelivery::Embedded,
            Some(fs),
        )
        .await;
        assert_eq!(blocks.len(), 2);
        let ContentBlock::ResourceLink(link) = &blocks[1] else {
            panic!("expected a resource link, got {:?}", blocks[1]);
        };
        assert_eq!(link.name, "big.log");
        assert_eq!(link.size, Some(MAX_EMBEDDED_BYTES as i64 + 1));
    }

    #[gpui::test]
    async fn men_ext_in_text_delivery_keeps_only_the_prompt_text(cx: &mut TestAppContext) {
        let fs: Arc<dyn Fs> = fake_fs(cx).await;
        let text = "read @src/main.rs";
        let blocks = prompt_blocks(
            text,
            Path::new("/code/app"),
            MentionDelivery::InText,
            Some(fs),
        )
        .await;
        assert_eq!(blocks.len(), 1);
        assert!(matches!(&blocks[0], ContentBlock::Text(block) if block.text == text));
    }

    #[gpui::test]
    async fn men_ext_no_file_system_keeps_only_the_prompt_text(cx: &mut TestAppContext) {
        let _ = cx;
        let text = "read @src/main.rs";
        for delivery in [
            MentionDelivery::Embedded,
            MentionDelivery::Linked,
            MentionDelivery::InText,
        ] {
            let blocks = prompt_blocks(text, Path::new("/code/app"), delivery, None).await;
            assert_eq!(blocks.len(), 1, "{delivery:?}");
        }
    }

    #[gpui::test]
    async fn men_ext_at_most_thirty_two_files_are_attached(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        let files: serde_json::Map<String, serde_json::Value> = (0..40)
            .map(|index| (format!("f{index:02}.rs"), json!("x")))
            .collect();
        fs.insert_tree("/many", serde_json::Value::Object(files))
            .await;
        let fs: Arc<dyn Fs> = fs;
        let text = (0..40)
            .map(|index| format!("@f{index:02}.rs"))
            .collect::<Vec<_>>()
            .join(" ");
        let blocks = prompt_blocks(
            &text,
            Path::new("/many"),
            MentionDelivery::Embedded,
            Some(fs),
        )
        .await;
        assert_eq!(blocks.len(), 1 + 32);
    }

    #[gpui::test]
    async fn men_ext_custom_root_links_quoted_unicode_path(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/repo", json!({"мои заметки.md": "hello"}))
            .await;
        let fs: Arc<dyn Fs> = fs;
        let blocks = prompt_blocks(
            "@\"мои заметки.md\"",
            Path::new("/repo"),
            MentionDelivery::Linked,
            Some(fs),
        )
        .await;
        assert_eq!(blocks.len(), 2);
        let ContentBlock::ResourceLink(link) = &blocks[1] else {
            panic!("expected a resource link, got {:?}", blocks[1]);
        };
        assert_eq!(link.name, "мои заметки.md");
        assert_eq!(link.title.as_deref(), Some("мои заметки.md"));
        assert_eq!(link.size, Some(5));
        assert!(link.uri.starts_with("file:///repo/"));
    }

    #[gpui::test]
    async fn men_ext_index_search_matches_unicode_names(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/repo",
            json!({"README.md": "", "src": {"файл.rs": ""}, "файл.md": ""}),
        )
        .await;
        let fs: Arc<dyn Fs> = fs;
        let index = FileIndex::build(fs, PathBuf::from("/repo"), 100).await;
        let cancel = AtomicBool::new(false);
        let found = index.search("файл", 10, &cancel, cx.executor()).await;
        let names = found
            .iter()
            .map(|found| found.string.as_str())
            .collect::<Vec<_>>();
        assert_eq!(found.len(), 2, "{names:?}");
        assert!(names.contains(&"файл.md"));
        assert!(names.contains(&"src/файл.rs"));
        assert!(found.iter().all(|found| !found.positions.is_empty()));
    }

    #[gpui::test]
    async fn men_ext_index_empty_query_keeps_shallow_order_and_limit(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/repo",
            json!({"a.rs": "", "b.rs": "", "dir": {"c.rs": "", "d.rs": ""}}),
        )
        .await;
        let fs: Arc<dyn Fs> = fs;
        let index = FileIndex::build(fs, PathBuf::from("/repo"), 100).await;
        let cancel = AtomicBool::new(false);
        let found = index
            .search("", 3, &cancel, cx.executor())
            .await
            .into_iter()
            .map(|found| found.string)
            .collect::<Vec<_>>();
        assert_eq!(found, ["a.rs", "b.rs", "dir/"]);
        assert_eq!(index.len(), 5);
        assert!(!index.truncated);
    }

    #[gpui::test]
    async fn men_ext_index_marks_truncation_at_the_limit(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/repo", json!({"a.rs": "", "b.rs": "", "c.rs": ""}))
            .await;
        let fs: Arc<dyn Fs> = fs;
        let exact = FileIndex::build(fs.clone(), PathBuf::from("/repo"), 3).await;
        assert_eq!(exact.len(), 3);
        assert!(!exact.truncated);
        let short = FileIndex::build(fs, PathBuf::from("/repo"), 2).await;
        assert_eq!(short.len(), 2);
        assert!(short.truncated);
    }

    #[test]
    fn men_ext_deep_path_is_found_whole() {
        let path = "a/b/c/файл.md";
        assert_eq!(paths(&format!("look @{path}")), [path]);
        assert_eq!(mention_text(path), format!("@{path} "));
    }

    #[test]
    fn men_ext_quoted_path_with_apostrophe_reads_back() {
        let path = "it's here.md";
        assert_eq!(mention_text(path), "@\"it's here.md\" ");
        assert_eq!(paths(&mention_text(path)), [path]);
    }

    #[test]
    fn men_ext_quoted_path_without_apostrophe_reads_back() {
        let path = "say \"hi\".txt";
        assert_eq!(mention_text(path), "@'say \"hi\".txt' ");
        assert_eq!(paths(&mention_text(path)), [path]);
    }

    #[test]
    fn men_ext_query_describes_word_at_each_cursor_offset() {
        let text = "fix @src/main.rs now";
        for (cursor, expected) in [
            (3usize, None),
            (4, None),
            (5, Some((4..16, String::new()))),
            (6, Some((4..16, "s".into()))),
            (8, Some((4..16, "src".into()))),
            (12, Some((4..16, "src/mai".into()))),
            (16, Some((4..16, "src/main.rs".into()))),
            (17, None),
        ] {
            assert_eq!(query_at(text, cursor, '@'), expected, "cursor {cursor}");
        }
    }
}
