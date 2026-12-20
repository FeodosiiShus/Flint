//! Files mentioned in a prompt as `@path`: finding them while the user types,
//! and handing them to the agent the way it reads them best.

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
                let Some(close) = quoted.find(quote) else {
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

/// The prompt for `text`: the text as typed, then each mentioned file that
/// exists. A mention of something that is not a file stays plain text.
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
            Ok(Some(metadata)) if !metadata.is_dir => metadata,
            _ => continue,
        };
        let Ok(uri) = url::Url::from_file_path(&path) else {
            continue;
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| mention.path.clone());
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

/// The files of a session's folder, for the `@` picker. Built once in the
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
        paths.sort_by(|left, right| depth(left).cmp(&depth(right)).then_with(|| left.cmp(right)));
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
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root)
        .stdin(util::command::Stdio::null())
        .output()
        .await;
    match output {
        Ok(output) if output.status.success() => Some(
            output
                .stdout
                .split(|byte| *byte == 0)
                .filter(|path| !path.is_empty())
                .map(|path| String::from_utf8_lossy(path).into_owned())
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
                Some((start..text.len(), query.clone()))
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
}
