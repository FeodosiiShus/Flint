use super::*;
use fs::Fs;
use futures::channel::oneshot;
use gpui::{TestAppContext, VisualTestContext};
use language::language_settings::AllLanguageSettings;
use project::project_settings::ProjectSettings;
use project::{FakeFs, WorktreeSettings};
use serde_json::json;
use settings::SettingsStore;
use std::path::Path;
use theme::LoadThemes;
use util::path;
use workspace::WorkspaceSettings;

pub(super) fn init_service_test(cx: &mut TestAppContext) {
    zlog::init_test();
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(LoadThemes::JustBase, cx);
        AllLanguageSettings::register(cx);
        editor::init(cx);
        ProjectSettings::register(cx);
        WorktreeSettings::register(cx);
        WorkspaceSettings::register(cx);
        cx.set_global(db::AppDatabase::test_new());
    });
}

async fn git_project_for_service(cx: &mut TestAppContext) -> (Arc<FakeFs>, Entity<Project>) {
    init_service_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    cx.update(|cx| <dyn Fs>::set_global(fs.clone(), cx));
    fs.insert_tree(
        path!("/root"),
        json!({
            "project": {
                ".git": {},
                "src": { "main.rs": "fn main() {}" },
            },
        }),
    )
    .await;
    let project = Project::test(fs.clone(), [path!("/root/project").as_ref()], cx).await;
    project
        .update(cx, |project, cx| project.git_scans_complete(cx))
        .await;
    (fs, project)
}

fn service_repository(project: &Entity<Project>, cx: &mut VisualTestContext) -> Entity<Repository> {
    project.read_with(cx, |project, cx| {
        project
            .repositories(cx)
            .values()
            .find(|repository| {
                repository.read(cx).work_directory_abs_path.as_ref()
                    == Path::new(path!("/root/project"))
            })
            .cloned()
            .expect("the project repository is open")
    })
}

#[gpui::test]
async fn creating_a_worktree_without_a_repository_fails(cx: &mut TestAppContext) {
    init_service_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(path!("/notes"), json!({ "todo.md": "" }))
        .await;
    let project = Project::test(fs, [path!("/notes").as_ref()], cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let task = workspace.update_in(cx, |workspace, window, cx| {
        create_worktree_workspace_inner(
            workspace,
            &zed_actions::CreateWorktree {
                worktree_name: Some("feature".to_string()),
                branch_target: NewWorktreeBranchTarget::CurrentBranch,
            },
            window,
            None,
            RemoteBranchFetchMode::Fetch,
            WorktreeCreationScope::default(),
            cx,
        )
    });
    cx.run_until_parked();
    let error = task.await.expect_err("no repository");
    assert_eq!(
        format!("{error:#}"),
        "create_worktree: no git repository in the project"
    );
}

#[gpui::test]
async fn only_one_worktree_is_created_at_a_time(cx: &mut TestAppContext) {
    let (_fs, project) = git_project_for_service(cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    workspace.update(cx, |workspace, cx| {
        workspace.set_active_worktree_creation(Some("busy".into()), false, cx);
    });
    let task = workspace.update_in(cx, |workspace, window, cx| {
        create_worktree_workspace_inner(
            workspace,
            &zed_actions::CreateWorktree {
                worktree_name: Some("feature".to_string()),
                branch_target: NewWorktreeBranchTarget::CurrentBranch,
            },
            window,
            None,
            RemoteBranchFetchMode::Fetch,
            WorktreeCreationScope::default(),
            cx,
        )
    });
    cx.run_until_parked();
    let error = task.await.expect_err("creation is already running");
    assert_eq!(
        format!("{error:#}"),
        "A worktree creation is already in progress"
    );
}

#[gpui::test]
async fn a_created_worktree_is_listed_by_git(cx: &mut TestAppContext) {
    let (_fs, project) = git_project_for_service(cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let repository = service_repository(&project, cx);
    let task = workspace.update_in(cx, |workspace, window, cx| {
        create_worktree_workspace_inner(
            workspace,
            &zed_actions::CreateWorktree {
                worktree_name: Some("feature-tree".to_string()),
                branch_target: NewWorktreeBranchTarget::CurrentBranch,
            },
            window,
            None,
            RemoteBranchFetchMode::Fetch,
            WorktreeCreationScope::default(),
            cx,
        )
    });
    cx.run_until_parked();
    task.await.expect("the worktree is created and opened");
    let worktrees = repository
        .update(cx, |repository, _| repository.worktrees())
        .await
        .expect("the job ran")
        .expect("git listed the worktrees");
    assert!(
        worktrees
            .iter()
            .any(|worktree| worktree.path.to_string_lossy().contains("feature-tree")),
        "{worktrees:?}"
    );
}

#[gpui::test]
async fn a_canceled_creation_is_reported(cx: &mut TestAppContext) {
    let (_fs, project) = git_project_for_service(cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let repository = service_repository(&project, cx);
    let path = PathBuf::from(path!("/root/trees/canceled"));
    let (sender, receiver) = oneshot::channel::<anyhow::Result<()>>();
    drop(sender);
    let task = workspace.update_in(cx, |_, window, cx| {
        let creation = vec![(repository.clone(), path.clone(), receiver)];
        cx.spawn_in(window, async move |_, cx| {
            await_and_rollback_on_failure(creation, cx).await
        })
    });
    cx.run_until_parked();
    let error = task.await.expect_err("the creation was canceled");
    assert!(
        format!("{error:#}").contains("Worktree creation was canceled"),
        "{error:#}"
    );
}

/// Path and branch of every worktree a repository lists.
type Listed = &'static [(&'static str, Option<&'static str>)];

struct Switch {
    case: &'static str,
    selected: &'static str,
    repositories: &'static [(&'static str, Listed)],
    opened: &'static [&'static str],
}

const SWITCHES: &[Switch] = &[
    Switch {
        case: "no repositories",
        selected: "/repos/feature",
        repositories: &[],
        opened: &[],
    },
    Switch {
        case: "a single repository opens the selected folder, listed or not",
        selected: "/repos/selected",
        repositories: &[(
            "/repos/frontend-main",
            &[("/repos/frontend-main", Some("main"))],
        )],
        opened: &["/repos/selected"],
    },
    Switch {
        case: "every repository has a folder of the selected name",
        selected: "/worktrees/feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[
                    ("/repos/frontend-main", Some("main")),
                    ("/worktrees/feature", Some("feature")),
                ],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/backend-main", Some("main")),
                    ("/other/place/feature", Some("backend-feature")),
                ],
            ),
        ],
        opened: &["/worktrees/feature", "/other/place/feature"],
    },
    Switch {
        case: "without such a folder the branch decides",
        selected: "/repos/frontend-feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[
                    ("/repos/frontend-main", Some("main")),
                    ("/repos/frontend-feature", Some("feature")),
                ],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/backend-main", Some("main")),
                    ("/repos/backend-custom", Some("feature")),
                ],
            ),
        ],
        opened: &["/repos/frontend-feature", "/repos/backend-custom"],
    },
    Switch {
        case: "without a folder or branch match the repository stays",
        selected: "/repos/frontend-feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[("/repos/frontend-feature", Some("feature"))],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/backend-main", Some("main")),
                    ("/repos/backend-release", Some("release")),
                ],
            ),
        ],
        opened: &["/repos/frontend-feature", "/repos/backend-main"],
    },
    Switch {
        case: "the folder name wins over the branch",
        selected: "/worktrees/feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[("/worktrees/feature", Some("feature"))],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/by-branch", Some("feature")),
                    ("/repos/by-name/feature", Some("other")),
                ],
            ),
        ],
        opened: &["/worktrees/feature", "/repos/by-name/feature"],
    },
    Switch {
        case: "two folders of the selected name are ambiguous",
        selected: "/worktrees/feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[("/worktrees/feature", Some("feature"))],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/a/feature", Some("one")),
                    ("/repos/b/feature", Some("two")),
                ],
            ),
        ],
        opened: &["/worktrees/feature", "/repos/backend-main"],
    },
    Switch {
        case: "ambiguous folder names do not fall through to the branch",
        selected: "/worktrees/feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[("/worktrees/feature", Some("feature"))],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/a/feature", Some("one")),
                    ("/repos/b/feature", Some("two")),
                    ("/repos/custom", Some("feature")),
                ],
            ),
        ],
        opened: &["/worktrees/feature", "/repos/backend-main"],
    },
    Switch {
        case: "two worktrees of the branch are ambiguous",
        selected: "/repos/frontend-feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[("/repos/frontend-feature", Some("feature"))],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/one", Some("feature")),
                    ("/repos/two", Some("feature")),
                ],
            ),
        ],
        opened: &["/repos/frontend-feature", "/repos/backend-main"],
    },
    Switch {
        case: "an ambiguous repository does not stop the next one",
        selected: "/worktrees/feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[
                    ("/repos/frontend-main", Some("main")),
                    ("/worktrees/feature", Some("feature")),
                ],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/a/feature", Some("one")),
                    ("/repos/b/feature", Some("two")),
                ],
            ),
            (
                "/repos/docs",
                &[
                    ("/repos/docs", Some("main")),
                    ("/repos/docs-renamed", Some("feature")),
                ],
            ),
        ],
        opened: &[
            "/worktrees/feature",
            "/repos/backend-main",
            "/repos/docs-renamed",
        ],
    },
    Switch {
        case: "a selected folder no repository lists has no branch to match",
        selected: "/unknown/frontend-feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[
                    ("/repos/frontend-main", Some("main")),
                    ("/repos/frontend-feature", Some("feature")),
                ],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/backend-main", Some("main")),
                    ("/repos/backend-custom", Some("feature")),
                ],
            ),
        ],
        opened: &["/repos/frontend-feature", "/repos/backend-main"],
    },
    Switch {
        case: "a detached selected worktree has no branch to match",
        selected: "/repos/frontend-feature",
        repositories: &[
            (
                "/repos/frontend-main",
                &[
                    ("/repos/frontend-main", Some("main")),
                    ("/repos/frontend-feature", None),
                ],
            ),
            (
                "/repos/backend-main",
                &[
                    ("/repos/backend-main", Some("main")),
                    ("/repos/backend-custom", Some("feature")),
                ],
            ),
        ],
        opened: &["/repos/frontend-feature", "/repos/backend-main"],
    },
    Switch {
        case: "a selected path without a folder name matches by branch",
        selected: "/",
        repositories: &[
            ("/repos/frontend-main", &[("/", Some("root-ref"))]),
            (
                "/repos/backend-main",
                &[("/repos/backend-root", Some("root-ref"))],
            ),
        ],
        opened: &["/", "/repos/backend-root"],
    },
    Switch {
        case: "the branch comes from the second repository",
        selected: "/repos/backend-feature",
        repositories: &[
            (
                "/repos/frontend",
                &[
                    ("/repos/frontend", Some("main")),
                    ("/custom/frontend", Some("feature")),
                ],
            ),
            (
                "/repos/backend",
                &[
                    ("/repos/backend", Some("main")),
                    ("/repos/backend-feature", Some("feature")),
                ],
            ),
        ],
        opened: &["/custom/frontend", "/repos/backend-feature"],
    },
    Switch {
        case: "the selected folder wins over another one of the same name",
        selected: "/selected/feature",
        repositories: &[
            (
                "/repos/frontend",
                &[
                    ("/other/feature", Some("feature")),
                    ("/selected/feature", Some("feature")),
                ],
            ),
            (
                "/repos/backend",
                &[
                    ("/repos/backend", Some("main")),
                    ("/third/feature", Some("main")),
                ],
            ),
        ],
        opened: &["/selected/feature", "/third/feature"],
    },
    Switch {
        case: "a folder no repository lists still matches by name",
        selected: "/gone/feature",
        repositories: &[
            (
                "/repos/frontend",
                &[
                    ("/repos/frontend", Some("main")),
                    ("/other/feature", Some("main")),
                ],
            ),
            (
                "/repos/backend",
                &[
                    ("/repos/backend", Some("main")),
                    ("/other/renamed", Some("feature")),
                ],
            ),
        ],
        opened: &["/other/feature", "/repos/backend"],
    },
];

#[test]
fn switching_opens_the_matching_worktree_of_every_repository() {
    for Switch {
        case,
        selected,
        repositories,
        opened,
    } in SWITCHES
    {
        let listed = repositories
            .iter()
            .map(|(work_directory, worktrees)| {
                let worktrees = worktrees
                    .iter()
                    .map(|(path, branch)| git::repository::Worktree {
                        path: PathBuf::from(path),
                        ref_name: branch.map(Into::into),
                        sha: "deadbeef".into(),
                        is_main: false,
                        is_bare: false,
                    })
                    .collect::<Vec<_>>();
                (PathBuf::from(work_directory), worktrees)
            })
            .collect::<Vec<_>>();
        let expected = repositories
            .iter()
            .zip(*opened)
            .map(|((work_directory, _), opened)| {
                (PathBuf::from(work_directory), PathBuf::from(opened))
            })
            .collect::<Vec<_>>();
        assert_eq!(
            repositories.len(),
            opened.len(),
            "{case}: one folder per repository"
        );
        assert_eq!(
            resolve_worktree_switch_remapping(Path::new(selected), &listed).unwrap(),
            expected,
            "{case}"
        );
    }
}
