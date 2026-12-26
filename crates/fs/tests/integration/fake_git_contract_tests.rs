use std::{path::Path, sync::Arc};

use anyhow::{Context as _, Result, ensure};
use collections::HashMap;
use fs::*;
use git::{
    repository::{
        AskPassDelegate, CommitOptions, DiffStatType, GitFailure, GitFailureKind, GitRepository,
        RepoPath, ResetMode, repo_path,
    },
    status::FileStatus,
};
use gpui::{BackgroundExecutor, TestAppContext};
use path::rel_path::RelPath;
use tempfile::TempDir;

const FILE: &str = "file.txt";
const OTHER: &str = "other.txt";

fn environment() -> Arc<HashMap<String, String>> {
    Arc::new(HashMap::from_iter(
        [
            ("GIT_AUTHOR_NAME", "test"),
            ("GIT_AUTHOR_EMAIL", "test@example.com"),
            ("GIT_COMMITTER_NAME", "test"),
            ("GIT_COMMITTER_EMAIL", "test@example.com"),
            ("GIT_CONFIG_GLOBAL", ""),
        ]
        .map(|(name, value)| (name.to_string(), value.to_string())),
    ))
}

async fn run_git(directory: &Path, arguments: &[&str]) -> Result<()> {
    let output = smol::process::Command::new("git")
        .current_dir(directory)
        .envs(environment().iter())
        .args(arguments)
        .output()
        .await?;
    ensure!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

/// One file as the last commit, the index and the disk have it.
#[derive(Clone, Copy, Debug)]
struct FileState {
    head: Option<&'static str>,
    index: Option<&'static str>,
    worktree: Option<&'static str>,
}

fn file_states() -> Vec<FileState> {
    let mut states = Vec::new();
    for head in [None, Some("one\n")] {
        for index in [None, Some("one\n"), Some("two\nlines\n")] {
            for worktree in [None, Some("one\n"), Some("two\nlines\n")] {
                states.push(FileState {
                    head,
                    index,
                    worktree,
                });
            }
        }
    }
    states
}

async fn set_index(directory: &Path, content: Option<&str>) -> Result<()> {
    match content {
        Some(content) => {
            std::fs::write(directory.join(FILE), content)?;
            run_git(directory, &["add", FILE]).await
        }
        None => {
            let arguments = ["rm", "--quiet", "--cached", "--ignore-unmatch", FILE];
            run_git(directory, &arguments).await
        }
    }
}

async fn prepare_real_template(head: Option<&str>) -> Result<TempDir> {
    let directory = TempDir::new()?;
    let root = directory.path();
    run_git(root, &["init", "--quiet", "--initial-branch=main"]).await?;
    std::fs::write(root.join(OTHER), "other\n")?;
    run_git(root, &["add", OTHER]).await?;
    if let Some(content) = head {
        std::fs::write(root.join(FILE), content)?;
        run_git(root, &["add", FILE]).await?;
    }
    run_git(root, &["commit", "--quiet", "--message=initial"]).await?;
    run_git(root, &["branch", "feature"]).await?;
    Ok(directory)
}

fn copy_directory(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

async fn prepare_real(directory: &Path, template: &Path, state: FileState) -> Result<()> {
    copy_directory(template, directory)?;
    set_index(directory, state.index).await?;
    match state.worktree {
        Some(content) => std::fs::write(directory.join(FILE), content)?,
        None if directory.join(FILE).exists() => std::fs::remove_file(directory.join(FILE))?,
        None => {}
    }
    Ok(())
}

async fn prepare_fake(fs: &FakeFs, directory: &Path, state: FileState) -> Result<()> {
    let git_directory = directory.join(".git");
    fs.create_dir(&git_directory).await?;
    let contents = |content: Option<&str>| {
        let mut contents = vec![(OTHER, "other\n".to_string())];
        contents.extend(content.map(|content| (FILE, content.to_string())));
        contents
    };
    fs.insert_branches(&git_directory, &["main", "feature"]);
    fs.set_head_for_repo(&git_directory, &contents(state.head), "a".repeat(40));
    fs.set_ref_for_repo(&git_directory, "refs/heads/main", &"a".repeat(40));
    fs.set_ref_for_repo(&git_directory, "refs/heads/feature", &"a".repeat(40));
    fs.set_index_for_repo(&git_directory, &contents(state.index));
    fs.write(&directory.join(OTHER), b"other\n").await?;
    if let Some(content) = state.worktree {
        fs.write(&directory.join(FILE), content.as_bytes()).await?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Reset {
    Soft,
    Mixed,
}

#[derive(Clone, Copy, Debug)]
enum Operation {
    Nothing,
    Stage,
    Unstage,
    WriteIndex(Option<&'static str>),
    CheckOutFile,
    Commit {
        include_tracked_changes: bool,
    },
    CommitNothingAllowed,
    Amend,
    CommitAndReset(Reset),
    ChangeBranch(&'static str),
    ForceChangeBranch(&'static str),
    CheckOutDetached(&'static str),
    CreateBranch(&'static str, Option<&'static str>),
    CreateBranchAt {
        name: &'static str,
        start: &'static str,
        checkout: bool,
        overwrite: bool,
    },
    RenameBranch(&'static str, &'static str),
    DeleteBranch {
        name: &'static str,
        force: bool,
    },
    SetUpstream(&'static str, Option<&'static str>),
}

/// Stashes and the resets that rewrite files are missing on purpose: of those the fake repository
/// only keeps a list, without touching a file. Test them against a real repository.
const FILE_OPERATIONS: &[Operation] = &[
    Operation::Nothing,
    Operation::Stage,
    Operation::Unstage,
    Operation::WriteIndex(None),
    Operation::WriteIndex(Some("two\nlines\n")),
    Operation::CheckOutFile,
    Operation::Commit {
        include_tracked_changes: false,
    },
    Operation::Commit {
        include_tracked_changes: true,
    },
    Operation::CommitNothingAllowed,
    Operation::Amend,
    Operation::CommitAndReset(Reset::Soft),
    Operation::CommitAndReset(Reset::Mixed),
];

const BRANCH_OPERATIONS: &[Operation] = &[
    Operation::ChangeBranch("feature"),
    Operation::ChangeBranch("main"),
    Operation::ChangeBranch("missing"),
    Operation::ForceChangeBranch("feature"),
    Operation::ForceChangeBranch("missing"),
    Operation::CheckOutDetached("feature"),
    Operation::CheckOutDetached("missing"),
    Operation::CreateBranch("new", None),
    Operation::CreateBranch("new", Some("feature")),
    Operation::CreateBranch("new", Some("missing")),
    Operation::CreateBranch("feature", None),
    Operation::CreateBranch("main", None),
    Operation::CreateBranch("bad name", None),
    Operation::CreateBranchAt {
        name: "new",
        start: "feature",
        checkout: false,
        overwrite: false,
    },
    Operation::CreateBranchAt {
        name: "new",
        start: "feature",
        checkout: true,
        overwrite: false,
    },
    Operation::CreateBranchAt {
        name: "new",
        start: "missing",
        checkout: false,
        overwrite: false,
    },
    Operation::CreateBranchAt {
        name: "feature",
        start: "main",
        checkout: true,
        overwrite: false,
    },
    Operation::CreateBranchAt {
        name: "feature",
        start: "main",
        checkout: false,
        overwrite: true,
    },
    Operation::RenameBranch("feature", "renamed"),
    Operation::RenameBranch("main", "renamed"),
    Operation::RenameBranch("feature", "main"),
    Operation::RenameBranch("missing", "renamed"),
    Operation::DeleteBranch {
        name: "feature",
        force: false,
    },
    Operation::DeleteBranch {
        name: "main",
        force: false,
    },
    Operation::DeleteBranch {
        name: "main",
        force: true,
    },
    Operation::DeleteBranch {
        name: "missing",
        force: true,
    },
    Operation::SetUpstream("feature", Some("main")),
    Operation::SetUpstream("feature", Some("missing")),
    Operation::SetUpstream("feature", None),
    Operation::SetUpstream("missing", Some("main")),
];

impl Operation {
    async fn run(self, repository: &dyn GitRepository, cx: &TestAppContext) -> Result<()> {
        let env = environment();
        let file = || vec![repo_path(FILE)];
        let commit = |options: CommitOptions| {
            repository.commit(
                "second".into(),
                None,
                options,
                AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {}),
                environment(),
            )
        };
        match self {
            Self::Nothing => Ok(()),
            Self::Stage => repository.stage_paths(file(), env).await,
            Self::Unstage => repository.unstage_paths(file(), env).await,
            Self::WriteIndex(content) => {
                let content = content.map(|content| content.as_bytes().to_vec());
                repository
                    .set_index_text(repo_path(FILE), content, env, false)
                    .await
            }
            Self::CheckOutFile => repository.checkout_files("HEAD".into(), file(), env).await,
            Self::Commit {
                include_tracked_changes,
            } => {
                commit(CommitOptions {
                    include_tracked_changes,
                    ..Default::default()
                })
                .await
            }
            Self::CommitNothingAllowed => {
                commit(CommitOptions {
                    allow_empty: true,
                    ..Default::default()
                })
                .await
            }
            Self::Amend => {
                commit(CommitOptions {
                    amend: true,
                    ..Default::default()
                })
                .await
            }
            Self::CommitAndReset(mode) => {
                commit(CommitOptions {
                    allow_empty: true,
                    ..Default::default()
                })
                .await?;
                let mode = match mode {
                    Reset::Soft => ResetMode::Soft,
                    Reset::Mixed => ResetMode::Mixed,
                };
                repository.reset("HEAD~1".into(), mode, env).await
            }
            Self::ChangeBranch(name) => repository.change_branch(name.into()).await,
            Self::ForceChangeBranch(name) => repository.checkout_force(name.into()).await,
            Self::CheckOutDetached(name) => repository.checkout_detached(name.into()).await,
            Self::CreateBranch(name, base) => {
                repository
                    .create_branch(name.into(), base.map(Into::into))
                    .await
            }
            Self::CreateBranchAt {
                name,
                start,
                checkout,
                overwrite,
            } => {
                repository
                    .create_branch_at(name.into(), start.into(), checkout, overwrite)
                    .await
            }
            Self::RenameBranch(name, new_name) => {
                repository.rename_branch(name.into(), new_name.into()).await
            }
            Self::DeleteBranch { name, force } => {
                repository.delete_branch(false, name.into(), force).await
            }
            Self::SetUpstream(name, upstream) => {
                repository
                    .set_upstream(name.into(), upstream.map(Into::into))
                    .await
            }
        }
    }
}

/// Everything the app can learn about the repository, one line for each thing.
async fn observe(fs: &dyn Fs, repository: &dyn GitRepository, root: &Path) -> Result<Vec<String>> {
    let text =
        |bytes: Option<Vec<u8>>| bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let everything = [RepoPath::from_rel_path(RelPath::empty())];
    let mut lines = Vec::new();

    let status = repository.status(&everything).await?;
    let mut statuses: Vec<(String, FileStatus)> = status
        .entries
        .iter()
        .map(|(path, status)| (path.as_unix_str().to_string(), *status))
        .collect();
    statuses.sort_by(|left, right| left.0.cmp(&right.0));
    lines.push(format!("status: {statuses:?}"));
    for (name, kind) in [
        ("staged", DiffStatType::HeadToIndex),
        ("unstaged", DiffStatType::IndexToWorktree),
        ("all", DiffStatType::HeadToWorktree),
    ] {
        let mut statistics: Vec<String> = repository
            .diff_stat(kind, &[])
            .await?
            .entries
            .iter()
            .map(|(path, stat)| format!("{} +{} -{}", path.as_unix_str(), stat.added, stat.deleted))
            .collect();
        statistics.sort();
        lines.push(format!("{name} lines: {statistics:?}"));
    }
    lines.push(format!(
        "index: {:?}",
        text(repository.load_index_text(repo_path(FILE)).await)
    ));
    lines.push(format!(
        "head: {:?}",
        text(repository.load_committed_text(repo_path(FILE)).await)
    ));
    lines.push(format!("disk: {:?}", fs.load(&root.join(FILE)).await.ok()));
    lines.push(format!(
        "stashes: {}",
        repository.stash_entries().await?.entries.len()
    ));
    lines.push(format!("branch: {:?}", repository.current_branch().await?));
    let mut branches: Vec<String> = repository
        .branches()
        .await?
        .branches
        .iter()
        .map(|branch| {
            let upstream = branch.upstream.as_ref().map(|upstream| &upstream.ref_name);
            format!("{} {} {upstream:?}", branch.ref_name, branch.is_head)
        })
        .collect();
    branches.sort();
    lines.push(format!("branches: {branches:?}"));
    lines.push(format!(
        "operation: {:?}",
        repository.operation_in_progress().await?
    ));
    Ok(lines)
}

fn outcome(result: Result<()>) -> String {
    match result {
        Ok(()) => "succeeds".into(),
        Err(error) => match error.downcast_ref::<GitFailure>().map(|error| &error.kind) {
            Some(GitFailureKind::Other) | None => "fails".into(),
            Some(kind) => format!("fails: {kind:?}"),
        },
    }
}

async fn differences_of(
    operation: Operation,
    state: FileState,
    templates: &mut HashMap<Option<&'static str>, TempDir>,
    executor: &BackgroundExecutor,
    cx: &TestAppContext,
) -> Result<Vec<String>> {
    if !templates.contains_key(&state.head) {
        let template = prepare_real_template(state.head)
            .await
            .context("preparing the real repository template")?;
        templates.insert(state.head, template);
    }
    let template = templates
        .get(&state.head)
        .context("the real repository template was prepared")?;
    let directory = TempDir::new()?;
    let root = directory.path().canonicalize()?;
    prepare_real(&root, template.path(), state)
        .await
        .context("preparing the real repository")?;
    let fake = FakeFs::new(executor.clone());
    prepare_fake(&fake, &root, state)
        .await
        .context("preparing the fake repository")?;

    let mut results = Vec::new();
    for fs in [
        RealFs::new(None, executor.clone()) as Arc<dyn Fs>,
        fake as Arc<dyn Fs>,
    ] {
        let repository = fs.open_repo(&root.join(".git"), Some(Path::new("git")))?;
        repository.set_trusted(true);
        let mut lines = vec![outcome(operation.run(repository.as_ref(), cx).await)];
        lines.extend(observe(fs.as_ref(), repository.as_ref(), &root).await?);
        results.push(lines);
    }
    let fake = results.pop().context("the fake repository was observed")?;
    let real = results.pop().context("the real repository was observed")?;
    Ok(real
        .iter()
        .zip(&fake)
        .filter(|(real, fake)| real != fake)
        .map(|(real, fake)| format!("    real {real}\n    fake {fake}"))
        .collect())
}

async fn assert_same(cases: Vec<(Operation, FileState)>, cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let executor = cx.executor();
    let mut differences = Vec::new();
    let mut templates = HashMap::default();
    for (operation, state) in cases {
        match differences_of(operation, state, &mut templates, &executor, cx).await {
            Ok(found) if found.is_empty() => {}
            Ok(found) => differences.push(format!("{operation:?} {state:?}\n{}", found.join("\n"))),
            Err(error) => differences.push(format!("{operation:?} {state:?}\n    {error:#}")),
        }
    }
    assert!(
        differences.is_empty(),
        "{} differences\n{}",
        differences.len(),
        differences.join("\n")
    );
}

#[gpui::test]
async fn the_fake_repository_treats_files_as_git_does(cx: &mut TestAppContext) {
    let cases = FILE_OPERATIONS
        .iter()
        .flat_map(|operation| file_states().into_iter().map(|state| (*operation, state)))
        .collect();
    assert_same(cases, cx).await;
}

#[gpui::test]
async fn the_fake_repository_treats_branches_as_git_does(cx: &mut TestAppContext) {
    let clean = FileState {
        head: Some("one\n"),
        index: Some("one\n"),
        worktree: Some("one\n"),
    };
    let cases = BRANCH_OPERATIONS
        .iter()
        .map(|operation| (*operation, clean))
        .collect();
    assert_same(cases, cx).await;
}
