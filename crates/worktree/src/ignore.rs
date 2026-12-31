use ignore::gitignore::Gitignore;
use std::{ffi::OsStr, path::Path, sync::Arc};

#[derive(Clone, Debug)]
pub struct IgnoreStack {
    pub repo_root: Option<Arc<Path>>,
    /// The repository root, or the worktree root when no repository contains
    /// the worktree.
    /// Global ignore patterns are matched relative to this path.
    pub global_ignore_root: Option<Arc<Path>>,
    pub top: Arc<IgnoreStackEntry>,
}

#[derive(Debug)]
pub enum IgnoreStackEntry {
    None,
    Global {
        ignore: Arc<Gitignore>,
    },
    RepoExclude {
        ignore: Arc<Gitignore>,
        parent: Arc<IgnoreStackEntry>,
    },
    Some {
        abs_base_path: Arc<Path>,
        ignore: Arc<Gitignore>,
        parent: Arc<IgnoreStackEntry>,
    },
    All,
}

#[derive(Debug)]
pub enum IgnoreKind {
    Gitignore(Arc<Path>),
    RepoExclude,
}

impl IgnoreStack {
    pub fn none() -> Self {
        Self {
            repo_root: None,
            global_ignore_root: None,
            top: Arc::new(IgnoreStackEntry::None),
        }
    }

    pub fn all() -> Self {
        Self {
            repo_root: None,
            global_ignore_root: None,
            top: Arc::new(IgnoreStackEntry::All),
        }
    }

    pub fn global(ignore: Arc<Gitignore>) -> Self {
        Self {
            repo_root: None,
            global_ignore_root: None,
            top: Arc::new(IgnoreStackEntry::Global { ignore }),
        }
    }

    pub fn append(self, kind: IgnoreKind, ignore: Arc<Gitignore>) -> Self {
        let top = match self.top.as_ref() {
            IgnoreStackEntry::All => self.top.clone(),
            _ => Arc::new(match kind {
                IgnoreKind::Gitignore(abs_base_path) => IgnoreStackEntry::Some {
                    abs_base_path,
                    ignore,
                    parent: self.top.clone(),
                },
                IgnoreKind::RepoExclude => IgnoreStackEntry::RepoExclude {
                    ignore,
                    parent: self.top.clone(),
                },
            }),
        };
        Self {
            repo_root: self.repo_root,
            global_ignore_root: self.global_ignore_root,
            top,
        }
    }

    pub fn is_abs_path_ignored(&self, abs_path: &Path, is_dir: bool) -> bool {
        if is_dir && abs_path.file_name() == Some(OsStr::new(".git")) {
            return true;
        }

        match self.top.as_ref() {
            IgnoreStackEntry::None => false,
            IgnoreStackEntry::All => true,
            IgnoreStackEntry::Global { ignore } => {
                let combined_path;
                let abs_path = if let Some(global_ignore_root) = self.global_ignore_root.as_ref() {
                    let Ok(relative_path) = abs_path.strip_prefix(global_ignore_root) else {
                        // The provided absolute path is outside of the repository or
                        // worktree and cannot be ignored by this global ignore.
                        return false;
                    };

                    combined_path = ignore.path().join(relative_path);
                    &combined_path
                } else {
                    abs_path
                };
                match ignore.matched(abs_path, is_dir) {
                    ignore::Match::None => false,
                    ignore::Match::Ignore(_) => true,
                    ignore::Match::Whitelist(_) => false,
                }
            }
            IgnoreStackEntry::RepoExclude { ignore, parent } => {
                // Ignore rules from a repository that does not contain this path.
                if !abs_path.starts_with(ignore.path()) {
                    return IgnoreStack {
                        repo_root: self.repo_root.clone(),
                        global_ignore_root: self.global_ignore_root.clone(),
                        top: parent.clone(),
                    }
                    .is_abs_path_ignored(abs_path, is_dir);
                }

                match ignore.matched(abs_path, is_dir) {
                    ignore::Match::None => IgnoreStack {
                        repo_root: self.repo_root.clone(),
                        global_ignore_root: self.global_ignore_root.clone(),
                        top: parent.clone(),
                    }
                    .is_abs_path_ignored(abs_path, is_dir),
                    ignore::Match::Ignore(_) => true,
                    ignore::Match::Whitelist(_) => false,
                }
            }
            IgnoreStackEntry::Some {
                abs_base_path,
                ignore,
                parent: prev,
            } => match abs_path.strip_prefix(abs_base_path) {
                Err(_) => {
                    // A base path from a different branch of the tree cannot
                    // ignore a path outside it; ask the parent stack instead.
                    IgnoreStack {
                        repo_root: self.repo_root.clone(),
                        global_ignore_root: self.global_ignore_root.clone(),
                        top: prev.clone(),
                    }
                    .is_abs_path_ignored(abs_path, is_dir)
                }
                Ok(relative_path) => match ignore.matched(relative_path, is_dir) {
                    ignore::Match::None => IgnoreStack {
                        repo_root: self.repo_root.clone(),
                        global_ignore_root: self.global_ignore_root.clone(),
                        top: prev.clone(),
                    }
                    .is_abs_path_ignored(abs_path, is_dir),
                    ignore::Match::Ignore(_) => true,
                    ignore::Match::Whitelist(_) => false,
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ignore::gitignore::GitignoreBuilder;
    use std::path::PathBuf;

    fn gitignore_at(root: &Path, contents: &str) -> Arc<ignore::gitignore::Gitignore> {
        let mut builder = GitignoreBuilder::new(root);
        for line in contents.lines() {
            builder.add_line(None, line).expect("test pattern");
        }
        Arc::new(builder.build().expect("test gitignore"))
    }

    #[test]
    fn path_outside_the_ignore_base_is_not_ignored_by_it() {
        // The base is one directory; a path in another tree (Cyrillic name,
        // emoji) is outside it and must be answered by the parent stack
        // (here: no rules), not by panicking on the strip.
        let base = PathBuf::from("/work/проект");
        let stack = IgnoreStack::none().append(
            IgnoreKind::Gitignore(Arc::from(base.as_path())),
            gitignore_at(&base, "*.log\n"),
        );
        let outside = PathBuf::from("/другой/🔥.log");
        assert!(!stack.is_abs_path_ignored(&outside, false));

        let inside = base.join("файл.log");
        assert!(stack.is_abs_path_ignored(&inside, false));
        let inside_other = base.join("файл.rs");
        assert!(!stack.is_abs_path_ignored(&inside_other, false));
    }

    #[test]
    fn path_outside_the_ignore_base_is_answered_by_the_parent_stack() {
        // A parent rule must still decide for a path outside the child's
        // base: delegating is what keeps a wrong "not ignored" shortcut
        // from passing the test above, where the parent has no rules.
        let parent_base = PathBuf::from("/work");
        let parent_stack = IgnoreStack::none().append(
            IgnoreKind::Gitignore(Arc::from(parent_base.as_path())),
            gitignore_at(&parent_base, "*.log\n"),
        );
        let child_base = parent_base.join("проект");
        let stack = parent_stack.append(
            IgnoreKind::Gitignore(Arc::from(child_base.as_path())),
            gitignore_at(&child_base, "*.rs\n"),
        );
        // Outside the child base but inside the parent: the parent decides.
        let outside_child = parent_base.join("🔥.log");
        assert!(stack.is_abs_path_ignored(&outside_child, false));
        let outside_child_other = parent_base.join("🔥.rs");
        assert!(!stack.is_abs_path_ignored(&outside_child_other, false));
        // Inside the child base the child's own rule still applies.
        let inside_child = child_base.join("файл.rs");
        assert!(stack.is_abs_path_ignored(&inside_child, false));
    }
}
