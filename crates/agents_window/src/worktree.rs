use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context as _, Result};
use fs::Fs;
use git::repository::GitRepository;
use git_ui_core::worktree_dialog::{
    NewWorktreeRequest, RepositoryRefs, WorktreeFormBackend, WorktreeFormRepository,
};
use gpui::{App, AppContext as _, Task};
use util::ResultExt as _;

/// Where an agent session runs: the folder itself, a fresh worktree from the
/// New Worktree form, or a worktree that already exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckoutChoice {
    Local,
    NewWorktree(NewWorktreeRequest),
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

/// The New Worktree form's view of the folders the Agents Window knows: each
/// is read through the repository that contains it.
pub struct FolderWorktreeFormBackend {
    pub fs: Arc<dyn Fs>,
    pub git_binary: Option<PathBuf>,
}

impl WorktreeFormBackend for FolderWorktreeFormBackend {
    fn load_refs(
        &self,
        repository: &WorktreeFormRepository,
        cx: &mut App,
    ) -> Task<Result<RepositoryRefs>> {
        let fs = self.fs.clone();
        let git_binary = self.git_binary.clone();
        let folder = repository.work_directory.clone();
        cx.background_spawn(async move {
            let folder_repository =
                repository_for_folder(fs.as_ref(), &folder, git_binary.as_deref())
                    .await?
                    .with_context(|| format!("{} is not in a git repository", folder.display()))?;
            let repository = folder_repository.repository.as_ref();
            let branches = repository.branches().await?;
            let worktrees = repository.worktrees().await?;
            let default_branch = repository.default_branch(true).await.log_err().flatten();
            let anchor_path = worktrees
                .iter()
                .find(|worktree| worktree.is_main)
                .map(|worktree| worktree.path.clone())
                .unwrap_or(folder_repository.work_directory);
            Ok(RepositoryRefs {
                branches: branches.branches,
                worktrees,
                default_branch,
                anchor_path,
            })
        })
    }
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

/// Creates the worktree the New Worktree form asked for and returns its root.
pub async fn create_worktree(
    folder_repository: &FolderRepository,
    request: &NewWorktreeRequest,
) -> Result<PathBuf> {
    let repository = folder_repository.repository.as_ref();
    let worktrees = list_worktrees(repository).await?;
    anyhow::ensure!(
        !worktrees
            .iter()
            .any(|worktree| worktree.path == request.path),
        "a worktree already exists at {}",
        request.path.display()
    );
    repository
        .create_worktree(request.target(), request.path.clone())
        .await
        .with_context(|| format!("creating the worktree of branch {}", request.branch_name()))?;
    if let Some((branch, upstream)) = request.upstream() {
        // `git worktree add -b` only tracks the remote branch when
        // `branch.autoSetupMerge` allows it; the worktree is usable either way.
        repository
            .set_upstream(branch, Some(upstream))
            .await
            .log_err();
    }
    Ok(request.path.clone())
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
    use git_ui_core::worktree_dialog::WorktreeBranch;
    use git_ui_core::worktree_service::RemoteBranchName;
    use gpui::TestAppContext;
    use serde_json::json;

    fn new_branch_request(path: &str, name: &str, base: &str) -> NewWorktreeRequest {
        NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from(path),
            branch: WorktreeBranch::New {
                name: name.to_string(),
                base_ref: base.to_string(),
                base_remote: None,
            },
        }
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

        let request = new_branch_request("/code/trees/agent-one", "agent-one", "refs/heads/main");
        let worktree = create_worktree(&folder_repository, &request).await.unwrap();
        assert_eq!(
            session_directory(&folder_repository, &worktree),
            PathBuf::from("/code/trees/agent-one/packages/web")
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
                    path: PathBuf::from("/code/trees/agent-one"),
                    branch: Some("agent-one".into()),
                    is_main: false,
                },
            ]
        );

        let error = create_worktree(&folder_repository, &request)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("already exists"), "{error:#}");
    }

    #[gpui::test]
    async fn a_remote_branch_gets_a_local_branch_that_tracks_it(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "origin/review"]);
        let folder_repository = repository_for_folder(fs.as_ref(), Path::new("/code/app"), None)
            .await
            .unwrap()
            .expect("folder is a repository");

        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from("/code/trees/review"),
            branch: WorktreeBranch::Tracking {
                remote: RemoteBranchName::parse("origin/review").unwrap(),
            },
        };
        create_worktree(&folder_repository, &request).await.unwrap();

        let branches = folder_repository.repository.branches().await.unwrap();
        let review = branches
            .branches
            .iter()
            .find(|branch| branch.name() == "review")
            .expect("a local review branch was created");
        assert_eq!(
            review
                .upstream
                .as_ref()
                .map(|upstream| upstream.ref_name.to_string()),
            Some("refs/remotes/origin/review".to_string())
        );
    }

    #[gpui::test]
    async fn git_errors_are_reported_with_the_branch(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/code/app", json!({".git": {}, "README.md": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main"]);
        let folder_repository = repository_for_folder(fs.as_ref(), Path::new("/code/app"), None)
            .await
            .unwrap()
            .expect("folder is a repository");

        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/app"),
            path: PathBuf::from("/code/trees/gone"),
            branch: WorktreeBranch::Existing {
                name: "gone".to_string(),
            },
        };
        let error = create_worktree(&folder_repository, &request)
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("creating the worktree of branch gone"),
            "{error:#}"
        );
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
    #[gpui::test]
    async fn the_form_reads_branches_only_from_repositories(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree("/notes", json!({"todo.md": ""})).await;
        fs.insert_tree("/code/app", json!({".git": {}, "a.rs": ""}))
            .await;
        fs.insert_branches(Path::new("/code/app/.git"), &["main", "topic"]);
        let backend = FolderWorktreeFormBackend {
            fs: fs.clone(),
            git_binary: None,
        };
        for folder in ["/notes", "/gone"] {
            let error = cx
                .update(|cx| {
                    backend.load_refs(&WorktreeFormRepository::new(PathBuf::from(folder)), cx)
                })
                .await
                .expect_err("not a repository");
            assert_eq!(
                format!("{error:#}"),
                format!("{folder} is not in a git repository")
            );
        }

        let refs = cx
            .update(|cx| {
                backend.load_refs(&WorktreeFormRepository::new(PathBuf::from("/code/app")), cx)
            })
            .await
            .expect("the repository is read");
        assert_eq!(refs.anchor_path, PathBuf::from("/code/app"));
        let mut names = refs
            .branches
            .iter()
            .map(|branch| branch.name().to_string())
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["main", "topic"]);
    }

    #[gpui::test]
    async fn worktree_folders_keep_unicode_and_spaces(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/code/my app",
            json!({".git": {}, "пакеты": {"веб": {"index.ts": ""}}}),
        )
        .await;
        fs.insert_branches(Path::new("/code/my app/.git"), &["main"]);
        let folder_repository =
            repository_for_folder(fs.as_ref(), Path::new("/code/my app/пакеты/веб"), None)
                .await
                .unwrap()
                .expect("folder is inside a repository");
        let request = NewWorktreeRequest {
            repository: PathBuf::from("/code/my app"),
            path: PathBuf::from("/code/my trees/ünï fix"),
            branch: WorktreeBranch::New {
                name: "ünï-fix".to_string(),
                base_ref: "refs/heads/main".to_string(),
                base_remote: None,
            },
        };
        let worktree = create_worktree(&folder_repository, &request).await.unwrap();
        assert_eq!(
            session_directory(&folder_repository, &worktree),
            PathBuf::from("/code/my trees/ünï fix/пакеты/веб")
        );
        let worktrees = list_worktrees(folder_repository.repository.as_ref())
            .await
            .unwrap();
        assert!(
            worktrees.iter().any(|worktree| {
                worktree.path == Path::new("/code/my trees/ünï fix")
                    && worktree.branch.as_deref() == Some("ünï-fix")
            }),
            "{worktrees:?}"
        );
    }
}
