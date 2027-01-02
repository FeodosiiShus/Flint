use super::*;

pub(crate) fn register_git_actions(workspace: &mut Workspace, cx: &mut App) {
    let project = workspace.project().read(cx);
    if project.is_read_only(cx) {
        return;
    }
    if !project.is_via_collab() {
        register_collab_actions(workspace);
    }
    register_stash_and_stage_actions(workspace);
    workspace.register_action(crate::show_ref_picker);
    diff_tabs::text_diff_view::register(workspace);
}

fn register_collab_actions(workspace: &mut Workspace) {
    register_branch_operation_actions(workspace);
    workspace.register_action(
        |workspace, action: &zed_actions::git::CreatePullRequest, window, cx| {
            if let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) {
                panel.update(cx, |panel, cx| {
                    git_panel::RemoteOperations.create_pull_request(panel, action, window, cx);
                });
            }
        },
    );
    workspace.register_action(|workspace, _: &git::Fetch, window, cx| {
        let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            git_panel::RemoteOperations.fetch(panel, true, window, cx);
        });
    });
    workspace.register_action(|workspace, _: &git::FetchFrom, window, cx| {
        let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            git_panel::RemoteOperations.fetch(panel, false, window, cx);
        });
    });
    workspace.register_action(|workspace, _: &git::Push, window, cx| {
        let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            git_panel::RemoteOperations.push(panel, false, false, window, cx);
        });
    });
    workspace.register_action(|workspace, _: &git::PushTo, window, cx| {
        let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            git_panel::RemoteOperations.push(panel, false, true, window, cx);
        });
    });
    workspace.register_action(force_push);
    workspace.register_action(|workspace, _: &git::Pull, window, cx| {
        let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            git_panel::RemoteOperations.pull(panel, false, window, cx);
        });
    });
    workspace.register_action(|workspace, _: &git::PullRebase, window, cx| {
        let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            git_panel::RemoteOperations.pull(panel, true, window, cx);
        });
    });
}

fn register_panel_action<A, F>(workspace: &mut Workspace, apply: F)
where
    A: gpui::Action,
    F: Fn(&mut git_panel::GitPanel, &A, &mut gpui::Window, &mut gpui::Context<git_panel::GitPanel>)
        + 'static,
{
    workspace.register_action(move |workspace, action: &A, window, cx| {
        let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| apply(panel, action, window, cx));
    });
}

fn register_stash_and_stage_actions(workspace: &mut Workspace) {
    register_panel_action::<git::StashAll, _>(workspace, |panel, action, window, cx| {
        git_panel::StashActions.stash_all(panel, action, window, cx);
    });
    register_panel_action::<git::StashStaged, _>(workspace, |panel, action, window, cx| {
        git_panel::StashActions.stash_staged(panel, action, window, cx);
    });
    register_panel_action::<git::StashTracked, _>(workspace, |panel, action, window, cx| {
        git_panel::StashActions.stash_tracked(panel, action, window, cx);
    });
    register_panel_action::<git::StashPop, _>(workspace, |panel, action, window, cx| {
        git_panel::StashActions.stash_pop(panel, action, window, cx);
    });
    register_panel_action::<git::StashApply, _>(workspace, |panel, action, window, cx| {
        git_panel::StashActions.stash_apply(panel, action, window, cx);
    });
    register_panel_action::<git::StageAll, _>(workspace, |panel, action, window, cx| {
        git_panel::StagingActions.stage_all(panel, action, window, cx);
    });
    register_panel_action::<git::UnstageAll, _>(workspace, |panel, action, window, cx| {
        git_panel::StagingActions.unstage_all(panel, action, window, cx);
    });
    register_panel_action::<git::Uncommit, _>(workspace, |panel, _, window, cx| {
        git_panel::Uncommit.uncommit(panel, window, cx);
    });
    register_panel_action::<git::Init, _>(workspace, |panel, _, window, cx| {
        git_panel::RemoteOperations.git_init(panel, window, cx);
    });
    workspace.register_action(|workspace, _action: &git::Clone, window, cx| {
        let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
            return;
        };

        workspace.toggle_modal(window, cx, |window, cx| {
            GitCloneModal::show(panel, window, cx)
        });
    });
    workspace.register_action(|workspace, _: &git::OpenModifiedFiles, window, cx| {
        open_modified_files(workspace, window, cx);
    });
    workspace.register_action_renderer(|div, workspace, _window, cx| {
        div.when_some(
            file_diff_entry(workspace, cx),
            |div, (entry, repository)| {
                let workspace = workspace.weak_handle();
                div.on_action(move |_: &git::OpenFileDiff, window, cx| {
                    open_file_diff(
                        entry.clone(),
                        repository.clone(),
                        workspace.clone(),
                        window,
                        cx,
                    );
                })
            },
        )
    });
    workspace.register_action(|workspace, _: &git::RenameBranch, window, cx| {
        rename_current_branch(workspace, window, cx);
    });
    workspace.register_action(|workspace, _: &git::CopyBranchName, _, cx| {
        copy_branch_name(workspace, cx);
    });
}
