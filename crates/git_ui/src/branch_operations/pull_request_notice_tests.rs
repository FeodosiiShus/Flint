use std::path::Path;
use std::sync::Arc;

use git::GitHostingProviderRegistry;
use git::repository::{UpstreamTracking, UpstreamTrackingStatus};
use gpui::{TestAppContext, VisualTestContext};
use project::FakeFs;
use workspace::MultiWorkspace;

use super::BranchContext;
use super::branch_notification::BranchNotification;
use super::manage;
use super::operation_tests::Fixture;
use super::push_dialog::PushDialog;
use crate::branch_refs::RefTarget;
use crate::git_panel::GitPanel;

const KNOWN_REMOTE: &str = "https://github.com/octo/repo.git";

fn tracked() -> UpstreamTracking {
    UpstreamTracking::Tracked(UpstreamTrackingStatus {
        ahead: 0,
        behind: 0,
    })
}

fn register_hosting_providers(cx: &mut TestAppContext) {
    cx.update(|cx| {
        GitHostingProviderRegistry::set_global(Arc::new(GitHostingProviderRegistry::new()), cx);
        git_hosting_providers::init(cx);
    });
}

async fn open_fixture(cx: &mut TestAppContext, configure: impl FnOnce(&FakeFs, &Path)) -> Fixture {
    let fixture = Fixture::open(cx, configure).await;
    register_hosting_providers(cx);
    fixture
}

async fn open_fixture_with_git_panel(
    cx: &mut TestAppContext,
    configure: impl FnOnce(&FakeFs, &Path),
) -> Fixture {
    let mut fixture = open_fixture(cx, configure).await;
    cx.update(crate::init);
    let project = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, _| workspace.project().clone());
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    fixture.context = BranchContext::new(workspace.downgrade(), fixture.context.repository.clone());
    fixture.workspace = workspace;
    fixture.cx = VisualTestContext::from_window(window.into(), cx);
    fixture
        .workspace
        .update_in(&mut fixture.cx, |workspace, window, cx| {
            let panel = GitPanel::new_test(workspace, window, cx);
            workspace.add_panel(panel, window, cx);
        });
    fixture.cx.run_until_parked();
    fixture
}

fn push_and_submit(fixture: &mut Fixture, branch: &str) {
    let branch = branch.to_string();
    fixture.run(|context, window, cx| {
        manage::push_branch(context, RefTarget::local(branch), window, cx)
    });
    let dialog = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, cx| {
            workspace.active_modal::<PushDialog>(cx)
        })
        .expect("the push dialog is open");
    dialog.update_in(&mut fixture.cx, |dialog, window, cx| {
        dialog.submit(window, cx);
    });
    fixture.cx.run_until_parked();
}

fn push_notice_is_present(fixture: &mut Fixture) {
    let texts = fixture.notice_texts();
    assert!(
        texts.iter().any(|(title, _)| title
            .as_deref()
            .is_some_and(|title| title.starts_with("Pushed "))),
        "no push notice: {texts:?}"
    );
}

fn push_notice_actions(fixture: &Fixture) -> Vec<String> {
    fixture.workspace.read_with(&fixture.cx, |workspace, cx| {
        let notices = workspace
            .notification_views()
            .into_iter()
            .filter_map(|view| view.downcast::<BranchNotification>().ok())
            .map(|notification| {
                let notice = notification.read(cx).notice();
                (
                    notice.title.as_ref().map(|title| title.to_string()),
                    notice
                        .actions
                        .iter()
                        .map(|action| action.label.to_string())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        let actions = notices.iter().find_map(|(title, actions)| {
            title
                .as_deref()
                .is_some_and(|title| title.starts_with("Pushed "))
                .then(|| actions.clone())
        });
        actions.unwrap_or_else(|| panic!("no push notice: {notices:?}"))
    })
}

fn click_create_pull_request(fixture: &mut Fixture) {
    let notification = fixture
        .workspace
        .read_with(&fixture.cx, |workspace, cx| {
            workspace
                .notification_views()
                .into_iter()
                .filter_map(|view| view.downcast::<BranchNotification>().ok())
                .find(|notification| {
                    notification
                        .read(cx)
                        .notice()
                        .title
                        .as_deref()
                        .is_some_and(|title| title.starts_with("Pushed "))
                })
        })
        .expect("the push notice is shown");
    let index = notification.read_with(&fixture.cx, |notification, _| {
        notification
            .notice()
            .actions
            .iter()
            .position(|action| action.label.as_ref() == "Create Pull Request")
            .expect("the push notice offers to create a pull request")
    });
    notification.update_in(&mut fixture.cx, |notification, window, cx| {
        notification.invoke_action(index, window, cx);
    });
    fixture.cx.run_until_parked();
}

#[gpui::test]
async fn a_push_to_an_unknown_host_does_not_offer_create_pull_request(cx: &mut TestAppContext) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.insert_branches(dot_git, &["feature", "origin/feature"]);
        fs.set_upstream_for_repo(dot_git, "feature", "origin/feature", tracked());
    })
    .await;

    push_and_submit(&mut fixture, "feature");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert!(actions.is_empty(), "the unknown host offered {actions:?}");
}

#[gpui::test]
async fn a_push_of_a_feature_branch_to_a_known_host_offers_create_pull_request(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", KNOWN_REMOTE);
        fs.insert_branches(dot_git, &["feature", "origin/feature"]);
        fs.set_upstream_for_repo(dot_git, "feature", "origin/feature", tracked());
    })
    .await;

    push_and_submit(&mut fixture, "feature");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert_eq!(actions, vec!["Create Pull Request".to_string()]);
}

#[gpui::test]
async fn a_push_to_the_default_branch_on_a_known_host_does_not_offer_create_pull_request(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", KNOWN_REMOTE);
        fs.insert_branches(dot_git, &["origin/main"]);
        fs.set_upstream_for_repo(dot_git, "main", "origin/main", tracked());
    })
    .await;

    push_and_submit(&mut fixture, "main");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert!(actions.is_empty(), "the default branch offered {actions:?}");
}

#[gpui::test]
async fn publishing_the_default_branch_for_the_first_time_does_not_offer_create_pull_request(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", KNOWN_REMOTE);
        fs.set_upstream_for_repo(dot_git, "main", "origin/main", tracked());
    })
    .await;

    push_and_submit(&mut fixture, "main");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert!(actions.is_empty(), "publishing main offered {actions:?}");
}

#[gpui::test]
async fn a_push_to_a_custom_default_branch_does_not_offer_create_pull_request(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", KNOWN_REMOTE);
        fs.insert_branches(dot_git, &["trunk", "origin/trunk"]);
        fs.set_upstream_for_repo(dot_git, "trunk", "origin/trunk", tracked());
        fs.with_git_state(dot_git, false, |state| {
            state.refs.insert(
                "refs/remotes/origin/HEAD".to_string(),
                "refs/remotes/origin/trunk".to_string(),
            );
        })
        .expect("the repository exists");
    })
    .await;

    push_and_submit(&mut fixture, "trunk");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert!(
        actions.is_empty(),
        "the default branch trunk offered {actions:?}"
    );
}

#[gpui::test]
async fn pushing_a_non_default_remote_branch_from_a_branch_named_main_offers_create_pull_request(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", KNOWN_REMOTE);
        fs.insert_branches(dot_git, &["origin/feature"]);
        fs.set_upstream_for_repo(dot_git, "main", "origin/feature", tracked());
    })
    .await;

    push_and_submit(&mut fixture, "main");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert_eq!(actions, vec!["Create Pull Request".to_string()]);
}

#[gpui::test]
async fn a_push_to_a_host_that_cannot_create_pull_requests_does_not_offer_create_pull_request(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", "https://gitee.com/octo/repo.git");
        fs.insert_branches(dot_git, &["feature", "origin/feature"]);
        fs.set_upstream_for_repo(dot_git, "feature", "origin/feature", tracked());
    })
    .await;

    push_and_submit(&mut fixture, "feature");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert!(
        actions.is_empty(),
        "a host without pull request URLs offered {actions:?}"
    );
}

#[gpui::test]
async fn a_push_to_the_default_branch_of_a_second_remote_does_not_offer_create_pull_request(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", KNOWN_REMOTE);
        fs.set_remote_for_repo(dot_git, "fork", KNOWN_REMOTE);
        fs.insert_branches(dot_git, &["trunk", "fork/trunk", "origin/main"]);
        fs.set_upstream_for_repo(dot_git, "trunk", "fork/trunk", tracked());
        fs.with_git_state(dot_git, false, |state| {
            state.refs.insert(
                "refs/remotes/fork/HEAD".to_string(),
                "refs/remotes/fork/trunk".to_string(),
            );
        })
        .expect("the repository exists");
    })
    .await;

    push_and_submit(&mut fixture, "trunk");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert!(
        actions.is_empty(),
        "the default branch of fork offered {actions:?}"
    );
}

#[gpui::test]
async fn a_push_of_a_feature_branch_to_a_second_remote_offers_create_pull_request(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", KNOWN_REMOTE);
        fs.set_remote_for_repo(dot_git, "fork", KNOWN_REMOTE);
        fs.insert_branches(dot_git, &["feature", "fork/feature"]);
        fs.set_upstream_for_repo(dot_git, "feature", "fork/feature", tracked());
        fs.with_git_state(dot_git, false, |state| {
            state.refs.insert(
                "refs/remotes/fork/HEAD".to_string(),
                "refs/remotes/fork/trunk".to_string(),
            );
        })
        .expect("the repository exists");
    })
    .await;

    push_and_submit(&mut fixture, "feature");

    push_notice_is_present(&mut fixture);
    let actions = push_notice_actions(&fixture);
    assert_eq!(actions, vec!["Create Pull Request".to_string()]);
}

#[gpui::test]
async fn creating_a_pull_request_after_pushing_another_branch_opens_that_branch(
    cx: &mut TestAppContext,
) {
    let mut fixture = open_fixture_with_git_panel(cx, |fs, dot_git| {
        fs.set_remote_for_repo(dot_git, "origin", KNOWN_REMOTE);
        fs.insert_branches(dot_git, &["feature", "origin/main", "origin/feature"]);
        fs.set_upstream_for_repo(dot_git, "main", "origin/main", tracked());
        fs.set_upstream_for_repo(dot_git, "feature", "origin/feature", tracked());
    })
    .await;

    push_and_submit(&mut fixture, "feature");

    push_notice_is_present(&mut fixture);
    assert_eq!(
        push_notice_actions(&fixture),
        vec!["Create Pull Request".to_string()]
    );
    click_create_pull_request(&mut fixture);

    assert_eq!(
        fixture.cx.opened_url().as_deref(),
        Some("https://github.com/octo/repo/pull/new/feature"),
        "the button opened the page for another branch"
    );
}
