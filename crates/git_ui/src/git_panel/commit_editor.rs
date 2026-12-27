use editor::Editor;
use gpui::{Context, Entity, Focusable};
use project::Project;
use ui::ContextMenu;

pub(crate) fn configure_commit_message_editor(
    editor: &mut Editor,
    project: Entity<Project>,
    cx: &mut Context<Editor>,
) {
    editor.set_collaboration_hub(Box::new(project));
    editor.set_use_autoclose(false);
    editor.set_show_gutter(false, cx);
    editor.set_use_modal_editing(true);
    editor.set_show_wrap_guides(false, cx);
    editor.set_show_indent_guides(false, cx);
    editor.set_custom_context_menu(|editor, _point, window, cx| {
        let has_selection = editor.has_non_empty_selection(&editor.display_snapshot(cx));
        let focus_handle = editor.focus_handle(cx);

        Some(ContextMenu::build(window, cx, |menu, _, _| {
            menu.context(focus_handle)
                .action_disabled_when(!has_selection, "Cut", Box::new(editor::actions::Cut))
                .action_disabled_when(!has_selection, "Copy", Box::new(editor::actions::Copy))
                .action("Paste", Box::new(editor::actions::Paste))
        }))
    });
}
