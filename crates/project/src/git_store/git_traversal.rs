use collections::HashMap;
use git::{repository::RepoPath, status::GitSummary};
use std::{borrow::Cow, ops::Deref, sync::Arc};
use sum_tree::Cursor;
use text::Bias;
use util::rel_path::RelPath;
use worktree::{Entry, PathProgress, PathTarget, Traversal};

use super::{RepositoryId, RepositorySnapshot, StatusEntry};

/// The innermost repository that contains the whole worktree.
struct OuterRepository<'a> {
    repo: &'a RepositorySnapshot,
    worktree_path: RepoPath,
}

/// Walks the worktree entries and their associated git statuses.
pub struct GitTraversal<'a> {
    traversal: Traversal<'a>,
    current_entry_summary: Option<GitSummary>,
    outer_repo: Option<OuterRepository<'a>>,
    nested_repos: HashMap<Arc<RelPath>, &'a RepositorySnapshot>,
    repo_location: Option<(
        RepositoryId,
        Cursor<'a, 'static, StatusEntry, PathProgress<'a>>,
    )>,
}

impl<'a> GitTraversal<'a> {
    pub fn new(
        repo_snapshots: &'a HashMap<RepositoryId, RepositorySnapshot>,
        traversal: Traversal<'a>,
    ) -> GitTraversal<'a> {
        let worktree_abs_path = traversal.snapshot().abs_path();
        let path_style = traversal.snapshot().path_style();
        let mut outer_repo: Option<OuterRepository> = None;
        let mut nested_repos = HashMap::default();
        for repo in repo_snapshots.values() {
            if let Some(worktree_path) = repo.abs_path_to_repo_path(worktree_abs_path) {
                if outer_repo
                    .as_ref()
                    .is_none_or(|outer| worktree_path.len() < outer.worktree_path.len())
                {
                    outer_repo = Some(OuterRepository {
                        repo,
                        worktree_path,
                    });
                }
            } else if let Some(path) =
                path_style.strip_prefix(&repo.work_directory_abs_path, worktree_abs_path)
            {
                nested_repos.insert(path.into_arc(), repo);
            }
        }
        let mut this = GitTraversal {
            traversal,
            current_entry_summary: None,
            repo_location: None,
            outer_repo,
            nested_repos,
        };
        this.synchronize_statuses(true);
        this
    }

    /// The innermost repository that contains the entry, and the path of the entry in it.
    fn repo_for_path<'b>(
        &self,
        path: &'b RelPath,
    ) -> Option<(&'a RepositorySnapshot, Cow<'b, RelPath>)> {
        if !self.nested_repos.is_empty() {
            for ancestor in path.ancestors() {
                if let Some(repo) = self.nested_repos.get(ancestor) {
                    let repo_path = path.strip_prefix(ancestor).ok()?;
                    return Some((*repo, Cow::Borrowed(repo_path)));
                }
            }
        }
        let outer = self.outer_repo.as_ref()?;
        let repo_path = if outer.worktree_path.is_empty() {
            Cow::Borrowed(path)
        } else {
            Cow::Owned(outer.worktree_path.join(path))
        };
        Some((outer.repo, repo_path))
    }

    fn synchronize_statuses(&mut self, reset: bool) {
        self.current_entry_summary = None;

        let Some(entry) = self.entry() else {
            return;
        };

        // This runs for every entry of the worktree, so it must not build absolute paths.
        let Some((repo, repo_path)) = self.repo_for_path(&entry.entry.path) else {
            self.repo_location = None;
            return;
        };

        // Update our state if we changed repositories.
        if reset
            || self
                .repo_location
                .as_ref()
                .map(|(prev_repo_id, _)| *prev_repo_id)
                != Some(repo.id)
        {
            self.repo_location = Some((repo.id, repo.statuses_by_path.cursor::<PathProgress>(())));
        }

        let Some((_, statuses)) = &mut self.repo_location else {
            return;
        };

        if entry.is_dir() {
            let mut statuses = statuses.clone();
            statuses.seek_forward(&PathTarget::Path(&repo_path), Bias::Left);
            let summary = statuses.summary(&PathTarget::Successor(&repo_path), Bias::Left);

            self.current_entry_summary = Some(summary);
        } else if entry.is_file() {
            // For a file entry, park the cursor on the corresponding status
            if statuses.seek_forward(&PathTarget::Path(&repo_path), Bias::Left) {
                // TODO: Investigate statuses.item() being None here.
                self.current_entry_summary = statuses.item().map(|item| item.status.into());
            } else {
                self.current_entry_summary = Some(GitSummary::UNCHANGED);
            }
        }
    }

    pub fn advance(&mut self) -> bool {
        let found = self.traversal.advance_by(1);
        self.synchronize_statuses(false);
        found
    }

    pub fn advance_to_sibling(&mut self) -> bool {
        let found = self.traversal.advance_to_sibling();
        self.synchronize_statuses(false);
        found
    }

    pub fn back_to_parent(&mut self) -> bool {
        let found = self.traversal.back_to_parent();
        self.synchronize_statuses(true);
        found
    }

    pub fn start_offset(&self) -> usize {
        self.traversal.start_offset()
    }

    pub fn end_offset(&self) -> usize {
        self.traversal.end_offset()
    }

    pub fn entry(&self) -> Option<GitEntryRef<'a>> {
        let entry = self.traversal.entry()?;
        let git_summary = self.current_entry_summary.unwrap_or(GitSummary::UNCHANGED);
        Some(GitEntryRef { entry, git_summary })
    }
}

impl<'a> Iterator for GitTraversal<'a> {
    type Item = GitEntryRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(item) = self.entry() {
            self.advance();
            Some(item)
        } else {
            None
        }
    }
}

pub struct ChildEntriesGitIter<'a> {
    parent_path: &'a RelPath,
    traversal: GitTraversal<'a>,
}

impl<'a> ChildEntriesGitIter<'a> {
    pub fn new(
        repo_snapshots: &'a HashMap<RepositoryId, RepositorySnapshot>,
        worktree_snapshot: &'a worktree::Snapshot,
        parent_path: &'a RelPath,
    ) -> Self {
        let mut traversal = GitTraversal::new(
            repo_snapshots,
            worktree_snapshot.traverse_from_path(true, true, true, parent_path),
        );
        traversal.advance();
        ChildEntriesGitIter {
            parent_path,
            traversal,
        }
    }
}

impl<'a> Iterator for ChildEntriesGitIter<'a> {
    type Item = GitEntryRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(item) = self.traversal.entry()
            && item.path.starts_with(self.parent_path)
        {
            self.traversal.advance_to_sibling();
            return Some(item);
        }
        None
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GitEntryRef<'a> {
    pub entry: &'a Entry,
    pub git_summary: GitSummary,
}

impl GitEntryRef<'_> {
    pub fn to_owned(self) -> GitEntry {
        GitEntry {
            entry: self.entry.clone(),
            git_summary: self.git_summary,
        }
    }
}

impl Deref for GitEntryRef<'_> {
    type Target = Entry;

    fn deref(&self) -> &Self::Target {
        self.entry
    }
}

impl AsRef<Entry> for GitEntryRef<'_> {
    fn as_ref(&self) -> &Entry {
        self.entry
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitEntry {
    pub entry: Entry,
    pub git_summary: GitSummary,
}

impl GitEntry {
    pub fn to_ref(&self) -> GitEntryRef<'_> {
        GitEntryRef {
            entry: &self.entry,
            git_summary: self.git_summary,
        }
    }
}

impl Deref for GitEntry {
    type Target = Entry;

    fn deref(&self) -> &Self::Target {
        &self.entry
    }
}

impl AsRef<Entry> for GitEntry {
    fn as_ref(&self) -> &Entry {
        &self.entry
    }
}
