use super::*;
use gpui::{TestAppContext, VisualTestContext};
use project::{FakeFs, Project};
use serde_json::json;
use std::time::Duration;
use util::{path, rel_path::rel_path};
use workspace::{AppState, MultiWorkspace, Workspace};

fn init_test(cx: &mut TestAppContext) -> Arc<AppState> {
    cx.update(|cx| {
        let state = AppState::test(cx);
        crate::init(cx);
        editor::init(cx);
        state
    })
}

async fn outline_workspace<'a>(
    source: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Workspace>, Entity<Editor>, &'a mut VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/dir"), json!({ "a.rs": source }))
        .await;
    let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;
    project.read_with(cx, |project, _| {
        project.languages().add(language::rust_lang());
    });
    let (multi_workspace, cx) =
        cx.add_window_view(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = cx.read(|cx| multi_workspace.read(cx).workspace().clone());
    let worktree_id = workspace.update(cx, |workspace, cx| {
        workspace.project().update(cx, |project, cx| {
            project.worktrees(cx).next().unwrap().read(cx).id()
        })
    });
    let _buffer = project
        .update(cx, |project, cx| {
            project.open_local_buffer(path!("/dir/a.rs"), cx)
        })
        .await
        .unwrap();
    let editor = workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.open_path((worktree_id, rel_path("a.rs")), None, true, window, cx)
        })
        .await
        .unwrap()
        .downcast::<Editor>()
        .unwrap();
    (workspace, editor, cx)
}

fn open_outline_view(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Entity<Picker<OutlineViewDelegate>> {
    cx.dispatch_action(zed_actions::outline::ToggleOutline);
    cx.executor().advance_clock(Duration::from_millis(200));
    workspace.update(cx, |workspace, cx| {
        workspace
            .active_modal::<OutlineView>(cx)
            .expect("outline modal is open")
            .read(cx)
            .picker
            .clone()
    })
}

fn outline_names(
    picker: &Entity<Picker<OutlineViewDelegate>>,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    picker.read_with(cx, |picker, _| {
        let items = &picker.delegate.outline.items;
        picker
            .delegate
            .matches
            .iter()
            .map(|hit| items[hit.candidate_id()].text.to_string())
            .collect()
    })
}

fn selected_outline_name(
    picker: &Entity<Picker<OutlineViewDelegate>>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    picker.read_with(cx, |picker, _| {
        let delegate = &picker.delegate;
        let entry = delegate.matches.get(delegate.selected_match_index)?;
        Some(
            delegate
                .outline
                .items
                .get(entry.candidate_id())?
                .text
                .to_string(),
        )
    })
}

async fn run_query_actions(
    picker: &Entity<Picker<OutlineViewDelegate>>,
    query: &str,
    cx: &mut VisualTestContext,
) {
    picker
        .update_in(cx, |picker, window, cx| {
            picker
                .delegate
                .update_matches(query.to_string(), window, cx)
        })
        .await;
    cx.run_until_parked();
}

const SYMBOLS_SOURCE: &str = "struct Alpha {\n    alpha_field: i32,\n}\nstruct Beta {\n    beta_field: i32,\n}\nstruct Gamma {\n    gamma_field: i32,\n}\n";

#[gpui::test]
async fn a_match_is_listed_with_the_symbols_that_contain_it(cx: &mut TestAppContext) {
    let (workspace, _editor, cx) = outline_workspace(SYMBOLS_SOURCE, cx).await;
    let picker = open_outline_view(&workspace, cx);
    let cases: [(&str, &[&str], Option<&str>); 2] = [
        (
            "beta_field",
            &["struct Beta", "beta_field"],
            Some("beta_field"),
        ),
        ("zzz", &[], None),
    ];
    for (query, listed, selected) in cases {
        run_query_actions(&picker, query, cx).await;
        assert_eq!(outline_names(&picker, cx), listed, "{query}");
        assert_eq!(
            selected_outline_name(&picker, cx).as_deref(),
            selected,
            "{query}"
        );
    }
}
