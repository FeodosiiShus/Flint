use std::{cell::RefCell, ops::Range, rc::Rc};

use collections::HashMap;
use gpui::prelude::*;
use multi_buffer::BufferOffset;
use pretty_assertions::assert_eq;
use rope::Point;
use text::BufferId;

use super::*;

struct SplitEditorTestView {
    editor: Entity<SplittableEditor>,
}

impl Render for SplitEditorTestView {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        self.editor.clone()
    }
}

fn init_without_workspace_window(
    cx: &mut gpui::TestAppContext,
    style: DiffViewStyle,
) -> &mut VisualTestContext {
    cx.update(|cx| {
        let store = SettingsStore::test(cx);
        cx.set_global(store);
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.editor.diff_view_style = Some(style);
            });
        });
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        crate::init(cx);
    });
    let cx = cx.add_empty_window();
    cx.simulate_resize(gpui::size(px(1200.), px(400.)));
    cx
}

fn flush_split_layout(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn open_without_workspace_editor(
    cx: &mut VisualTestContext,
    style: DiffViewStyle,
) -> Entity<SplittableEditor> {
    let rhs_multibuffer = cx.new(|cx| {
        let mut multibuffer = MultiBuffer::new(Capability::ReadWrite);
        multibuffer.set_all_diff_hunks_expanded(cx);
        multibuffer
    });
    cx.new_window_entity(|window, cx| {
        let editor = SplittableEditor::without_workspace(style, rhs_multibuffer, window, cx);
        editor.update_editors(cx, |editor, cx| {
            editor.set_soft_wrap_mode(SoftWrap::None, cx);
        });
        editor
    })
}

#[gpui::test]
async fn test_without_workspace_splits_only_with_changes(cx: &mut gpui::TestAppContext) {
    let cx = init_without_workspace_window(cx, DiffViewStyle::Split);
    let editor = open_without_workspace_editor(cx, DiffViewStyle::Split);
    let _view = cx.replace_root_view(|_, _| SplitEditorTestView {
        editor: editor.clone(),
    });
    flush_split_layout(cx);
    assert!(!editor.read_with(cx, |editor, _| editor.is_split()));

    let base_text = "one\ntwo\nthree\n";
    let (buffer, diff) = buffer_with_diff(base_text, base_text, cx);
    editor.update(cx, |editor, cx| {
        editor.update_excerpts_for_path(
            PathKey::sorted(0),
            buffer.clone(),
            vec![Point::new(0, 0)..buffer.read(cx).max_point()],
            0,
            diff.clone(),
            cx,
        );
    });
    cx.run_until_parked();
    editor.update_in(cx, |editor, window, cx| editor.update_split(window, cx));
    cx.run_until_parked();
    assert!(!editor.read_with(cx, |editor, _| editor.is_split()));

    let buffer_snapshot = buffer.update(cx, |buffer, cx| {
        buffer.edit([(Point::new(0, 3)..Point::new(0, 3), " changed")], None, cx);
        buffer.text_snapshot()
    });
    diff.update(cx, |diff, cx| {
        diff.recalculate_diff_sync(&buffer_snapshot, cx);
    });
    cx.run_until_parked();
    editor.update_in(cx, |editor, window, cx| editor.update_split(window, cx));
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.is_split()));

    let buffer_snapshot = buffer.update(cx, |buffer, cx| {
        buffer.edit([(Point::new(0, 3)..Point::new(0, 11), "")], None, cx);
        buffer.text_snapshot()
    });
    diff.update(cx, |diff, cx| {
        diff.recalculate_diff_sync(&buffer_snapshot, cx);
    });
    cx.run_until_parked();
    editor.update_in(cx, |editor, window, cx| editor.update_split(window, cx));
    cx.run_until_parked();
    assert!(!editor.read_with(cx, |editor, _| editor.is_split()));
}

#[gpui::test]
async fn test_without_workspace_lhs_open_excerpts_emits_event(cx: &mut gpui::TestAppContext) {
    let cx = init_without_workspace_window(cx, DiffViewStyle::Split);
    let editor = open_without_workspace_editor(cx, DiffViewStyle::Split);
    cx.run_until_parked();

    let base_text = "alpha\nbeta\ngamma\n";
    let current_text = "inserted\nalpha\nbeta\ngamma\n";
    let (buffer, diff) = buffer_with_diff(base_text, current_text, cx);
    editor.update(cx, |editor, cx| {
        editor.update_excerpts_for_path(
            PathKey::sorted(0),
            buffer.clone(),
            vec![Point::new(0, 0)..buffer.read(cx).max_point()],
            0,
            diff.clone(),
            cx,
        );
    });
    cx.run_until_parked();
    editor.update_in(cx, |editor, window, cx| editor.update_split(window, cx));
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.is_split()));

    let requests: Rc<
        RefCell<
            Vec<(
                HashMap<BufferId, (Vec<Range<BufferOffset>>, Option<u32>)>,
                bool,
            )>,
        >,
    > = Rc::new(RefCell::new(Vec::new()));
    let recorded = requests.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&editor, move |_, event: &crate::EditorEvent, _| {
            if let crate::EditorEvent::OpenExcerptsRequested {
                selections_by_buffer,
                split,
            } = event
            {
                recorded
                    .borrow_mut()
                    .push((selections_by_buffer.clone(), *split));
            }
        })
    });

    let lhs_editor = editor.read_with(cx, |editor, _| {
        editor.lhs_editor().expect("should have lhs").clone()
    });
    lhs_editor.update_in(cx, |lhs, window, cx| {
        lhs.change_selections(
            crate::SelectionEffects::no_scroll(),
            window,
            cx,
            |selections| {
                selections.select_ranges([Point::new(0, 0)..Point::new(0, 5)]);
            },
        );
        lhs.open_excerpts(&crate::actions::OpenExcerpts, window, cx);
    });
    cx.run_until_parked();

    let requests = requests.borrow();
    assert_eq!(requests.len(), 1);
    let (selections_by_buffer, split) = &requests[0];
    assert!(!*split);
    let rhs_buffer_id = buffer.read_with(cx, |buffer, _| buffer.remote_id());
    let (ranges, scroll_offset) = selections_by_buffer
        .get(&rhs_buffer_id)
        .expect("the request should target the right editor's buffer");
    assert_eq!(*scroll_offset, None);
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0], BufferOffset(9)..BufferOffset(14));
    let snapshot = buffer.read_with(cx, |buffer, _| buffer.text_snapshot());
    assert_eq!(snapshot.offset_to_point(9), Point::new(1, 0));
    assert_eq!(snapshot.offset_to_point(14), Point::new(1, 5));
}

#[gpui::test]
async fn test_unsplitting_while_left_column_is_focused_focuses_right_column(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Focusable as _;
    let cx = init_without_workspace_window(cx, DiffViewStyle::Split);
    let editor = open_without_workspace_editor(cx, DiffViewStyle::Split);
    let _view = cx.replace_root_view(|_, _| SplitEditorTestView {
        editor: editor.clone(),
    });
    flush_split_layout(cx);
    let (buffer, diff) = buffer_with_diff("one\ntwo\n", "one\nchanged\n", cx);
    editor.update(cx, |editor, cx| {
        editor.update_excerpts_for_path(
            PathKey::sorted(0),
            buffer.clone(),
            vec![Point::new(0, 0)..buffer.read(cx).max_point()],
            0,
            diff.clone(),
            cx,
        );
    });
    cx.run_until_parked();
    editor.update_in(cx, |editor, window, cx| editor.update_split(window, cx));
    cx.run_until_parked();
    assert!(editor.read_with(cx, |editor, _| editor.is_split()));
    let lhs = editor.read_with(cx, |editor, _| editor.lhs_editor().expect("split").clone());
    let rhs = editor.read_with(cx, |editor, _| editor.rhs_editor().clone());
    lhs.update_in(cx, |lhs, window, cx| lhs.focus_handle(cx).focus(window, cx));
    cx.run_until_parked();
    assert!(cx.update(|window, cx| lhs.read(cx).focus_handle(cx).contains_focused(window, cx)));
    editor.update_in(cx, |editor, window, cx| {
        editor.toggle_split(&crate::ToggleSplitDiff, window, cx);
    });
    cx.run_until_parked();
    assert!(!editor.read_with(cx, |editor, _| editor.is_split()));
    assert!(
        cx.update(|window, cx| rhs.read(cx).focus_handle(cx).contains_focused(window, cx)),
        "the right column gets the keyboard when the left column goes away"
    );
}
