use std::{ops::Range, sync::Arc};

use gpui::{InteractiveElement as _, IntoElement as _};
use multi_buffer::{Anchor, ToPoint as _};
use project::bookmark_store::BookmarkStore;
use rope::Point;
use ui::{Color, Context, Label, LabelCommon as _, ParentElement as _, Styled as _, div};

use crate::{
    Editor,
    display_map::{BlockPlacement, BlockProperties, BlockStyle},
};

impl Editor {
    /// Puts the label of each bookmark of the Bookmarks view above its line.
    pub(super) fn show_bookmark_labels(
        &mut self,
        ranges: &[Range<Anchor>],
        cx: &mut Context<Self>,
    ) {
        let Some(tab_state) = self.bookmarks_tab_state.clone() else {
            return;
        };
        let (Some(project), Some(bookmark_store)) =
            (self.project.clone(), self.bookmark_store.clone())
        else {
            return;
        };

        let editor_id = cx.entity_id();
        let old_blocks = tab_state.update(cx, |state, _| state.label_blocks.remove(&editor_id));
        if let Some(old_blocks) = old_blocks {
            self.remove_blocks(old_blocks.into_iter().collect(), None, cx);
        }

        let snapshot = self.buffer.read(cx).snapshot(cx);
        let blocks = ranges
            .iter()
            .filter(|range| snapshot.can_resolve(&range.start))
            .filter_map(|range| {
                let row = range.start.to_point(&snapshot).row;
                let position = snapshot.anchor_before(Point::new(row, 0));
                let (buffer_anchor, buffer_snapshot) =
                    snapshot.anchor_to_buffer_anchor(position)?;
                let buffer = project
                    .read(cx)
                    .buffer_for_id(buffer_anchor.buffer_id, cx)?;
                let label =
                    bookmark_label(&bookmark_store, buffer, buffer_anchor, buffer_snapshot, cx)?;
                Some(BlockProperties {
                    placement: BlockPlacement::Above(position),
                    height: Some(1),
                    style: BlockStyle::Flex,
                    render: Arc::new(move |block_cx| {
                        let label = label.clone();
                        let selector = label.clone();
                        div()
                            .pl(block_cx.margins.gutter.full_width())
                            .debug_selector(move || format!("bookmark-label:{selector}"))
                            .child(Label::new(label).color(Color::Muted).single_line())
                            .into_any_element()
                    }),
                    priority: 0,
                })
            })
            .collect::<Vec<_>>();

        let block_ids = self.insert_blocks(blocks, None, cx);
        tab_state.update(cx, |state, _| {
            state.label_blocks.insert(editor_id, block_ids);
        });
    }
}

fn bookmark_label(
    bookmark_store: &gpui::Entity<BookmarkStore>,
    buffer: gpui::Entity<language::Buffer>,
    anchor: text::Anchor,
    snapshot: &text::BufferSnapshot,
    cx: &mut Context<Editor>,
) -> Option<String> {
    let row = snapshot.summary_for_anchor::<Point>(&anchor).row;
    let line_end = Point::new(row, snapshot.line_len(row));
    bookmark_store
        .update(cx, |store, cx| {
            store.bookmarks_for_buffer(
                buffer,
                anchor..snapshot.anchor_after(line_end),
                snapshot,
                cx,
            )
        })
        .into_iter()
        .map(|bookmark| bookmark.label)
        .find(|label| !label.is_empty())
}

#[cfg(test)]
mod tests {
    use crate::{
        Editor, EditorMode, MultiBuffer,
        actions::{ToggleBookmarkWithLabel, ViewBookmarks},
        editor_tests::init_test,
    };
    use gpui::{AppContext as _, Focusable as _, TestAppContext, VisualTestContext};
    use project::{FakeFs, Project};
    use serde_json::json;
    use util::{path, rel_path::rel_path};
    use workspace::MultiWorkspace;

    #[gpui::test]
    async fn test_bookmarks_view_shows_labels(cx: &mut TestAppContext) {
        init_test(cx, |_| {});

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/a"), json!({ "sample.txt": "one\ntwo\n" }))
            .await;
        let project = Project::test(fs, [path!("/a").as_ref()], cx).await;
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let mut cx = VisualTestContext::from_window(*window, cx);
        let worktree_id = project.update(&mut cx, |project, cx| {
            project.worktrees(cx).next().unwrap().read(cx).id()
        });
        let buffer = project
            .update(&mut cx, |project, cx| {
                project.open_buffer((worktree_id, rel_path("sample.txt")), cx)
            })
            .await
            .unwrap();
        workspace.update_in(&mut cx, |workspace, window, cx| {
            let multibuffer = cx.new(|cx| MultiBuffer::singleton(buffer, cx));
            let editor = cx.new(|cx| {
                Editor::new(
                    EditorMode::full(),
                    multibuffer,
                    Some(project.clone()),
                    window,
                    cx,
                )
            });
            workspace.add_item_to_active_pane(Box::new(editor.clone()), None, true, window, cx);
            window.focus(&editor.focus_handle(cx), cx);
        });
        cx.run_until_parked();

        cx.dispatch_action(ToggleBookmarkWithLabel);
        cx.run_until_parked();
        cx.simulate_input("qzlabel");
        cx.dispatch_action(menu::Confirm);
        cx.run_until_parked();

        cx.dispatch_action(ViewBookmarks);
        cx.run_until_parked();

        assert!(
            cx.debug_bounds("bookmark-label:qzlabel").is_some(),
            "the Bookmarks view shows the label"
        );
    }
}
