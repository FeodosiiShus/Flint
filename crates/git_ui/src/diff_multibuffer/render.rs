use super::*;
use crate::diff_multibuffer::staging::{change_all_files_stage, commit_in_shown_repository};

#[derive(Clone)]
pub(super) struct DiffRenderState {
    is_empty: bool,
    is_loading: bool,
    tree_diff_error: bool,
    empty_label: SharedString,
}

pub(super) fn render_view(
    diff: &mut DiffMultibuffer,
    cx: &mut Context<DiffMultibuffer>,
) -> gpui::Div {
    let state = diff_render_state(diff, cx);
    with_diff_actions(diff, state.is_empty, cx)
        .bg(cx.theme().colors().editor_background)
        .child(ui::background_image_layer(
            ui::BackgroundImageTarget::EditorAndTools,
            ui::BackgroundImageArea::Window,
            cx.theme().colors().editor_background,
            true,
            gpui::Corners::default(),
        ))
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .when(state.is_empty && state.is_loading, |el| {
            el.child(loading_state())
        })
        .when(state.is_empty && !state.is_loading, |el| {
            el.child(empty_state_element(diff, state.clone(), cx))
        })
        .when(!state.is_empty, |el| el.child(diff.editor.clone()))
}

fn diff_render_state(diff: &DiffMultibuffer, cx: &App) -> DiffRenderState {
    let is_empty = diff.multibuffer.read(cx).is_empty();
    let is_loading = diff.branch_diff.read(cx).is_tree_base_loading()
        || (!diff.loaded && !diff._task.is_ready());
    let tree_diff_error = diff.branch_diff.read(cx).tree_diff_error().is_some();
    let empty_label = if tree_diff_error {
        SharedString::from("Could not load diff")
    } else {
        diff.empty_label.clone()
    };
    DiffRenderState {
        is_empty,
        is_loading,
        tree_diff_error,
        empty_label,
    }
}

fn loading_state() -> impl IntoElement {
    h_flex()
        .gap(px(8.))
        .child(Spinner::new("diff-multibuffer-loading"))
        .child(Label::new("Loading\u{2026}").color(Color::Muted))
}

fn empty_state_element(
    diff: &DiffMultibuffer,
    state: DiffRenderState,
    cx: &mut Context<DiffMultibuffer>,
) -> AnyElement {
    let remote_button = if let Some(panel) = diff
        .workspace
        .upgrade()
        .and_then(|workspace| workspace.read(cx).panel::<GitPanel>(cx))
    {
        crate::git_panel::RemoteOperations.render_remote_button(&panel.read(cx), cx)
    } else {
        None
    };
    let keybinding_focus_handle = diff.focus_handle(cx);
    empty_state::empty_state(
        state.empty_label,
        &diff.not_shown,
        state.tree_diff_error,
        diff.diff_base(cx),
        remote_button,
        keybinding_focus_handle,
        cx,
    )
    .into_any_element()
}

fn with_diff_actions(
    diff: &mut DiffMultibuffer,
    is_empty: bool,
    cx: &mut Context<DiffMultibuffer>,
) -> gpui::Div {
    let focus_handle = &diff.focus_handle;
    div()
        .track_focus(focus_handle)
        // Keep the GitDiff context even when empty, so cmd-z still
        // reaches the retained-buffer undo below when the editor (and
        // its Editor context) is not rendered.
        .key_context(if is_empty {
            "GitDiff EmptyPane"
        } else {
            "GitDiff"
        })
        .on_action(cx.listener(|this, _: &StageAll, _, cx| {
            change_all_files_stage(this, true, cx);
        }))
        .on_action(cx.listener(|this, _: &UnstageAll, _, cx| {
            change_all_files_stage(this, false, cx);
        }))
        .on_action(cx.listener(|this, _: &Commit, window, cx| {
            commit_in_shown_repository(this, ForceMode::Commit, window, cx);
        }))
        // A file without hunks has no hunk for the editor's Toggle Staged
        // or Restore to act on; those actions stage or restore the whole
        // file instead, from the view's own base. For a file with hunks
        // they bubble to the editor, which stages the hunk at the cursor
        // as before.
        .capture_action(cx.listener(|this, _: &ToggleStaged, window, cx| {
            if this.toggle_staged_file_at_cursor(window, cx) {
                cx.stop_propagation();
            }
        }))
        // The toolbar's Stage and Unstage buttons dispatch these; on a
        // row without hunks the editor would find nothing to stage, so
        // take the whole file here, as Toggle Staged does. With hunks
        // they bubble to the editor, which stages and moves on.
        .capture_action(cx.listener(|this, _: &StageAndNext, window, cx| {
            if this.whole_file_stage_matches(true, cx) {
                this.stage_or_unstage_selected_hunks(true, true, window, cx);
                cx.stop_propagation();
            }
        }))
        .capture_action(cx.listener(|this, _: &UnstageAndNext, window, cx| {
            if this.whole_file_stage_matches(false, cx) {
                this.stage_or_unstage_selected_hunks(false, true, window, cx);
                cx.stop_propagation();
            }
        }))
        .capture_action(cx.listener(|this, _: &Restore, window, cx| {
            if this.restore_file_at_cursor(window, cx) {
                cx.stop_propagation();
            }
        }))
        .on_action(cx.listener(|this, _: &Amend, window, cx| {
            commit_in_shown_repository(this, ForceMode::Amend, window, cx);
        }))
        // Only the retained case is intercepted: a blocked transaction
        // is readmitted and undone here (or swallowed rather than
        // undoing an older edit). Everything else bubbles to the editor,
        // whose BufferEdited event starts the usual delayed autosave.
        .capture_action(cx.listener(|this, _: &Undo, window, cx| {
            if this.undo_or_redo_retained(false, window, cx) {
                cx.stop_propagation();
            }
        }))
        .capture_action(cx.listener(|this, _: &Redo, window, cx| {
            if this.undo_or_redo_retained(true, window, cx) {
                cx.stop_propagation();
            }
        }))
}
