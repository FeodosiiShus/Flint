//! A loaded file's editor setup, and what its diff is compared against.

use std::sync::Arc;

use editor::{
    Bias, Direction, HiddenDiffHunkRenderer, SelectionEffects, ToPoint as _, scroll::Autoscroll,
};
use gpui::{App, Context, Entity, WeakEntity, Window};
use language::language_settings::SoftWrap;
use language::{Buffer, Point};

use super::changes_view::{InspectorPathMenu, extend_inspector_path_menu};
use super::file_tab::FileTab;
use super::*;
use crate::thread::DiffState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FileTabPlace {
    FirstChange,
    Row(u32),
}

#[derive(Clone, Debug)]
pub(super) enum FileTabBase {
    Text,
    Committed(Arc<crate::thread::FileDiff>),
}

impl PartialEq for FileTabBase {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text, Self::Text) => true,
            (Self::Committed(one), Self::Committed(other)) => {
                Arc::ptr_eq(one, other) || one.old_text == other.old_text
            }
            (Self::Text, Self::Committed(_)) | (Self::Committed(_), Self::Text) => false,
        }
    }
}

pub(super) fn base_text(base: &FileTabBase, buffer: &Entity<Buffer>, cx: &App) -> Option<Arc<str>> {
    match base {
        FileTabBase::Text => Some(Arc::from(buffer.read(cx).text())),
        FileTabBase::Committed(diff) => diff.old_text.as_deref().map(Arc::from),
    }
}

pub(super) fn deleted_note(change: &ChangedFile) -> Option<String> {
    if let [DiffLine::Hunk(note)] = change.lines.as_ref()
        && !note.starts_with("@@")
    {
        return Some(note.clone());
    }
    if !change.lines.is_empty() {
        return None;
    }
    match change.state {
        DiffState::Pending => Some("Comparing…".to_string()),
        DiffState::TooLarge => Some("Too large to compare line by line".to_string()),
        DiffState::Ready => None,
    }
}

pub(super) fn desired_file_base(changes: &[ChangedFile], path: &Path) -> Option<FileTabBase> {
    let Some(change) = changes
        .iter()
        .find(|change| change.diff.path.as_path() == path)
    else {
        return Some(FileTabBase::Text);
    };
    let has_note = matches!(change.lines.as_ref(), [DiffLine::Hunk(_)]);
    match change.state {
        DiffState::Pending => None,
        DiffState::Ready if !has_note => Some(FileTabBase::Committed(change.diff.clone())),
        DiffState::Ready | DiffState::TooLarge => Some(FileTabBase::Text),
    }
}

fn apply_place_to_editor(
    editor: &Entity<SplittableEditor>,
    place: FileTabPlace,
    window: &mut Window,
    cx: &mut App,
) {
    let rhs_editor = editor.read(cx).rhs_editor().clone();
    match place {
        FileTabPlace::FirstChange => {
            rhs_editor.update(cx, |editor, cx| {
                let snapshot = editor.snapshot(window, cx);
                let position = editor
                    .selections
                    .newest::<Point>(&snapshot.display_snapshot)
                    .head();
                if position != Point::zero() || editor.scroll_position(cx).y != 0. {
                    return;
                }
                if snapshot.buffer_snapshot().diff_hunks().next().is_none() {
                    return;
                }
                editor.go_to_hunk_before_or_after_position(
                    &snapshot,
                    Point::zero(),
                    Direction::Next,
                    true,
                    window,
                    cx,
                );
            });
        }
        FileTabPlace::Row(row) => {
            let multibuffer = rhs_editor.read(cx).buffer().clone();
            let Some(buffer) = multibuffer.read(cx).as_singleton() else {
                return;
            };
            let buffer_point = buffer
                .read(cx)
                .snapshot()
                .clip_point(Point::new(row, 0), Bias::Left);
            let point = {
                let multibuffer = multibuffer.read(cx);
                let Some(anchor) = multibuffer.buffer_point_to_anchor(&buffer, buffer_point, cx)
                else {
                    return;
                };
                anchor.to_point(&multibuffer.snapshot(cx))
            };
            rhs_editor.update(cx, |editor, cx| {
                editor.change_selections(
                    SelectionEffects::scroll(Autoscroll::center()),
                    window,
                    cx,
                    |selections| {
                        selections.select_ranges([point..point]);
                    },
                );
            });
        }
    }
}

pub(super) fn configure_file_editor_sides(
    editor: &Entity<SplittableEditor>,
    path: &Path,
    inspector: WeakEntity<Inspector>,
    cx: &mut App,
) {
    let (rhs_editor, lhs_editor) = {
        let editor = editor.read(cx);
        (editor.rhs_editor().clone(), editor.lhs_editor().cloned())
    };
    configure_file_editor(&rhs_editor, path, inspector.clone(), cx);
    if let Some(lhs_editor) = lhs_editor {
        configure_file_editor(&lhs_editor, path, inspector, cx);
    }
}

pub(super) fn configure_file_editor(
    editor: &Entity<Editor>,
    path: &Path,
    inspector: WeakEntity<Inspector>,
    cx: &mut App,
) {
    let path = path.to_path_buf();
    editor.update(cx, |editor, cx| {
        editor.set_read_only(true);
        editor.set_input_enabled(false);
        editor.disable_inline_diagnostics();
        editor.disable_diagnostics(cx);
        editor.set_show_gutter(true, cx);
        editor.set_show_line_numbers(true, cx);
        editor.set_show_breakpoints(false, cx);
        editor.set_show_bookmarks(false, cx);
        editor.set_show_code_actions(false, cx);
        editor.set_show_wrap_guides(false, cx);
        editor.set_show_indent_guides(false, cx);
        editor.set_soft_wrap_mode(SoftWrap::EditorWidth, cx);
        editor.set_allow_git_diff_scrollbar_markers(true, cx);
        let menu_path = path.clone();
        let menu_inspector = inspector.clone();
        editor.set_custom_context_menu(move |editor, point, window, cx| {
            let snapshot = editor.display_snapshot(cx);
            let point = snapshot.display_point_to_point(point, Bias::Right);
            let line = snapshot
                .buffer_snapshot()
                .point_to_buffer_point(point)
                .map_or(1, |(_, buffer_point)| buffer_point.row + 1);
            let has_selection = editor.has_non_empty_selection(&snapshot);
            let focus = editor.focus_handle(cx);
            let path = menu_path.clone();
            let inspector = menu_inspector.clone();
            Some(ContextMenu::build(window, cx, move |menu, _, cx| {
                let menu = menu
                    .context(focus.clone())
                    .action_disabled_when(!has_selection, "Copy", Box::new(editor::actions::Copy))
                    .separator();
                extend_inspector_path_menu(
                    menu,
                    InspectorPathMenu {
                        path: path.clone(),
                        inspector: inspector.clone(),
                        include_copy_path: true,
                        row: Some(line),
                    },
                    cx,
                )
            }))
        });
    });
}

pub(super) fn setup_file_editor(
    editor: &Entity<SplittableEditor>,
    path: &Path,
    inspector: WeakEntity<Inspector>,
    cx: &mut App,
) {
    let rhs_editor = editor.read(cx).rhs_editor().clone();
    configure_file_editor(&rhs_editor, path, inspector, cx);
    editor.update(cx, |editor, cx| {
        editor.set_diff_hunk_renderer(Some(Arc::new(HiddenDiffHunkRenderer)), cx);
    });
}

pub(super) fn apply_place(tab: &mut FileTab, is_pending: bool, window: &mut Window, cx: &mut App) {
    let Some(place) = tab.diff.place else {
        return;
    };
    if is_pending && matches!(place, FileTabPlace::FirstChange) {
        return;
    }
    let Some(place) = tab.diff.place.take() else {
        return;
    };
    let FileContent::Loaded { editor, .. } = &tab.content else {
        tab.diff.place = Some(place);
        return;
    };
    let editor = editor.clone();
    apply_place_to_editor(&editor, place, window, cx);
}
