use super::*;

pub(super) fn configure_editor(
    editor: &mut Editor,
    window: &mut Window,
    cx: &mut Context<Editor>,
    targets: super::super::diff_comment::DiffMenuTargets,
) {
    let super::super::diff_comment::DiffMenuTargets {
        view,
        inspector,
        is_new_version,
    } = targets;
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
            super::super::diff_comment::DiffMenuTargets {
                view: menu_view.clone(),
                inspector: menu_inspector.clone(),
                is_new_version,
            },
            window,
            cx,
        )
    });
    {
        let button_view = view.clone();
        let button_inspector = inspector.clone();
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
                    super::super::diff_note_origin::NoteTargets {
                        view: button_view.clone(),
                        inspector: button_inspector.clone(),
                    },
                    window,
                    cx,
                )
            },
        );
        editor::set_custom_gutter_hover_button_clicked(
            editor,
            move |editor_entity, row, window, cx| {
                super::super::diff_note_origin::gutter_note_clicked(
                    editor_entity,
                    row,
                    super::super::diff_note_origin::NoteTargets {
                        view: view.clone(),
                        inspector: inspector.clone(),
                    },
                    window,
                    cx,
                )
            },
        );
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
    targets: super::super::diff_comment::DiffMenuTargets,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<Entity<ContextMenu>> {
    super::super::diff_comment::custom_context_menu(editor, point, targets, window, cx)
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

    fn render_buffer_header_trailing_controls(
        &self,
        _for_excerpt: &multi_buffer::ExcerptBoundaryInfo,
        buffer: &language::BufferSnapshot,
        _window: &Window,
        cx: &gpui::App,
    ) -> Option<gpui::AnyElement> {
        let view = self.changes_view.upgrade()?;
        let path =
            super::super::diff_comment::buffer_path_for_header(buffer, &self.changes_view, cx)?;
        let count = view.read_with(cx, |view, _| view.note_count_for_path(&path));
        if count == 0 {
            return None;
        }
        let selector = format!("inspector-note-count-{}", super::super::file_name(&path));
        let badge = super::super::note_count::note_count_badge(
            ("inspector-note-count", buffer.remote_id().to_proto()).into(),
            selector,
            count,
            path,
            self.inspector.clone(),
            cx,
        );
        Some(badge)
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
        extend_inspector_path_menu(
            menu,
            PathMenuRequest {
                path: &path,
                inspector: &self.inspector,
                include_copy_path: false,
                row: None,
            },
            cx,
        )
    }
}
