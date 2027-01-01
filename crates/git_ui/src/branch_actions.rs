//! The branch actions of the editor window: force push, rename and copy the branch name.

use gpui::{App, ClipboardItem, Context, Window};
use workspace::Workspace;

use crate::branch_operations;
use crate::git_panel::GitPanel;

pub(crate) fn force_push(
    workspace: &mut Workspace,
    _: &git::ForcePush,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    if let Some(context) = active_branch_context(workspace, cx) {
        window.defer(cx, move |window, cx| {
            branch_operations::manage::force_push_current(context, window, cx);
        });
    }
}

pub(crate) fn active_branch_context(
    workspace: &Workspace,
    cx: &App,
) -> Option<branch_operations::BranchContext> {
    let repository = workspace.project().read(cx).active_repository(cx)?;
    Some(branch_operations::BranchContext::new(
        workspace.weak_handle(),
        repository,
    ))
}

pub(crate) fn rename_current_branch(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(panel) = workspace.panel::<GitPanel>(cx) else {
        return;
    };
    let current_branch: Option<String> = panel.update(cx, |panel, cx| {
        let repo = panel.active_repository.as_ref()?;
        let repo = repo.read(cx);
        repo.branch.as_ref().map(|branch| branch.name().to_string())
    });

    let Some(current_branch_name) = current_branch else {
        return;
    };

    let repo = panel.read(cx).active_repository.clone();
    let Some(repo) = repo else {
        return;
    };

    let context = branch_operations::BranchContext::new(workspace.weak_handle(), repo);
    let app: &mut App = cx;
    branch_operations::manage::rename_branch(
        context,
        crate::branch_refs::RefTarget::local(current_branch_name),
        window,
        app,
    );
}

pub(crate) fn copy_branch_name(workspace: &mut Workspace, cx: &mut Context<Workspace>) {
    let Some(panel) = workspace.panel::<GitPanel>(cx) else {
        return;
    };
    let branch_name = panel.update(cx, |panel, cx| {
        let repo = panel.active_repository.as_ref()?;
        let repo = repo.read(cx);
        repo.branch.as_ref().map(|branch| branch.name().to_string())
    });
    if let Some(name) = branch_name {
        cx.write_to_clipboard(ClipboardItem::new_string(name));
    }
}
