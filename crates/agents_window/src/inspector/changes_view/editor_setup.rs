use super::*;

pub(super) fn configure_editor(
    editor: &mut Editor,
    window: &mut Window,
    cx: &mut Context<Editor>,
    view: WeakEntity<ChangesView>,
    inspector: WeakEntity<Inspector>,
    is_new_version: bool,
) {
    editor.set_read_only(true);
    editor.set_show_gutter(true, cx);
    editor.set_show_line_numbers(true, cx);
    editor.set_show_code_actions(false, cx);
    editor.disable_inline_diagnostics();
    editor.disable_diagnostics(cx);
    editor.disable_code_lens(cx);
    editor.disable_mouse_wheel_zoom();
    editor.set_soft_wrap_mode(SoftWrap::EditorWidth, cx);
    editor.set_show_wrap_guides(false, cx);
    editor.set_show_indent_guides(false, cx);
    editor.set_show_breakpoints(false, cx);
    editor.set_show_bookmarks(false, cx);
    editor.set_delegate_open_excerpts(true);
    if editor.git_blame_inline_enabled() {
        editor.toggle_git_blame_inline(&ToggleGitBlameInline, window, cx);
    }
    let note_view = view.clone();
    let note_editor = cx.entity();
    let note_inspector = inspector.clone();
    let menu_view = view.clone();
    let menu_inspector = inspector.clone();
    editor.set_custom_context_menu(move |editor, point, window, cx| {
        custom_context_menu(
            editor,
            point,
            menu_view.clone(),
            menu_inspector.clone(),
            is_new_version,
            window,
            cx,
        )
    });
    {
        let button_view = view.clone();
        let button_inspector = inspector.clone();
        let button_editor = cx.entity();
        editor::set_custom_gutter_hover_button(
            editor,
            editor::GutterHoverButtonStyle::new(
                "Add Note",
                Some(Box::new(super::super::diff_comment::AddDiffNote)),
            ),
            move |editor, row, window, cx| {
                super::super::diff_note_origin::gutter_note_button(
                    editor,
                    row,
                    button_view.clone(),
                    button_inspector.clone(),
                    button_editor.clone(),
                    window,
                    cx,
                )
            },
        );
        let clicked_view = view.clone();
        let clicked_inspector = inspector.clone();
        let clicked_editor = cx.entity();
        editor::set_custom_gutter_hover_button_clicked(editor, move |editor, row, window, cx| {
            super::super::diff_note_origin::gutter_note_clicked(
                editor,
                row,
                clicked_view.clone(),
                clicked_inspector.clone(),
                clicked_editor.clone(),
                window,
                cx,
            )
        });
    }
    editor
        .register_action(
            move |_: &super::super::diff_comment::AddDiffNote, window, cx| {
                super::super::diff_comment::add_note_at_cursor(
                    note_editor.clone(),
                    note_view.clone(),
                    note_inspector.upgrade(),
                    window,
                    cx,
                );
            },
        )
        .detach();
}

pub(super) fn custom_context_menu(
    editor: &mut Editor,
    point: editor::DisplayPoint,
    view: WeakEntity<ChangesView>,
    inspector: WeakEntity<Inspector>,
    is_new_version: bool,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<Entity<ContextMenu>> {
    super::super::diff_comment::custom_context_menu(
        editor,
        point,
        view,
        inspector,
        is_new_version,
        window,
        cx,
    )
}

pub(super) struct ChangesAddon {
    pub(super) changes_view: WeakEntity<ChangesView>,
    pub(super) inspector: WeakEntity<Inspector>,
}

impl Addon for ChangesAddon {
    fn to_any(&self) -> &dyn std::any::Any {
        self
    }

    fn override_status_for_buffer_id(&self, buffer_id: BufferId, cx: &App) -> Option<FileStatus> {
        self.changes_view
            .upgrade()?
            .read(cx)
            .status_for_buffer(buffer_id, cx)
    }

    fn extend_buffer_header_context_menu(
        &self,
        menu: ContextMenu,
        buffer: &language::BufferSnapshot,
        _window: &mut Window,
        cx: &mut App,
    ) -> ContextMenu {
        let Some(path) = buffer
            .file()
            .and_then(|file| file.as_local())
            .map(|local| local.abs_path(cx))
        else {
            return menu;
        };
        extend_inspector_path_menu(menu, &path, &self.inspector, false, None, cx)
    }
}
