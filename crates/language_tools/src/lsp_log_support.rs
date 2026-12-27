use collections::VecDeque;
use editor::{Editor, actions::MoveToEnd};
use gpui::{App, AppContext as _, Entity, Window};
use language::language_settings::SoftWrap;
use lsp::{LanguageServer, LanguageServerId};
use project::{LanguageServerStatus, lsp_store::log_store::Message};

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

pub(crate) struct ServerInfo {
    pub(crate) id: LanguageServerId,
    pub(crate) capabilities: lsp::ServerCapabilities,
    pub(crate) status: LanguageServerStatus,
}

impl ServerInfo {
    pub(crate) fn new(server: &LanguageServer) -> Self {
        Self {
            id: server.server_id(),
            capabilities: server.capabilities(),
            status: LanguageServerStatus {
                name: server.name(),
                language_name: None,
                server_version: server.version(),
                server_readable_version: server.readable_version(),
                pending_work: Default::default(),
                has_pending_diagnostic_updates: false,
                progress_tokens: Default::default(),
                worktree: None,
                binary: Some(server.binary().clone()),
                configuration: Some(server.configuration().clone()),
                workspace_folders: server.workspace_folders(),
                process_id: server.process_id(),
            },
        }
    }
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
