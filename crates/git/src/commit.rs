use crate::{
    BuildCommitPermalinkParams, GitHostingProviderRegistry, GitRemote, Oid, parse_git_remote_url,
    repository::GitBinary, status::StatusCode,
};
use anyhow::{Context as _, Result};
use collections::{HashMap, HashSet};
use file_content::{ByteContent, decode_byte_header};
use gpui::SharedString;
use smol::io::{AsyncBufReadExt as _, AsyncReadExt as _};
use std::{str::FromStr, sync::Arc};
use util::command::Stdio;

#[derive(Clone, Debug, Default)]
pub struct ParsedCommitMessage {
    pub message: SharedString,
    pub permalink: Option<url::Url>,
    pub pull_request: Option<crate::hosting_provider::PullRequest>,
    pub remote: Option<GitRemote>,
}

impl ParsedCommitMessage {
    pub fn subject(&self) -> &str {
        self.message.lines().next().unwrap_or_default().trim_end()
    }

    pub fn body(&self) -> &str {
        match self.message.split_once('\n') {
            Some((_, body)) => body.trim_start_matches('\n'),
            None => "",
        }
    }

    pub fn parse(
        sha: String,
        message: String,
        remote_url: Option<&str>,
        provider_registry: Option<Arc<GitHostingProviderRegistry>>,
    ) -> Self {
        if let Some((hosting_provider, remote)) = provider_registry
            .and_then(|reg| remote_url.and_then(|url| parse_git_remote_url(reg, url)))
        {
            let pull_request = hosting_provider.extract_pull_request(&remote, &message);
            Self {
                message: message.into(),
                permalink: Some(
                    hosting_provider
                        .build_commit_permalink(&remote, BuildCommitPermalinkParams { sha: &sha }),
                ),
                pull_request,
                remote: Some(GitRemote {
                    host: hosting_provider,
                    owner: remote.owner.into(),
                    repo: remote.repo.into(),
                }),
            }
        } else {
            Self {
                message: message.into(),
                ..Default::default()
            }
        }
    }
}

pub(crate) async fn get_messages(git: &GitBinary, shas: &[Oid]) -> Result<HashMap<Oid, String>> {
    if shas.is_empty() {
        return Ok(HashMap::default());
    }

    let output = if cfg!(windows) {
        // Windows has a maximum invocable command length, so we chunk the input.
        // Actual max is 32767, but we leave some room for the rest of the command as we aren't in precise control of what std might do here
        const MAX_CMD_LENGTH: usize = 30000;
        // 40 bytes of hash, 2 quotes and a separating space
        const SHA_LENGTH: usize = 40 + 2 + 1;
        const MAX_ENTRIES_PER_INVOCATION: usize = MAX_CMD_LENGTH / SHA_LENGTH;

        let mut result = vec![];
        for shas in shas.chunks(MAX_ENTRIES_PER_INVOCATION) {
            let partial = get_messages_impl(git, shas).await?;
            result.extend(partial);
        }
        result
    } else {
        get_messages_impl(git, shas).await?
    };

    Ok(shas
        .iter()
        .cloned()
        .zip(output)
        .collect::<HashMap<Oid, String>>())
}

pub(crate) async fn get_tag_names(
    git: &GitBinary,
    shas: &[Oid],
) -> Result<HashMap<Oid, Vec<String>>> {
    if shas.is_empty() {
        return Ok(HashMap::default());
    }

    let output = git
        .build_command(&[
            "for-each-ref",
            "refs/tags",
            "--sort=-creatordate",
            "--format=%(objectname)%00%(*objectname)%00%(refname:strip=2)",
        ])
        .output()
        .await
        .context("starting git for-each-ref process")?;
    anyhow::ensure!(
        output.status.success(),
        "'git for-each-ref' failed with error {:?}",
        String::from_utf8_lossy(&output.stderr)
    );

    Ok(parse_tag_names(
        &String::from_utf8_lossy(&output.stdout),
        shas,
    ))
}

fn parse_tag_names(output: &str, shas: &[Oid]) -> HashMap<Oid, Vec<String>> {
    let shas = shas.iter().copied().collect::<HashSet<_>>();
    let mut result = HashMap::<Oid, Vec<String>>::default();

    for line in output.lines() {
        let mut fields = line.split('\0');
        let object_sha = fields.next();
        let peeled_sha = fields.next().filter(|sha| !sha.is_empty());
        let Some(sha) = peeled_sha
            .or(object_sha)
            .and_then(|sha| Oid::from_str(sha).ok())
        else {
            continue;
        };
        let Some(tag_name) = fields.next().filter(|tag_name| !tag_name.is_empty()) else {
            continue;
        };
        result.entry(sha).or_default().push(tag_name.to_string());
    }

    result.retain(|sha, _| shas.contains(sha));
    result
}

async fn get_messages_impl(git: &GitBinary, shas: &[Oid]) -> Result<Vec<String>> {
    // Only NUL cannot occur in a commit message.
    let output = git
        .build_command(&["show"])
        .arg("-s")
        .arg("--format=%B%x00")
        .args(shas.iter().map(ToString::to_string))
        .output()
        .await
        .context("starting git show process")?;
    anyhow::ensure!(
        output.status.success(),
        "'git show' failed with error {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim()
        .split_terminator('\0')
        .map(|str| str.trim().replace("<", "&lt;").replace(">", "&gt;"))
        .collect::<Vec<_>>())
}

/// One file of a diff between two checkpoints, with the text it had at both.
#[derive(Debug)]
pub struct CheckpointFile {
    pub path: crate::repository::RepoPath,
    /// The path before a rename or a copy.
    pub renamed_from: Option<crate::repository::RepoPath>,
    pub old_content: Option<Vec<u8>>,
    pub new_content: Option<Vec<u8>>,
    pub is_binary: bool,
}

pub(crate) const GITLINK_MODE: &str = "160000";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommitDiffObjectKind {
    Blob,
    Gitlink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CommitDiffObject<'a> {
    pub oid: &'a str,
    pub kind: CommitDiffObjectKind,
}

/// One file of a raw diff, as it stands at the path after the change.
/// A renamed or copied file lists its old path too, and git gives both paths
/// as their own fields, so a path with a space or a line that looks like a
/// patch header can never be mistaken for one.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CommitDiffEntry<'a> {
    pub path: &'a [u8],
    pub status: StatusCode,
    pub old_object: Option<CommitDiffObject<'a>>,
    pub new_object: Option<CommitDiffObject<'a>>,
    pub old_path: Option<&'a [u8]>,
}

/// The files that differ between two checkpoints, with their texts. The
/// listing comes from `git diff --raw -z`, so file text is never part of it.
pub(crate) async fn read_checkpoint_files(
    git: &GitBinary,
    base: &crate::repository::GitRepositoryCheckpoint,
    target: &crate::repository::GitRepositoryCheckpoint,
) -> Result<Vec<CheckpointFile>> {
    let listing = git
        .build_command(&[
            "diff",
            "--raw",
            "--no-abbrev",
            "-z",
            "--find-renames",
            &base.commit_sha.to_string(),
            &target.commit_sha.to_string(),
            "--",
        ])
        .output()
        .await?;
    anyhow::ensure!(
        listing.status.success(),
        "git diff failed: {}",
        String::from_utf8_lossy(&listing.stderr)
    );
    let listing = listing.stdout;
    let mut changes = Vec::new();
    for change in parse_git_diff_raw(&listing) {
        match change {
            Ok(change) => changes.push(change),
            Err(error) => log::warn!("a checkpoint diff entry could not be read: {error:#}"),
        }
    }
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    use crate::repository::RepoPath;
    use futures::AsyncWriteExt as _;

    let (mut process, mut stdin, mut stdout) = start_cat_file(&git)?;
    let mut info_line = String::new();
    let mut newline = [b'\0'];
    let mut files = Vec::with_capacity(changes.len());
    for change in changes {
        // One bad path or blob must not lose the rest of the card: keep the
        // file as a note row (unknown text) and go on with the next one.
        let path = match RepoPath::from_unix_bytes(change.path) {
            Ok(path) => path,
            Err(error) => {
                // A name that is not UTF-8 cannot be a RepoPath; show it
                // lossily as a note row instead of dropping the file.
                log::warn!("a checkpoint file has a non-UTF-8 path: {error:#}");
                let lossy = String::from_utf8_lossy(change.path).into_owned();
                files.push(note_file(RepoPath::from_lossy_unix(&lossy), None));
                continue;
            }
        };
        let renamed_from = match change
            .old_path
            .filter(|old| *old != change.path)
            .map(RepoPath::from_unix_bytes)
            .transpose()
        {
            Ok(renamed_from) => renamed_from,
            Err(error) => {
                log::warn!("a checkpoint rename has a non-UTF-8 old path: {error:#}");
                let lossy = match change.old_path {
                    Some(old) => String::from_utf8_lossy(old).into_owned(),
                    None => String::new(),
                };
                files.push(note_file(path, Some(RepoPath::from_lossy_unix(&lossy))));
                continue;
            }
        };
        let mut has_blobs = false;
        for object in [change.new_object, change.old_object].into_iter().flatten() {
            if object.kind == CommitDiffObjectKind::Blob {
                stdin.write_all(object.oid.as_bytes()).await?;
                stdin.write_all(b"\n").await?;
                has_blobs = true;
            }
        }
        if has_blobs {
            stdin.flush().await?;
        }
        let new =
            load_commit_object(change.new_object, &mut stdout, &mut info_line, &mut newline).await;
        let old =
            load_commit_object(change.old_object, &mut stdout, &mut info_line, &mut newline).await;
        let (new, old) = match (new, old) {
            (Ok(new), Ok(old)) => (new, old),
            (Err(error), _) | (_, Err(error)) => {
                log::warn!(
                    "a checkpoint blob of {} could not be read: {error:#}",
                    path.as_unix_str()
                );
                files.push(note_file(path.clone(), renamed_from.clone()));
                // The failed blob may still be queued in the batch stream:
                // restart it so the next file does not read shifted bytes.
                drop(stdin);
                drop(stdout);
                let _ = process.kill();
                drop(process);
                let restarted = start_cat_file(&git);
                match restarted {
                    Ok((next_process, next_stdin, next_stdout)) => {
                        process = next_process;
                        stdin = next_stdin;
                        stdout = next_stdout;
                    }
                    Err(restart_error) => {
                        log::warn!("restarting git cat-file failed: {restart_error:#}");
                        return Err(restart_error);
                    }
                }
                continue;
            }
        };
        let is_binary =
            old.as_ref().is_some_and(|o| o.is_binary) || new.as_ref().is_some_and(|o| o.is_binary);
        files.push(CheckpointFile {
            path,
            renamed_from,
            old_content: old.map(|o| o.content),
            new_content: new.map(|o| o.content),
            is_binary,
        });
    }
    Ok(files)
}

impl crate::repository::RepoPath {
    /// A display path for a name that is not UTF-8: lossy, never failing.
    pub fn from_lossy_unix(text: &str) -> Self {
        match Self::new(text) {
            Ok(path) => path,
            Err(_) => {
                let cleaned: String = text
                    .chars()
                    .filter(|ch| *ch != '/' && *ch != '\0')
                    .collect();
                let cleaned = cleaned.trim();
                if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
                    Self::new("unnamed").expect("a static fallback path")
                } else {
                    Self::new(cleaned)
                        .unwrap_or_else(|_| Self::new("unnamed").expect("a static fallback path"))
                }
            }
        }
    }
}

fn note_file(
    path: crate::repository::RepoPath,
    renamed_from: Option<crate::repository::RepoPath>,
) -> CheckpointFile {
    CheckpointFile {
        path,
        renamed_from,
        old_content: None,
        new_content: None,
        is_binary: true,
    }
}

#[cfg(target_os = "macos")]
type CatFileStdin = smol::Async<std::fs::File>;
#[cfg(not(target_os = "macos"))]
type CatFileStdin = smol::process::ChildStdin;
#[cfg(target_os = "macos")]
type CatFileStdout = smol::Async<std::fs::File>;
#[cfg(not(target_os = "macos"))]
type CatFileStdout = smol::process::ChildStdout;

fn start_cat_file(
    git: &GitBinary,
) -> Result<(
    crate::repository::GitChild,
    futures::io::BufWriter<CatFileStdin>,
    smol::io::BufReader<CatFileStdout>,
)> {
    use futures::io::BufWriter;
    use smol::io::BufReader;

    let mut process = git
        .build_command(&["cat-file", "--batch=%(objectsize)"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("starting git cat-file process")?;
    let stdin = BufWriter::with_capacity(512, process.stdin.take().context("no stdin")?);
    let stdout = BufReader::new(process.stdout.take().context("no stdout")?);
    Ok((process, stdin, stdout))
}

/// Parses the output of `git diff --raw --no-abbrev -z [--find-renames]`.
/// With `-z` git never quotes a path, and a rename or copy carries two path
/// fields: the old one, then the new one.
pub(crate) fn parse_git_diff_raw(
    content: &[u8],
) -> impl Iterator<Item = Result<CommitDiffEntry<'_>>> {
    let mut parts = content.split(|byte| *byte == b'\0');
    std::iter::from_fn(move || {
        let metadata = parts.next()?;
        if metadata.is_empty() {
            return None;
        }

        let first_path = match parts.next() {
            Some(path) => path,
            None => return Some(Err(anyhow::anyhow!("raw diff is missing the path"))),
        };
        Some(parse_git_diff_raw_entry(metadata, first_path, &mut parts))
    })
}

fn parse_git_diff_raw_entry<'a>(
    metadata: &'a [u8],
    first_path: &'a [u8],
    rest: &mut impl Iterator<Item = &'a [u8]>,
) -> Result<CommitDiffEntry<'a>> {
    let metadata = std::str::from_utf8(metadata).context("raw diff metadata is not UTF-8")?;
    let mut fields = metadata
        .strip_prefix(':')
        .context("raw diff metadata is missing its ':' prefix")?
        .split_ascii_whitespace();
    let old_mode = fields.next().context("raw diff is missing the old mode")?;
    let new_mode = fields.next().context("raw diff is missing the new mode")?;
    let old_oid = fields
        .next()
        .context("raw diff is missing the old object ID")?;
    let new_oid = fields
        .next()
        .context("raw diff is missing the new object ID")?;
    let status = fields.next().context("raw diff is missing the status")?;
    // A rename or a copy carries its similarity score: `R100`, `C75`.
    let status = status.get(..1).unwrap_or(status);
    let (status, old_path, path) = match status {
        "M" => (StatusCode::Modified, None, first_path),
        "T" => (StatusCode::TypeChanged, None, first_path),
        "A" => (StatusCode::Added, None, first_path),
        "D" => (StatusCode::Deleted, None, first_path),
        "R" | "C" => {
            let new_path = rest
                .next()
                .context("raw diff is missing the renamed path")?;
            (
                if status == "R" {
                    StatusCode::Renamed
                } else {
                    StatusCode::Copied
                },
                Some(first_path),
                new_path,
            )
        }
        _ => anyhow::bail!("unsupported raw diff status {status}"),
    };

    Ok(CommitDiffEntry {
        path,
        status,
        old_object: (!old_oid.bytes().all(|byte| byte == b'0')).then(|| CommitDiffObject {
            oid: old_oid,
            kind: if old_mode == GITLINK_MODE {
                CommitDiffObjectKind::Gitlink
            } else {
                CommitDiffObjectKind::Blob
            },
        }),
        new_object: (!new_oid.bytes().all(|byte| byte == b'0')).then(|| CommitDiffObject {
            oid: new_oid,
            kind: if new_mode == GITLINK_MODE {
                CommitDiffObjectKind::Gitlink
            } else {
                CommitDiffObjectKind::Blob
            },
        }),
        old_path,
    })
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn test_parse_git_diff_raw() {
        let input = concat!(
            ":100644 100644 1111111111111111111111111111111111111111 2222222222222222222222222222222222222222 M\x00file.txt\x00",
            ":160000 160000 3333333333333333333333333333333333333333 4444444444444444444444444444444444444444 M\x00modules/example\x00",
            ":000000 100644 0000000000000000000000000000000000000000 5555555555555555555555555555555555555555 A\x00added.txt\x00",
            ":160000 000000 6666666666666666666666666666666666666666 0000000000000000000000000000000000000000 D\x00deleted-module\x00",
            ":100644 160000 7777777777777777777777777777777777777777 8888888888888888888888888888888888888888 T\x00type-change\x00",
        );

        let entries = parse_git_diff_raw(input.as_bytes())
            .collect::<Result<Vec<_>>>()
            .unwrap();
        let [file, gitlink, added, deleted, type_change] = entries.as_slice() else {
            panic!("expected five raw diff entries");
        };

        assert_eq!(file.path, b"file.txt");
        assert_eq!(file.status, StatusCode::Modified);
        assert_eq!(
            file.new_object.map(|object| object.kind),
            Some(CommitDiffObjectKind::Blob)
        );
        assert_eq!(gitlink.path, b"modules/example");
        assert_eq!(gitlink.status, StatusCode::Modified);
        assert_eq!(
            gitlink.old_object.map(|object| object.kind),
            Some(CommitDiffObjectKind::Gitlink)
        );
        assert_eq!(
            gitlink.new_object.map(|object| object.kind),
            Some(CommitDiffObjectKind::Gitlink)
        );
        assert!(added.old_object.is_none());
        assert_eq!(added.status, StatusCode::Added);
        assert!(deleted.new_object.is_none());
        assert_eq!(deleted.status, StatusCode::Deleted);
        assert_eq!(type_change.status, StatusCode::TypeChanged);
        assert_eq!(
            type_change.old_object.map(|object| object.kind),
            Some(CommitDiffObjectKind::Blob)
        );
        assert_eq!(
            type_change.new_object.map(|object| object.kind),
            Some(CommitDiffObjectKind::Gitlink)
        );
    }

    #[test]
    fn test_parse_git_diff_raw_rejects_malformed_metadata() {
        let error = parse_git_diff_raw(b":100644\x00file.txt\x00")
            .next()
            .expect("expected a raw diff entry")
            .expect_err("expected malformed metadata to fail");
        assert!(error.to_string().contains("new mode"));
    }

    #[test]
    fn test_parse_tag_names_for_lightweight_and_annotated_tags() -> Result<()> {
        let tagged_commit = Oid::from_str("1111111111111111111111111111111111111111")?;
        let tag_object = Oid::from_str("2222222222222222222222222222222222222222")?;
        let other_commit = Oid::from_str("3333333333333333333333333333333333333333")?;
        let output = format!(
            "{tagged_commit}\0\0v1.0.0\n\
             {tag_object}\0{tagged_commit}\0v1.1.0\n\
             {other_commit}\0\0ignored\n"
        );

        let parsed = parse_tag_names(&output, &[tagged_commit]);

        assert_eq!(
            parsed,
            HashMap::from_iter([(
                tagged_commit,
                vec![String::from("v1.0.0"), String::from("v1.1.0")]
            )])
        );
        Ok(())
    }

    #[test]
    fn test_parse_git_diff_raw_reports_what_is_wrong_and_goes_on() {
        for (metadata, expected) in [
            ("100644 100644 1 2 M", "':' prefix"),
            (":", "old mode"),
            (":100644 100644", "old object ID"),
            (":100644 100644 1", "new object ID"),
            (":100644 100644 1 2", "missing the status"),
            (":100644 100644 1 2 X100", "unsupported raw diff status X"),
        ] {
            let input = format!("{metadata}\0bad\0:100644 100644 1 2 M\0good\0");
            let mut entries = parse_git_diff_raw(input.as_bytes());
            let error = entries
                .next()
                .expect("expected a raw diff entry")
                .expect_err(expected);
            assert!(error.to_string().contains(expected), "{error}");
            let next = entries.next().expect("expected a second entry");
            assert_eq!(
                next.map(|entry| entry.path).ok(),
                Some(b"good".as_slice()),
                "{metadata}"
            );
        }
        assert!(
            parse_git_diff_raw(b":100644 100644 1 2 M")
                .next()
                .is_some_and(|entry| entry.is_err())
        );
    }

    #[test]
    fn test_parse_git_diff_raw_treats_a_sha256_of_zeroes_as_absent() {
        let input = format!(
            ":000000 100644 {} {} A\0file\0",
            "0".repeat(64),
            "a".repeat(64)
        );
        let entry = parse_git_diff_raw(input.as_bytes())
            .next()
            .expect("expected a raw diff entry");
        assert!(entry.is_ok_and(|entry| entry.old_object.is_none() && entry.new_object.is_some()));
    }

    #[test]
    fn test_parse_tag_names_skips_lines_without_a_commit_or_a_name() -> Result<()> {
        let commit = Oid::from_str("1111111111111111111111111111111111111111")?;
        let output = format!(
            "not-a-sha\0\0bad-object\n\
             {commit}\0invalid\0bad-peeled\n\
             {commit}\0\0\n\
             {commit}\0\n\
             \n\
             {commit}\0\0v1.0.0\n"
        );

        let parsed = parse_tag_names(&output, &[commit]);

        assert_eq!(
            parsed,
            HashMap::from_iter([(commit, vec![String::from("v1.0.0")])])
        );
        Ok(())
    }

    #[test]
    fn raw_entries_keep_a_space_in_the_path_and_read_both_paths_of_a_rename() {
        let input = concat!(
            ":100644 100644 1111111111111111111111111111111111111111 2222222222222222222222222222222222222222 M\0a file with a space.txt\0",
            ":100644 100644 3333333333333333333333333333333333333333 3333333333333333333333333333333333333333 R100\0старое имя.txt\0new name.txt\0",
            ":100644 100644 4444444444444444444444444444444444444444 5555555555555555555555555555555555555555 M\0-- looks like a header\0",
        );
        let entries = parse_git_diff_raw(input.as_bytes())
            .collect::<Result<Vec<_>>>()
            .unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries.get(0).map(|e| e.path),
            Some(b"a file with a space.txt".as_slice())
        );
        assert_eq!(
            entries.get(1).map(|e| e.path),
            Some(b"new name.txt".as_slice())
        );
        assert_eq!(
            entries.get(1).and_then(|e| e.old_path),
            Some("старое имя.txt".as_bytes())
        );
        assert_eq!(entries.get(1).map(|e| e.status), Some(StatusCode::Renamed));
        assert_eq!(
            entries.get(2).map(|e| e.path),
            Some(b"-- looks like a header".as_slice())
        );
    }
}

/// A blob read from `git cat-file`, with whether it is binary.
pub(crate) struct LoadedCommitObject {
    pub content: Vec<u8>,
    pub is_binary: bool,
}

pub(crate) async fn read_commit_blob<R: smol::io::AsyncBufRead + Unpin>(
    stdout: &mut R,
    info_line: &mut String,
    newline: &mut [u8; 1],
) -> Result<LoadedCommitObject> {
    info_line.clear();
    stdout.read_line(info_line).await?;

    let len: usize = info_line
        .trim_end()
        .parse()
        .with_context(|| format!("invalid object size output from cat-file {info_line}"))?;

    // Tracked blobs are not size-capped by the checkpoint (only untracked
    // ones are), so never allocate for a blob larger than a diff can show:
    // keep at most the cap, and mark the rest as binary so the caller shows
    // a note instead of text.
    const MAX_BLOB_BYTES: usize = 2 * 1024 * 1024;
    let truncated = len > MAX_BLOB_BYTES;
    let mut bytes = vec![0; len.min(MAX_BLOB_BYTES)];
    stdout.read_exact(&mut bytes).await?;
    if truncated {
        // Drain the rest of the blob so the batch stream stays in sync.
        let mut rest = len - MAX_BLOB_BYTES;
        let mut scratch = [0u8; 8192];
        while rest > 0 {
            let take = rest.min(scratch.len());
            let Some(chunk) = scratch.get_mut(..take) else {
                break;
            };
            stdout.read_exact(chunk).await?;
            rest -= take;
        }
    }
    stdout.read_exact(newline).await?;

    let is_binary = truncated
        || crate::repository::is_binary_content(&bytes)
        || decode_byte_header(&bytes).1 == ByteContent::Binary;
    Ok(LoadedCommitObject {
        content: bytes,
        is_binary,
    })
}

pub(crate) async fn load_commit_object<R: smol::io::AsyncBufRead + Unpin>(
    object: Option<CommitDiffObject<'_>>,
    stdout: &mut R,
    info_line: &mut String,
    newline: &mut [u8; 1],
) -> Result<Option<LoadedCommitObject>> {
    match object {
        Some(object) if object.kind == CommitDiffObjectKind::Gitlink => {
            Ok(Some(LoadedCommitObject {
                content: format!("Subproject commit {}\n", object.oid).into_bytes(),
                is_binary: false,
            }))
        }
        Some(_) => Ok(Some(read_commit_blob(stdout, info_line, newline).await?)),
        None => Ok(None),
    }
}
