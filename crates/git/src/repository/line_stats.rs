//! How many lines each changed file gained and lost.

use super::*;

pub(super) async fn diff_stat(
    git_binary: &GitBinary,
    diff: DiffStatType,
    path_prefixes: &[RepoPath],
) -> Result<crate::status::GitDiffStat> {
    let base = match diff {
        DiffStatType::IndexToWorktree => None,
        DiffStatType::HeadToIndex | DiffStatType::HeadToWorktree => {
            Some(match resolve_commit(git_binary, "HEAD").await? {
                Some(commit) => commit,
                None => empty_tree_oid(git_binary).await?,
            })
        }
    };
    let mut args: Vec<String> = vec![
        "diff".into(),
        "--numstat".into(),
        "--diff-algorithm=histogram".into(),
        "--no-renames".into(),
        "--no-ext-diff".into(),
        "--no-textconv".into(),
        "--no-color".into(),
        "-z".into(),
    ];
    match diff {
        DiffStatType::HeadToIndex => {
            args.push("--cached".into());
            args.extend(base);
        }
        DiffStatType::HeadToWorktree => args.extend(base),
        DiffStatType::IndexToWorktree => {}
    }
    if !path_prefixes.is_empty() {
        args.push("--".into());
        args.extend(
            path_prefixes
                .iter()
                .map(|p| p.as_std_path().to_string_lossy().into_owned()),
        );
    }
    let mut command = git_binary.build_stable_command(&args);
    command.env(LITERAL_PATHSPECS_ENV, "1");
    command.envs(crate::DIFF_WITHOUT_INDEX_LOCK);
    let output = ensure_git_success(command.output().await?)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stat = crate::status::parse_numstat(&stdout);
    match diff {
        DiffStatType::HeadToIndex => Ok(stat),
        DiffStatType::HeadToWorktree | DiffStatType::IndexToWorktree => {
            add_untracked_line_counts(git_binary, path_prefixes, stat).await
        }
    }
}

/// `git diff` leaves untracked files out, though all of their lines are added ones.
async fn add_untracked_line_counts(
    git_binary: &GitBinary,
    path_prefixes: &[RepoPath],
    stat: crate::status::GitDiffStat,
) -> Result<crate::status::GitDiffStat> {
    // Every status scan reads these files, so data dumps are left uncounted.
    const MAX_COUNTED_FILE_SIZE: u64 = 10 * 1024 * 1024;

    let mut args: Vec<String> = vec![
        "ls-files".into(),
        "--others".into(),
        "--exclude-standard".into(),
        "-z".into(),
        "--".into(),
    ];
    args.extend(
        path_prefixes
            .iter()
            .map(|path| path.as_std_path().to_string_lossy().into_owned()),
    );
    let mut command = git_binary.build_stable_command(&args);
    command.env(LITERAL_PATHSPECS_ENV, "1");
    let output = ensure_git_success(command.output().await?)?;

    let mut entries = stat.entries.to_vec();
    for name in String::from_utf8_lossy(&output.stdout).split_terminator('\0') {
        let file = git_binary.working_directory.join(name);
        // A file can disappear between the listing and the read.
        let Ok(metadata) = smol::fs::symlink_metadata(&file).await else {
            continue;
        };
        let added = if metadata.is_symlink() {
            1
        } else if metadata.is_file() && metadata.len() <= MAX_COUNTED_FILE_SIZE {
            let Ok(content) = smol::fs::read(&file).await else {
                continue;
            };
            if is_binary_content(&content) {
                continue;
            }
            content.split_inclusive(|byte| *byte == b'\n').count() as u32
        } else {
            continue;
        };
        let path = RepoPath::new(name)?;
        entries.push((path, crate::status::DiffStat { added, deleted: 0 }));
    }
    // A file removed from the index alone is both deleted and untracked.
    entries.sort_by(|(first, _), (second, _)| first.cmp(second));
    entries.dedup_by(|(later, _), (kept, _)| later == kept);
    Ok(crate::status::GitDiffStat {
        entries: entries.into(),
    })
}
