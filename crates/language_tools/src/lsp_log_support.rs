use collections::VecDeque;
use editor::{Editor, actions::MoveToEnd};
use gpui::{App, AppContext as _, Entity, Window};
use language::language_settings::SoftWrap;
use project::lsp_store::log_store::Message;

pub(crate) fn log_contents<T: Message>(
    lines: &VecDeque<T>,
    level: <T as Message>::Level,
) -> String {
    lines
        .iter()
        .filter(|message| message.should_include(level))
        .flat_map(|message| [message.as_ref(), "\n"])
        .collect()
}

pub(crate) fn initialize_new_editor(
    content: String,
    move_to_end: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Editor> {
    cx.new(|cx| {
        let mut editor = Editor::multi_line(window, cx);
        editor.set_text(content, window, cx);
        editor.set_show_git_diff_gutter(false, cx);
        editor.set_show_bookmarks(false, cx);
        editor.set_show_breakpoints(false, cx);
        editor.set_read_only(true);
        editor.set_soft_wrap_mode(SoftWrap::EditorWidth, cx);
        if move_to_end {
            editor.move_to_end(&MoveToEnd, window, cx);
        }
        editor
    })
}
