use editor::Editor;
use gpui::{AppContext as _, Context, Window};
use settings::Settings as _;
use workspace::WorkspaceSettings;

/// What a launch without a project shows, unless the start page was asked for. The file is there
/// before the first frame: [`Editor::new_file`] adds it later, and some platforms show a window as
/// soon as it exists, with the start page until then.
pub(crate) fn show_empty_file_at_once(
    workspace: &mut workspace::Workspace,
    window: &mut Window,
    cx: &mut Context<workspace::Workspace>,
) {
    match WorkspaceSettings::get_global(cx).restore_on_startup {
        workspace::RestoreOnStartupBehavior::Launchpad => return,
        workspace::RestoreOnStartupBehavior::LastSession
        | workspace::RestoreOnStartupBehavior::LastWorkspace
        | workspace::RestoreOnStartupBehavior::EmptyTab => {}
    }
    let project = workspace.project().clone();
    let buffer = project.update(cx, |project, cx| {
        project.create_local_buffer("", None, true, cx)
    });
    buffer.update(cx, |buffer, _| {
        buffer.set_content_language_detection_enabled(true)
    });
    let editor = cx.new(|cx| Editor::for_buffer(buffer, Some(project), window, cx));
    workspace.add_item_to_active_pane(Box::new(editor), None, true, window, cx);
}
