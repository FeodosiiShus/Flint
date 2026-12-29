use super::*;
use crate::{DisplayPoint, DisplayRow, EditorElement, SelectionEffects, display_map::HighlightKey};
use gpui::{TestAppContext, UpdateGlobal as _, VisualTestContext};
use multi_buffer::AnchorRangeExt as _;
use std::ops::Range;
use workspace::item::Item;

const TYPESCRIPT_SOURCE: &str = r#"class Counter {
  value = 0;

  add(amount: number) {
    if (amount > 0) {
      this.value = this.value + amount;
    }
    return this.value;
  }
}

function outside() {
  return 42;
}
"#;

async fn split_typescript_editor(
    cx: &mut TestAppContext,
) -> (Entity<Editor>, Entity<Editor>, &mut VisualTestContext) {
    init_test(cx, |_| {});
    cx.update(|cx| {
        settings::SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.editor.sticky_scroll = Some(settings::StickyScrollContent {
                    enabled: Some(true),
                });
            });
        });
    });

    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/dir"), json!({ "file.ts": TYPESCRIPT_SOURCE }))
        .await;
    let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;
    project.read_with(cx, |project, _| {
        project.languages().add(languages::language(
            "typescript",
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        ));
    });

    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window has a workspace");
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    let editor = workspace
        .update_in(cx, |workspace, window, cx| {
            workspace.open_abs_path(
                PathBuf::from(path!("/dir/file.ts")),
                workspace::OpenOptions::default(),
                window,
                cx,
            )
        })
        .await
        .expect("the file opens")
        .downcast::<Editor>()
        .expect("the file opens in an editor");
    cx.run_until_parked();

    editor.update_in(cx, |editor, window, cx| {
        editor.change_selections(SelectionEffects::no_scroll(), window, cx, |selections| {
            selections.select_display_ranges([
                DisplayPoint::new(DisplayRow(4), 0)..DisplayPoint::new(DisplayRow(4), 0)
            ]);
        });
    });
    cx.dispatch_action(crate::actions::MoveToEndOfLine::default());
    editor.update_in(cx, |editor, window, cx| {
        editor.scroll(gpui::Point::new(0., 4.), window, cx);
    });
    cx.run_until_parked();

    cx.dispatch_action(workspace::SplitRight::default());
    cx.run_until_parked();

    let panes = workspace.read_with(cx, |workspace, _| workspace.panes().to_vec());
    assert_eq!(panes.len(), 2, "Split Right opens a second pane");
    let original = panes[0]
        .read_with(cx, |pane, _| pane.active_item())
        .expect("the left pane has an editor")
        .downcast::<Editor>()
        .expect("the left pane has an editor");
    let clone = panes[1]
        .read_with(cx, |pane, _| pane.active_item())
        .expect("the right pane has an editor")
        .downcast::<Editor>()
        .expect("the right pane has an editor");
    assert_eq!(
        original.entity_id(),
        editor.entity_id(),
        "the left pane keeps the original editor"
    );
    assert_ne!(
        clone.entity_id(),
        editor.entity_id(),
        "the right pane has its own editor"
    );
    (original, clone, cx)
}

fn visible_breadcrumbs(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<String> {
    editor.read_with(cx, |editor, cx| {
        editor
            .breadcrumbs(cx)
            .expect("a singleton editor has breadcrumbs")
            .0
            .into_iter()
            .map(|segment| segment.text.to_string())
            .collect()
    })
}

fn sticky_header_positions(
    editor: &Entity<Editor>,
    cx: &mut VisualTestContext,
) -> Vec<(u32, u32, f64)> {
    editor.update_in(cx, |editor, window, cx| {
        let snapshot = editor.snapshot(window, cx);
        EditorElement::sticky_headers(editor, &snapshot)
            .into_iter()
            .map(|header| {
                (
                    header.start_point.row,
                    header.start_point.column,
                    header.offset,
                )
            })
            .collect()
    })
}

fn bracket_highlights(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Range<usize>> {
    editor.update_in(cx, |editor, window, cx| {
        let snapshot = editor.snapshot(window, cx);
        let buffer_snapshot = snapshot.buffer_snapshot();
        snapshot
            .text_highlight_ranges(HighlightKey::MatchingBracket)
            .map(|highlights| {
                highlights
                    .1
                    .iter()
                    .map(|range| {
                        let range = range.to_offset(buffer_snapshot);
                        range.start.0..range.end.0
                    })
                    .collect()
            })
            .unwrap_or_default()
    })
}

#[gpui::test]
async fn split_right_pane_shows_breadcrumbs_without_being_clicked(cx: &mut TestAppContext) {
    let (original, clone, cx) = split_typescript_editor(cx).await;

    let original_breadcrumbs = visible_breadcrumbs(&original, cx);
    assert!(
        original_breadcrumbs
            .iter()
            .any(|segment| segment.contains("Counter")),
        "the original pane shows the class breadcrumb: {original_breadcrumbs:?}"
    );
    assert!(
        original_breadcrumbs
            .iter()
            .any(|segment| segment.contains("add")),
        "the original pane shows the method breadcrumb: {original_breadcrumbs:?}"
    );

    let clone_breadcrumbs = visible_breadcrumbs(&clone, cx);
    assert_eq!(
        clone_breadcrumbs, original_breadcrumbs,
        "the new pane shows the same breadcrumbs before any click or scroll"
    );
}

#[gpui::test]
async fn split_right_pane_shows_sticky_lines_without_being_clicked(cx: &mut TestAppContext) {
    let (original, clone, cx) = split_typescript_editor(cx).await;

    let original_sticky_headers = sticky_header_positions(&original, cx);
    assert_eq!(
        original_sticky_headers.len(),
        2,
        "the original pane sticks the class and method: {original_sticky_headers:?}"
    );

    let clone_sticky_headers = sticky_header_positions(&clone, cx);
    assert_eq!(
        clone_sticky_headers, original_sticky_headers,
        "the new pane shows the same sticky lines before any click or scroll"
    );
}

#[gpui::test]
async fn split_right_pane_shows_bracket_highlight_without_being_clicked(cx: &mut TestAppContext) {
    let (original, clone, cx) = split_typescript_editor(cx).await;

    let original_brackets = bracket_highlights(&original, cx);
    assert_eq!(
        original_brackets.len(),
        2,
        "the original pane highlights the brace pair at the cursor: {original_brackets:?}"
    );

    let clone_brackets = bracket_highlights(&clone, cx);
    assert_eq!(
        clone_brackets, original_brackets,
        "the new pane highlights the same brace pair before any click or scroll"
    );
}
