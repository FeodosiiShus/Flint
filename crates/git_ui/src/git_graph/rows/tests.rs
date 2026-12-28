use std::path::Path;
use std::sync::Arc;

use git::Oid;
use git::repository::{
    InitialGraphCommitData, LogSource, RepoPath, UpstreamTracking, UpstreamTrackingStatus,
};
use gpui::{
    Entity, Focusable as _, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px,
};
use project::{FakeFs, Project};
use serde_json::json;
use settings::SettingsStore;
use smallvec::smallvec;
use workspace::MultiWorkspace;

use super::super::FocusSearch;
use super::*;

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        crate::init(cx);
    });
}

fn commit(byte: u8, ref_names: &[&str]) -> Arc<InitialGraphCommitData> {
    Arc::new(InitialGraphCommitData {
        sha: Oid::from_bytes(&[byte; 20]).expect("a valid oid"),
        parents: smallvec![],
        ref_names: ref_names
            .iter()
            .map(|name| SharedString::from(*name))
            .collect(),
        committer_timestamp: 0,
        dotted_parents: Default::default(),
    })
}

async fn open_graph(
    cx: &mut TestAppContext,
    commits: Vec<Arc<InitialGraphCommitData>>,
    configure: impl FnOnce(&FakeFs, &Path),
    log_source: Option<LogSource>,
) -> (Entity<GitGraph>, &mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        Path::new("/project"),
        json!({ ".git": {}, "file.txt": "content" }),
    )
    .await;
    let dot_git = Path::new("/project/.git");
    configure(&fs, dot_git);
    fs.set_graph_commits(dot_git, commits);
    let project = Project::test(fs.clone(), [Path::new("/project")], cx).await;
    cx.run_until_parked();
    let repository = project.read_with(cx, |project, cx| {
        project
            .active_repository(cx)
            .expect("the project has a repository")
    });
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = multi_workspace.read_with(cx, |multi, _| multi.workspace().clone());
    let git_graph = cx.new_window_entity(|window, cx| {
        GitGraph::new(
            repository.read(cx).id,
            project.read(cx).git_store().clone(),
            workspace.downgrade(),
            log_source,
            window,
            cx,
        )
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.add_item_to_active_pane(Box::new(git_graph.clone()), None, true, window, cx);
    });
    cx.run_until_parked();
    cx.draw(
        point(px(0.), px(0.)),
        gpui::size(px(1200.), px(800.)),
        |_, _| multi_workspace.clone().into_any_element(),
    );
    cx.run_until_parked();
    (git_graph, cx)
}

#[gpui::test]
async fn file_history_focuses_the_commit_table_and_ignores_focus_search(cx: &mut TestAppContext) {
    let file_path = RepoPath::new("file.txt").expect("a relative path");
    let (graph, cx) = open_graph(
        cx,
        vec![commit(1, &[])],
        |_, _| {},
        Some(LogSource::Path(file_path)),
    )
    .await;

    graph.update_in(cx, |graph, window, cx| {
        graph.focus_handle(cx).focus(window, cx);
    });
    cx.run_until_parked();

    graph.update_in(cx, |graph, window, cx| {
        assert!(
            graph
                .table_interaction_state
                .read(cx)
                .focus_handle
                .is_focused(window),
            "file history focuses the commit table"
        );
        assert!(
            !graph.search_state.input.focus_handle(cx).is_focused(window),
            "the hidden search field is not focused"
        );
    });

    cx.dispatch_action(FocusSearch);
    cx.run_until_parked();
    graph.update_in(cx, |graph, window, cx| {
        assert!(
            !graph.search_state.input.focus_handle(cx).is_focused(window),
            "FocusSearch does not focus the hidden field"
        );
    });

    cx.dispatch_action(menu::SelectNext);
    cx.run_until_parked();
    graph.read_with(cx, |graph, _| {
        assert_eq!(graph.selected_entry_idx, Some(0));
    });
}

#[gpui::test]
async fn right_clicking_a_tracked_ref_group_offers_both_refs(cx: &mut TestAppContext) {
    let sha = Oid::from_bytes(&[3; 20]).expect("a valid oid").to_string();
    let (_, cx) = open_graph(
        cx,
        vec![commit(3, &["HEAD -> main", "origin/main"])],
        move |fs, dot_git| {
            fs.set_branch_name(dot_git, Some("main"));
            fs.insert_branches(dot_git, &["origin/main"]);
            fs.set_remote_for_repo(dot_git, "origin", "https://example.com/repo.git");
            fs.set_upstream_for_repo(
                dot_git,
                "main",
                "origin/main",
                UpstreamTracking::Tracked(UpstreamTrackingStatus {
                    ahead: 0,
                    behind: 0,
                }),
            );
            fs.set_ref_for_repo(dot_git, "refs/heads/main", &sha);
            fs.set_ref_for_repo(dot_git, "refs/remotes/origin/main", &sha);
        },
        None,
    )
    .await;

    let chip = cx
        .debug_bounds("git-graph-ref-chip-0-origin & main")
        .expect("the grouped chip is rendered");
    cx.simulate_mouse_down(chip.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(chip.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("MENU_ITEM-main").is_some());
    let remote = cx
        .debug_bounds("MENU_ITEM-origin/main")
        .expect("the menu offers the remote branch");
    cx.simulate_click(remote.center(), Modifiers::none());
    cx.run_until_parked();
    let copy_ref = cx
        .debug_bounds("MENU_ITEM-Copy Ref Name")
        .expect("the remote branch offers Copy Ref Name");
    cx.simulate_click(copy_ref.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("origin/main".to_string())
    );
}

#[gpui::test]
async fn right_clicking_detached_head_offers_no_ref_actions(cx: &mut TestAppContext) {
    let (_, cx) = open_graph(
        cx,
        vec![commit(4, &["HEAD"])],
        |fs, dot_git| fs.set_branch_name(dot_git, None::<&str>),
        None,
    )
    .await;

    let chip = cx
        .debug_bounds("git-graph-ref-chip-0-Detached HEAD")
        .expect("the detached HEAD chip is rendered");
    cx.simulate_mouse_down(chip.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(chip.center(), MouseButton::Right, Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds("MENU_ITEM-Copy Ref Name").is_none());
}

#[gpui::test]
async fn a_commit_with_several_tags_shows_every_tag(cx: &mut TestAppContext) {
    let (_, cx) = open_graph(
        cx,
        vec![commit(5, &["tag: v1.0", "tag: v2.0"])],
        |_, _| {},
        None,
    )
    .await;

    assert!(cx.debug_bounds("git-graph-ref-chip-0-v1.0").is_some());
    assert!(cx.debug_bounds("git-graph-ref-chip-0-v2.0").is_some());
}
