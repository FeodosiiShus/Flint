use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result};
use fs::Fs;
use git::repository::{CreateWorktreeTarget, GitRepository};
use project::git_store::worktrees_directory_for_repo;
use util::paths::PathStyle;

/// Where an agent session runs: the folder itself, a fresh worktree on a new
/// branch, or a worktree that already exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckoutChoice {
    Local,
    NewWorktree { branch: String },
    ExistingWorktree { path: PathBuf },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeEntry {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub is_main: bool,
}

pub struct FolderRepository {
    pub repository: Arc<dyn GitRepository>,
    /// The folder's path inside its repository, kept when the session moves
    /// into another worktree so the agent starts in the same subproject.
    pub relative_folder: PathBuf,
    pub work_directory: PathBuf,
}

/// Finds the repository that contains `folder`, using the user's own git
/// like the rest of Flint does.
pub async fn repository_for_folder(
    fs: &dyn Fs,
    folder: &Path,
    git_binary: Option<&Path>,
) -> Result<Option<FolderRepository>> {
    for directory in folder.ancestors() {
        let dot_git = directory.join(".git");
        if fs.metadata(&dot_git).await.ok().flatten().is_none() {
            continue;
        }
        let repository = fs
            .open_repo(&dot_git, git_binary)
            .with_context(|| format!("opening the repository at {}", directory.display()))?;
        let relative_folder = folder.strip_prefix(directory)?.to_path_buf();
        return Ok(Some(FolderRepository {
            repository,
            relative_folder,
            work_directory: directory.to_path_buf(),
        }));
    }
    Ok(None)
}

pub async fn list_worktrees(repository: &dyn GitRepository) -> Result<Vec<WorktreeEntry>> {
    let worktrees = repository.worktrees().await?;
    Ok(worktrees
        .into_iter()
        .filter(|worktree| !worktree.is_bare)
        .map(|worktree| WorktreeEntry {
            branch: worktree.branch_name().map(ToOwned::to_owned),
            path: worktree.path,
            is_main: worktree.is_main,
        })
        .collect())
}

/// Turns free text into a name git accepts as a branch, or `None` when
/// nothing usable is left.
pub fn branch_name_from_input(input: &str) -> Option<String> {
    let mut name = String::with_capacity(input.len());
    let mut previous_was_separator = true;
    for character in input.trim().chars() {
        if character == '.' && name.ends_with('.') {
            continue;
        }
        let keep = character.is_alphanumeric() || matches!(character, '_' | '-' | '.' | '/');
        if keep {
            if character == '/' && previous_was_separator {
                continue;
            }
            name.push(character);
            previous_was_separator = character == '/';
        } else if !previous_was_separator && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = name
        .split('/')
        .map(|component| component.trim_matches(|c| c == '-' || c == '.'))
        .filter(|component| !component.is_empty())
        .map(|component| component.strip_suffix(".lock").unwrap_or(component))
        .collect::<Vec<_>>()
        .join("/");
    (!name.is_empty()).then_some(name)
}

pub fn new_worktree_path(
    main_worktree: &Path,
    worktree_directory_setting: &str,
    branch: &str,
) -> Result<PathBuf> {
    let project_name = main_worktree
        .file_name()
        .context("the repository has no directory name")?;
    let directory = worktrees_directory_for_repo(
        main_worktree,
        worktree_directory_setting,
        PathStyle::local(),
    )?;
    // Matches the layout Flint's own "create worktree" uses, so both list the
    // same worktrees.
    Ok(directory.join(branch).join(project_name))
}

/// Creates a worktree on a new branch and returns its root.
pub async fn create_worktree(
    folder_repository: &FolderRepository,
    branch: &str,
    worktree_directory_setting: &str,
) -> Result<PathBuf> {
    let worktrees = list_worktrees(folder_repository.repository.as_ref()).await?;
    let main_worktree = worktrees
        .iter()
        .find(|worktree| worktree.is_main)
        .map(|worktree| worktree.path.clone())
        .unwrap_or_else(|| folder_repository.work_directory.clone());
    let path = new_worktree_path(&main_worktree, worktree_directory_setting, branch)?;
    anyhow::ensure!(
        !worktrees.iter().any(|worktree| worktree.path == path),
        "a worktree already exists at {}",
        path.display()
    );
    folder_repository
        .repository
        .create_worktree(
            CreateWorktreeTarget::NewBranch {
                branch_name: branch.to_string(),
                base_sha: None,
            },
            path.clone(),
        )
        .await
        .with_context(|| format!("creating worktree for branch {branch}"))?;
    Ok(path)
}

pub fn session_directory(folder_repository: &FolderRepository, worktree: &Path) -> PathBuf {
    if folder_repository.relative_folder.as_os_str().is_empty() {
        worktree.to_path_buf()
    } else {
        worktree.join(&folder_repository.relative_folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fs::FakeFs;
    use gpui::TestAppContext;
    use serde_json::json;

    #[test]
    fn branch_names_are_made_valid_for_git() {
        assert_eq!(
            branch_name_from_input("Fix login bug"),
            Some("Fix-login-bug".into())
        );
        assert_eq!(
            branch_name_from_input("  feature//new  ui.. "),
            Some("feature/new-ui".into())
        );
        assert_eq!(branch_name_from_input("a..b"), Some("a.b".into()));
        assert_eq!(branch_name_from_input("topic.lock"), Some("topic".into()));
        assert_eq!(branch_name_from_input("/-/"), None);
        assert_eq!(branch_name_from_input("   "), None);
        assert_eq!(branch_name_from_input("~^:?*[\\"), None);
    }

    #[test]
    fn new_worktrees_follow_the_worktree_directory_setting() {
        assert_eq!(
            new_worktree_path(Path::new("/code/app"), "../worktrees", "fix/login").unwrap(),
            PathBuf::from("/code/worktrees/app/fix/login/app")
        );
        assert!(new_worktree_path(Path::new("/code/app"), "/abs", "topic").is_err());
    }

    #[gpui::test]
    async fn sessions_start_in_a_new_worktree_at_the_same_subfolder(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/app",
            json!({".git": {}, "packages": {"web": {"index.ts": ""}}}),
        )
        .await;

        let folder_repository =
            repository_for_folder(fs.as_ref(), Path::new("/code/app/packages/web"), None)
                .await
                .unwrap()
                .expect("folder is inside a repository");
        assert_eq!(folder_repository.work_directory, PathBuf::from("/code/app"));
        assert_eq!(
            folder_repository.relative_folder,
            PathBuf::from("packages/web")
        );

        let worktree = create_worktree(&folder_repository, "agent-one", "../worktrees")
            .await
            .unwrap();
        assert_eq!(
            session_directory(&folder_repository, &worktree),
            PathBuf::from("/code/worktrees/app/agent-one/app/packages/web")
        );

        let worktrees = list_worktrees(folder_repository.repository.as_ref())
            .await
            .unwrap();
        assert_eq!(
            worktrees,
            vec![
                WorktreeEntry {
                    path: PathBuf::from("/code/app"),
                    branch: Some("main".into()),
                    is_main: true,
                },
                WorktreeEntry {
                    path: PathBuf::from("/code/worktrees/app/agent-one/app"),
                    branch: Some("agent-one".into()),
                    is_main: false,
                },
            ]
        );

        let error = create_worktree(&folder_repository, "agent-one", "../worktrees")
            .await
            .unwrap_err();
        assert!(error.to_string().contains("already exists"), "{error:#}");
    }

    #[gpui::test]
    async fn folders_outside_repositories_have_no_worktrees(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/notes", json!({"todo.md": ""})).await;
        assert!(
            repository_for_folder(fs.as_ref(), Path::new("/notes"), None)
                .await
                .unwrap()
                .is_none()
        );
    }
}
