//! What `git diff --numstat` and the untracked files add up to.

use super::*;

pub(super) fn gitignores(fs: &FakeFs, workdir_path: &Path) -> Vec<Gitignore> {
    workdir_path
        .ancestors()
        .filter_map(|dir| {
            let ignore_path = dir.join(".gitignore");
            let content = fs.read_file_sync(ignore_path).ok()?;
            let content = String::from_utf8(content).ok()?;
            let mut builder = GitignoreBuilder::new(dir);
            for line in content.lines() {
                builder.add_line(Some(dir.into()), line).ok()?;
            }
            builder.build().ok()
        })
        .collect()
}

pub(super) fn is_ignored(ignores: &[Gitignore], path: &Path) -> bool {
    let mut is_ignored = false;
    for ignore in ignores {
        match ignore.matched_path_or_any_parents(path, false) {
            ignore::Match::None => {}
            ignore::Match::Ignore(_) => is_ignored = true,
            ignore::Match::Whitelist(_) => break,
        }
    }
    is_ignored
}

impl FakeGitRepository {
    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    pub(super) fn line_stats(
        &self,
        diff: git::repository::DiffStatType,
        path_prefixes: &[RepoPath],
    ) -> BoxFuture<'static, Result<git::status::GitDiffStat>> {
        fn count_lines(bytes: &[u8]) -> u32 {
            if bytes.is_empty() {
                0
            } else {
                String::from_utf8_lossy(bytes).lines().count() as u32
            }
        }

        fn matches_prefixes(path: &RepoPath, prefixes: &[RepoPath]) -> bool {
            if prefixes.is_empty() {
                return true;
            }
            prefixes.iter().any(|prefix| {
                let prefix_str = prefix.as_unix_str();
                if prefix_str == "." {
                    return true;
                }
                path == prefix || path.starts_with(&prefix)
            })
        }

        let path_prefixes = path_prefixes.to_vec();

        let workdir_path = self.dot_git_path.parent().unwrap().to_path_buf();
        let ignores = gitignores(&self.fs, &workdir_path);
        let mut ignored_paths = HashSet::default();
        let worktree_files: HashMap<RepoPath, Vec<u8>> = self
            .fs
            .files()
            .iter()
            .filter_map(|path| {
                let repo_path = path.strip_prefix(&workdir_path).ok()?;
                if repo_path.starts_with(".git") {
                    return None;
                }
                let content = self.fs.read_file_sync(path).ok()?;
                let repo_path = RelPath::new(repo_path, PathStyle::local()).ok()?;
                let repo_path = RepoPath::from_rel_path(&repo_path);
                if is_ignored(&ignores, path) {
                    ignored_paths.insert(repo_path.clone());
                }
                Some((repo_path, content))
            })
            .collect();

        self.with_state_async(false, move |state| {
            let mut entries = Vec::new();
            let (old_files, new_files) = match diff {
                git::repository::DiffStatType::HeadToIndex => {
                    (&state.head_contents, &state.index_contents)
                }
                git::repository::DiffStatType::HeadToWorktree => {
                    (&state.head_contents, &worktree_files)
                }
                git::repository::DiffStatType::IndexToWorktree => {
                    (&state.index_contents, &worktree_files)
                }
            };
            let all_paths: HashSet<&RepoPath> = match diff {
                git::repository::DiffStatType::HeadToIndex => state
                    .head_contents
                    .keys()
                    .chain(state.index_contents.keys())
                    .collect(),
                git::repository::DiffStatType::HeadToWorktree => state
                    .head_contents
                    .keys()
                    .chain(
                        worktree_files
                            .keys()
                            .filter(|path| state.index_contents.contains_key(*path)),
                    )
                    .collect(),
                git::repository::DiffStatType::IndexToWorktree => {
                    state.index_contents.keys().collect()
                }
            };
            for path in all_paths {
                if !matches_prefixes(path, &path_prefixes) {
                    continue;
                }
                let old_file = old_files.get(path);
                // Git compares only tracked files: one that left the index counts as deleted.
                let new_file = new_files
                    .get(path)
                    .filter(|_| state.index_contents.contains_key(path));
                match (old_file, new_file) {
                    (Some(old), Some(new)) if old != new => {
                        entries.push((
                            path.clone(),
                            git::status::DiffStat {
                                added: count_lines(new),
                                deleted: count_lines(old),
                            },
                        ));
                    }
                    (Some(old), None) => {
                        entries.push((
                            path.clone(),
                            git::status::DiffStat {
                                added: 0,
                                deleted: count_lines(old),
                            },
                        ));
                    }
                    (None, Some(new)) => {
                        entries.push((
                            path.clone(),
                            git::status::DiffStat {
                                added: count_lines(new),
                                deleted: 0,
                            },
                        ));
                    }
                    _ => {}
                }
            }
            if !matches!(diff, git::repository::DiffStatType::HeadToIndex) {
                for (path, content) in &worktree_files {
                    if state.index_contents.contains_key(path)
                        || ignored_paths.contains(path)
                        || !matches_prefixes(path, &path_prefixes)
                        || git::repository::is_binary_content(content)
                        || entries.iter().any(|(counted, _)| counted == path)
                    {
                        continue;
                    }
                    entries.push((
                        path.clone(),
                        git::status::DiffStat {
                            added: count_lines(content),
                            deleted: 0,
                        },
                    ));
                }
            }
            for (path, stat) in &mut entries {
                if let Some(replacement) = state.diff_stat_overrides.get(path) {
                    *stat = *replacement;
                }
            }
            entries.sort_by(|(a, _), (b, _)| a.cmp(b));
            Ok(git::status::GitDiffStat {
                entries: entries.into(),
            })
        })
        .boxed()
    }
}
