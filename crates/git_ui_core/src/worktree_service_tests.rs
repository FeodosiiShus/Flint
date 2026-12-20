use super::*;
use fs::Fs;
use futures::channel::oneshot;
use git::repository::CreateWorktreeTarget;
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

fn remote(remote_name: &str, branch_name: &str) -> RemoteBranchName {
    RemoteBranchName {
        remote_name: remote_name.to_string(),
        branch_name: branch_name.to_string(),
    }
}

#[test]
fn remote_branch_name_parse_plain() {
    assert_eq!(
        RemoteBranchName::parse("origin/main"),
        Some(remote("origin", "main"))
    );
}

#[test]
fn remote_branch_name_parse_nested_branch() {
    assert_eq!(
        RemoteBranchName::parse("upstream/feature/login"),
        Some(remote("upstream", "feature/login"))
    );
}

#[test]
fn remote_branch_name_parse_strips_refs_remotes() {
    assert_eq!(
        RemoteBranchName::parse("refs/remotes/origin/main"),
        Some(remote("origin", "main"))
    );
}

#[test]
fn remote_branch_name_parse_unicode() {
    assert_eq!(
        RemoteBranchName::parse("оригин/ветка"),
        Some(remote("оригин", "ветка"))
    );
}

#[test]
fn remote_branch_name_parse_emoji() {
    assert_eq!(
        RemoteBranchName::parse("origin/🚀"),
        Some(remote("origin", "🚀"))
    );
}

#[test]
fn remote_branch_name_parse_head() {
    assert_eq!(
        RemoteBranchName::parse("origin/HEAD"),
        Some(remote("origin", "HEAD"))
    );
}

#[test]
fn remote_branch_name_parse_without_slash_is_none() {
    assert_eq!(RemoteBranchName::parse("main"), None);
    assert_eq!(RemoteBranchName::parse("origin"), None);
}

#[test]
fn remote_branch_name_parse_missing_branch_is_none() {
    assert_eq!(RemoteBranchName::parse("origin/"), None);
    assert_eq!(RemoteBranchName::parse("refs/remotes/origin/"), None);
}

#[test]
fn remote_branch_name_parse_missing_remote_is_none() {
    assert_eq!(RemoteBranchName::parse("/main"), None);
    assert_eq!(RemoteBranchName::parse("/"), None);
}

#[test]
fn remote_branch_name_parse_double_slash_is_none() {
    assert_eq!(RemoteBranchName::parse("//"), None);
}

#[test]
fn remote_branch_name_parse_refs_prefix_only_is_none() {
    assert_eq!(RemoteBranchName::parse("refs/remotes/"), None);
    assert_eq!(RemoteBranchName::parse("refs/remotes/origin"), None);
}

#[test]
fn remote_branch_name_parse_empty_is_none() {
    assert_eq!(RemoteBranchName::parse(""), None);
}

#[test]
fn remote_branch_name_display_joins_parts() {
    assert_eq!(remote("origin", "main").display_name(), "origin/main");
    assert_eq!(
        remote("upstream", "feature/x").display_name(),
        "upstream/feature/x"
    );
}

#[test]
fn remote_branch_name_display_round_trips() {
    for name in ["origin/main", "fork/ветка/🚀", "a/b/c/d"] {
        let parsed = RemoteBranchName::parse(name).expect("remote name");
        assert_eq!(parsed.display_name(), name);
        assert_eq!(
            RemoteBranchName::parse(&parsed.display_name()),
            Some(parsed)
        );
    }
}

#[test]
fn worktree_create_targets_multiple_repositories_ignores_default() {
    assert_eq!(
        worktree_create_targets(true, Some(remote("origin", "main")), Some("feature")),
        vec![WorktreeCreateTarget::CurrentBranch]
    );
}

#[test]
fn worktree_create_targets_no_default_returns_current() {
    assert_eq!(
        worktree_create_targets(false, None, Some("feature")),
        vec![WorktreeCreateTarget::CurrentBranch]
    );
}

#[test]
fn worktree_create_targets_default_different_returns_both() {
    assert_eq!(
        worktree_create_targets(false, Some(remote("origin", "main")), Some("feature")),
        vec![
            WorktreeCreateTarget::DefaultBranch(remote("origin", "main")),
            WorktreeCreateTarget::CurrentBranch,
        ]
    );
}

#[test]
fn worktree_create_targets_default_same_returns_only_default() {
    assert_eq!(
        worktree_create_targets(false, Some(remote("origin", "main")), Some("main")),
        vec![WorktreeCreateTarget::DefaultBranch(remote(
            "origin", "main"
        ))]
    );
}

#[test]
fn worktree_create_targets_detached_head_returns_both() {
    assert_eq!(
        worktree_create_targets(false, Some(remote("origin", "main")), None),
        vec![
            WorktreeCreateTarget::DefaultBranch(remote("origin", "main")),
            WorktreeCreateTarget::CurrentBranch,
        ]
    );
}

#[test]
fn worktree_create_targets_compares_branch_name_not_remote() {
    assert_eq!(
        worktree_create_targets(false, Some(remote("upstream", "main")), Some("main")),
        vec![WorktreeCreateTarget::DefaultBranch(remote(
            "upstream", "main"
        ))]
    );
}

#[test]
fn worktree_create_targets_case_sensitive_branch_match() {
    assert_eq!(
        worktree_create_targets(false, Some(remote("origin", "main")), Some("Main")),
        vec![
            WorktreeCreateTarget::DefaultBranch(remote("origin", "main")),
            WorktreeCreateTarget::CurrentBranch,
        ]
    );
}

#[test]
fn worktree_create_targets_multiple_repositories_without_branch() {
    assert_eq!(
        worktree_create_targets(true, None, None),
        vec![WorktreeCreateTarget::CurrentBranch]
    );
}

#[test]
fn worktree_create_target_current_branch_target() {
    assert_eq!(
        WorktreeCreateTarget::CurrentBranch.branch_target(),
        NewWorktreeBranchTarget::CurrentBranch
    );
}

#[test]
fn worktree_create_target_default_branch_target() {
    assert_eq!(
        WorktreeCreateTarget::DefaultBranch(remote("upstream", "release/2024")).branch_target(),
        NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "release/2024".to_string(),
        }
    );
}

#[test]
fn worktree_create_target_label_default_ignores_multiple_repositories() {
    let target = WorktreeCreateTarget::DefaultBranch(remote("origin", "main"));
    assert_eq!(target.branch_label(true, Some("feature")), "origin/main");
    assert_eq!(target.branch_label(false, None), "origin/main");
}

#[test]
fn worktree_create_target_label_current_single_repository() {
    let target = WorktreeCreateTarget::CurrentBranch;
    assert_eq!(target.branch_label(false, Some("feature")), "feature");
}

#[test]
fn worktree_create_target_label_current_detached_head() {
    assert_eq!(
        WorktreeCreateTarget::CurrentBranch.branch_label(false, None),
        "HEAD"
    );
}

#[test]
fn worktree_create_target_label_current_multiple_repositories() {
    assert_eq!(
        WorktreeCreateTarget::CurrentBranch.branch_label(true, Some("feature")),
        "current branches"
    );
}

#[test]
fn worktree_create_target_label_unicode_default() {
    let target = WorktreeCreateTarget::DefaultBranch(remote("origin", "ветка/🚀"));
    assert_eq!(target.branch_label(false, None), "origin/ветка/🚀");
}

#[test]
fn resolve_worktree_branch_target_current_is_none() {
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::CurrentBranch),
        None
    );
}

#[test]
fn resolve_worktree_branch_target_existing_name() {
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::ExistingBranch {
            name: "feature".to_string()
        })
        .as_deref(),
        Some("feature")
    );
}

#[test]
fn resolve_worktree_branch_target_full_ref() {
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::ExistingBranch {
            name: "refs/tags/v1".to_string()
        })
        .as_deref(),
        Some("refs/tags/v1")
    );
}

#[test]
fn resolve_worktree_branch_target_unicode_name() {
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::ExistingBranch {
            name: "ветка/фикс".to_string()
        })
        .as_deref(),
        Some("ветка/фикс")
    );
}

#[test]
fn resolve_worktree_branch_target_remote_ref() {
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "feature/x".to_string(),
        })
        .as_deref(),
        Some("refs/remotes/upstream/feature/x")
    );
}

#[test]
fn worktree_creation_target_local_checks_out_branch() {
    let target = NewWorktreeBranchTarget::ExistingBranch {
        name: "feature".to_string(),
    };
    assert_eq!(
        worktree_creation_target(&target, true),
        CreateWorktreeTarget::ExistingBranch {
            branch_name: "feature".to_string()
        }
    );
}

#[test]
fn worktree_creation_target_local_starts_detached_without_checkout() {
    let target = NewWorktreeBranchTarget::ExistingBranch {
        name: "feature".to_string(),
    };
    assert_eq!(
        worktree_creation_target(&target, false),
        CreateWorktreeTarget::Detached {
            base_sha: Some("feature".to_string())
        }
    );
}

#[test]
fn worktree_creation_target_remote_creates_tracking_branch() {
    let target = NewWorktreeBranchTarget::RemoteBranch {
        remote_name: "origin".to_string(),
        branch_name: "feature/login".to_string(),
    };
    assert_eq!(
        worktree_creation_target(&target, true),
        CreateWorktreeTarget::NewBranch {
            branch_name: "feature/login".to_string(),
            base_sha: Some("refs/remotes/origin/feature/login".to_string()),
        }
    );
}

#[test]
fn worktree_creation_target_remote_detached_without_checkout() {
    let target = NewWorktreeBranchTarget::RemoteBranch {
        remote_name: "origin".to_string(),
        branch_name: "feature/login".to_string(),
    };
    assert_eq!(
        worktree_creation_target(&target, false),
        CreateWorktreeTarget::Detached {
            base_sha: Some("refs/remotes/origin/feature/login".to_string())
        }
    );
}

#[test]
fn worktree_creation_target_tag_starts_detached() {
    let target = NewWorktreeBranchTarget::ExistingBranch {
        name: "refs/tags/v1".to_string(),
    };
    assert_eq!(
        worktree_creation_target(&target, true),
        CreateWorktreeTarget::Detached {
            base_sha: Some("refs/tags/v1".to_string())
        }
    );
}

#[test]
fn worktree_creation_target_full_branch_ref_starts_detached() {
    let target = NewWorktreeBranchTarget::ExistingBranch {
        name: "refs/heads/feature".to_string(),
    };
    assert_eq!(
        worktree_creation_target(&target, true),
        CreateWorktreeTarget::Detached {
            base_sha: Some("refs/heads/feature".to_string())
        }
    );
}

#[test]
fn worktree_creation_target_current_branch_always_detached() {
    for check_out_branch in [false, true] {
        assert_eq!(
            worktree_creation_target(&NewWorktreeBranchTarget::CurrentBranch, check_out_branch),
            CreateWorktreeTarget::Detached { base_sha: None }
        );
    }
}

#[test]
fn worktree_creation_target_unicode_remote_branch() {
    let target = NewWorktreeBranchTarget::RemoteBranch {
        remote_name: "origin".to_string(),
        branch_name: "ветка".to_string(),
    };
    assert_eq!(
        worktree_creation_target(&target, true),
        CreateWorktreeTarget::NewBranch {
            branch_name: "ветка".to_string(),
            base_sha: Some("refs/remotes/origin/ветка".to_string()),
        }
    );
}

#[test]
fn remote_branch_to_fetch_reports_remote_branch() {
    assert_eq!(
        remote_branch_to_fetch(&NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "upstream".to_string(),
            branch_name: "feature/x".to_string(),
        }),
        Some(("upstream", "feature/x"))
    );
}

#[test]
fn remote_branch_to_fetch_ignores_current() {
    assert_eq!(
        remote_branch_to_fetch(&NewWorktreeBranchTarget::CurrentBranch),
        None
    );
}

#[test]
fn remote_branch_to_fetch_ignores_existing() {
    assert_eq!(
        remote_branch_to_fetch(&NewWorktreeBranchTarget::ExistingBranch {
            name: "origin/main".to_string()
        }),
        None
    );
}

#[test]
fn remote_branch_fetch_mode_fetch_should_fetch() {
    assert!(RemoteBranchFetchMode::Fetch.should_fetch());
}

#[test]
fn remote_branch_fetch_mode_use_local_should_not_fetch() {
    assert!(!RemoteBranchFetchMode::UseLocal.should_fetch());
}

fn fetch_error() -> WorktreeFetchError {
    WorktreeFetchError {
        remote_name: "origin".to_string(),
        branch_name: "feature/x".to_string(),
        source: anyhow::anyhow!("fatal: could not read").context("fetching origin"),
    }
}

#[test]
fn worktree_fetch_error_remote_branch_name() {
    assert_eq!(fetch_error().remote_branch_name(), "origin/feature/x");
}

#[test]
fn worktree_fetch_error_output() {
    assert_eq!(
        fetch_error().output(),
        "git fetch origin failed:\nfetching origin: fatal: could not read"
    );
}

#[test]
fn worktree_fetch_error_display() {
    assert_eq!(
        fetch_error().to_string(),
        "git fetch origin failed while creating worktree from origin/feature/x: fetching origin"
    );
}

#[test]
fn worktree_fetch_error_source() {
    assert_eq!(
        fetch_error()
            .source()
            .map(|source| source.to_string())
            .as_deref(),
        Some("fetching origin")
    );
}

#[test]
fn worktree_fetch_error_preserves_type_when_wrapped() {
    let wrapped = anyhow::Error::new(fetch_error()).context("creating worktree");
    assert!(
        wrapped
            .chain()
            .any(|cause| cause.downcast_ref::<WorktreeFetchError>().is_some())
    );
    assert_eq!(wrapped.to_string(), "creating worktree");
}

#[test]
fn worktree_fetch_error_unicode_components() {
    let error = WorktreeFetchError {
        remote_name: "оригин".to_string(),
        branch_name: "ветка/🚀".to_string(),
        source: anyhow::anyhow!("сбой"),
    };
    assert_eq!(error.remote_branch_name(), "оригин/ветка/🚀");
    assert_eq!(
        error.to_string(),
        "git fetch оригин failed while creating worktree from оригин/ветка/🚀: сбой"
    );
}

#[test]
fn worktree_creation_scope_default_has_no_repository() {
    assert!(WorktreeCreationScope::default().only_repository.is_none());
}

#[test]
fn worktree_creation_scope_default_does_not_check_out() {
    assert!(!WorktreeCreationScope::default().check_out_branch);
}

#[test]
fn worktree_creation_scope_default_has_no_request() {
    assert!(WorktreeCreationScope::default().request.is_none());
    assert!(!WorktreeCreationScope::default().open_in_new_window);
}

#[test]
fn worktree_creation_scope_clone_preserves_flags() {
    let scope = WorktreeCreationScope {
        only_repository: None,
        check_out_branch: true,
        request: None,
        open_in_new_window: true,
    };
    let cloned = scope.clone();
    assert!(cloned.check_out_branch);
    assert!(cloned.open_in_new_window);
    assert!(cloned.only_repository.is_none());
    assert!(scope.check_out_branch);
    assert!(scope.open_in_new_window);
}

#[test]
fn remote_branch_name_equality_and_clone() {
    let name = remote("origin", "feature/x");
    let cloned = name.clone();
    assert_eq!(name, cloned);
    assert_ne!(name, remote("upstream", "feature/x"));
    assert_ne!(name, remote("origin", "feature/y"));
}

#[test]
fn worktree_create_target_branch_label_empty_current_name() {
    assert_eq!(
        WorktreeCreateTarget::CurrentBranch.branch_label(false, Some("")),
        ""
    );
}

#[test]
fn worktree_create_target_label_multiple_repositories_for_default() {
    let target = WorktreeCreateTarget::DefaultBranch(remote("origin", "ветка/🚀"));
    assert_eq!(target.branch_label(true, None), "origin/ветка/🚀");
}

#[test]
fn resolve_worktree_branch_target_nested_remote() {
    assert_eq!(
        resolve_worktree_branch_target(&NewWorktreeBranchTarget::RemoteBranch {
            remote_name: "fork".to_string(),
            branch_name: "release/2024.01".to_string(),
        })
        .as_deref(),
        Some("refs/remotes/fork/release/2024.01")
    );
}

#[test]
fn worktree_creation_target_empty_existing_name_is_checked_out() {
    let target = NewWorktreeBranchTarget::ExistingBranch {
        name: String::new(),
    };
    assert_eq!(
        worktree_creation_target(&target, true),
        CreateWorktreeTarget::ExistingBranch {
            branch_name: String::new()
        }
    );
}

#[test]
fn worktree_creation_target_remote_empty_branch_name() {
    let target = NewWorktreeBranchTarget::RemoteBranch {
        remote_name: "origin".to_string(),
        branch_name: String::new(),
    };
    assert_eq!(
        worktree_creation_target(&target, true),
        CreateWorktreeTarget::NewBranch {
            branch_name: String::new(),
            base_sha: Some("refs/remotes/origin/".to_string()),
        }
    );
}

fn init_service_test(cx: &mut TestAppContext) {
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
async fn service_create_worktree_without_repository_errors(cx: &mut TestAppContext) {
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
async fn service_create_worktree_while_creation_active_errors(cx: &mut TestAppContext) {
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
async fn service_fake_git_creates_and_lists_worktree(cx: &mut TestAppContext) {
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
async fn service_rollback_reports_canceled_creation(cx: &mut TestAppContext) {
    let (fs, project) = git_project_for_service(cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let repository = service_repository(&project, cx);
    let path = PathBuf::from(path!("/root/trees/canceled"));
    let (sender, receiver) = oneshot::channel::<anyhow::Result<()>>();
    drop(sender);
    let fs_for_rollback: Arc<dyn Fs> = fs;
    let task = workspace.update_in(cx, |_, window, cx| {
        let creation = vec![(repository.clone(), path.clone(), receiver)];
        cx.spawn_in(window, async move |_, cx| {
            await_and_rollback_on_failure(creation, fs_for_rollback, cx).await
        })
    });
    cx.run_until_parked();
    let error = task.await.expect_err("the creation was canceled");
    assert!(
        format!("{error:#}").contains("Worktree creation was canceled"),
        "{error:#}"
    );
}

#[gpui::test]
async fn service_rollback_returns_created_paths_on_success(cx: &mut TestAppContext) {
    let (fs, project) = git_project_for_service(cx).await;
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace =
        multi_workspace.read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone());
    let repository = service_repository(&project, cx);
    let path = PathBuf::from(path!("/root/trees/created"));
    let (sender, receiver) = oneshot::channel::<anyhow::Result<()>>();
    sender.send(Ok(())).expect("the receiver waits");
    let fs_for_rollback: Arc<dyn Fs> = fs;
    let task = workspace.update_in(cx, |_, window, cx| {
        let creation = vec![(repository.clone(), path.clone(), receiver)];
        cx.spawn_in(window, async move |_, cx| {
            await_and_rollback_on_failure(creation, fs_for_rollback, cx).await
        })
    });
    cx.run_until_parked();
    let created = task.await.expect("creation succeeded");
    assert_eq!(created, vec![path]);
}
#[test]
fn resolve_worktree_switch_remapping_resolves_each_repo_by_basename() {
    let selected = Path::new("/repos/frontend-feature");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend-main"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/frontend-main"),
                    ref_name: Some("main".into()),
                    sha: "aaa".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/frontend-feature"),
                    ref_name: Some("feature".into()),
                    sha: "bbb".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
        (
            PathBuf::from("/repos/backend-main"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-main"),
                    ref_name: Some("main".into()),
                    sha: "ccc".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-feature"),
                    ref_name: Some("feature".into()),
                    sha: "ddd".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];

    let remapping = resolve_worktree_switch_remapping(selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![
            (
                PathBuf::from("/repos/frontend-main"),
                PathBuf::from("/repos/frontend-feature"),
            ),
            (
                PathBuf::from("/repos/backend-main"),
                PathBuf::from("/repos/backend-feature"),
            ),
        ]
    );
}

#[test]
fn resolve_worktree_switch_remapping_errors_when_multi_repo_match_is_missing() {
    let selected = Path::new("/repos/frontend-feature");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend-main"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-feature"),
                ref_name: Some("feature".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend-main"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/backend-main"),
                ref_name: Some("main".into()),
                sha: "ccc".into(),
                is_main: true,
                is_bare: false,
            }],
        ),
    ];

    let error = resolve_worktree_switch_remapping(selected, &repos).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Could not resolve a matching worktree")
    );
}

#[test]
fn resolve_worktree_switch_remapping_uses_branch_identity_when_basename_missing() {
    let selected = Path::new("/repos/frontend-feature");
    let repos = vec![
        (
            PathBuf::from("/repos/frontend-main"),
            vec![git::repository::Worktree {
                path: PathBuf::from("/repos/frontend-feature"),
                ref_name: Some("feature".into()),
                sha: "bbb".into(),
                is_main: false,
                is_bare: false,
            }],
        ),
        (
            PathBuf::from("/repos/backend-main"),
            vec![
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-main"),
                    ref_name: Some("main".into()),
                    sha: "ccc".into(),
                    is_main: true,
                    is_bare: false,
                },
                git::repository::Worktree {
                    path: PathBuf::from("/repos/backend-worktree-custom-name"),
                    ref_name: Some("feature".into()),
                    sha: "ddd".into(),
                    is_main: false,
                    is_bare: false,
                },
            ],
        ),
    ];

    let remapping = resolve_worktree_switch_remapping(selected, &repos).unwrap();
    assert_eq!(
        remapping,
        vec![
            (
                PathBuf::from("/repos/frontend-main"),
                PathBuf::from("/repos/frontend-feature"),
            ),
            (
                PathBuf::from("/repos/backend-main"),
                PathBuf::from("/repos/backend-worktree-custom-name"),
            ),
        ]
    );
}
