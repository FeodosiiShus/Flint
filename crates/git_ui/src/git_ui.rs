#![forbid(clippy::excessive_nesting, clippy::mod_module_files)]
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1565 lines")
)]
use commit_modal::CommitModal;
use editor::Editor;

use project::git_store::Repository;
use workspace::{ModalLayer, Toast, notifications::NotificationId};

mod blame_ui;
pub mod clone;

use git::{
    repository::{Branch, CommitDetails, Upstream, UpstreamTracking, UpstreamTrackingStatus},
    status::{FileStatus, StatusCode, UnmergedStatus, UnmergedStatusCode},
};
use gpui::{
    App, ClipboardItem, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    SharedString, Task, WeakEntity, Window,
};
use menu::{Cancel, Confirm};
use project_diff::ProjectDiff;
use time::OffsetDateTime;
use ui::{
    ButtonLike, ButtonLink, ContextMenu, DialogButton, DialogWidth, Modal, ModalFooter,
    ModalHeader, PopoverMenuHandle, Section, prelude::*,
};
use ui_input::InputField;
use workspace::{ModalView, Workspace, notifications::NotifyTaskExt};
use zed_actions;

use crate::{
    commit_view::CommitView,
    git_panel::{GitPanel, GitStatusEntry, RemoteOperationKind},
    solo_diff_view::SoloDiffView,
};

fn dialog_footer(
    id_prefix: &'static str,
    confirm_label: &'static str,
    confirm_disabled: bool,
    cancel: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    confirm: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> ModalFooter {
    let cancel_id = format!("{id_prefix}-cancel");
    ModalFooter::new()
        .end_button(DialogButton::new(cancel_id, "Cancel").on_click(cancel))
        .end_button(
            DialogButton::new(format!("{id_prefix}-confirm"), confirm_label)
                .default_button(true)
                .disabled(confirm_disabled)
                .on_click(confirm),
        )
}

fn notify_on_input<T: 'static>(
    cx: &mut Context<T>,
    input: &Entity<InputField>,
    window: &mut Window,
    edit: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) {
    let (entity, editor) = (cx.entity().downgrade(), input.read(cx).editor().clone());
    editor
        .subscribe(
            Box::new(move |event, window, cx| {
                if let ui_input::ErasedEditorEvent::BufferEdited = event {
                    entity.update(cx, |this, cx| edit(this, window, cx)).ok();
                }
            }),
            window,
            cx,
        )
        .detach();
}

pub mod branch_diff;
pub mod branch_operations;
pub mod branch_picker;
mod branch_refs;
pub mod branches_popup;
pub mod changes_panel;
mod commit_context_menu;
mod commit_modal;
pub mod commit_tooltip;
pub mod commit_view;
mod conflict_view;
pub mod diff_hunk_toolbar;
mod diff_multibuffer;
pub mod git_graph;
mod git_log;
pub mod git_panel;
mod git_panel_settings;
mod git_runtime_diagnostics;
mod git_tool_window;
pub mod merge_tool;
pub mod multi_diff_view;
pub mod picker_prompt;
pub mod project_diff;
mod ref_matcher;
pub(crate) mod remote_output;
pub mod repository_selector;
pub mod solo_diff_view;
pub mod staged_diff;
pub mod stash_picker;
pub mod text_diff_view;
pub mod unstaged_diff;

#[expect(clippy::too_many_lines, reason = "Has to be split")]
pub fn init(cx: &mut App) {
    editor::set_blame_renderer(blame_ui::GitBlameRenderer, cx);
    commit_view::init(cx);
    git_graph::init(cx);
    merge_tool::init(cx);
    branch_operations::init(cx);

    git_ui_core::set_branch_picker_builder(
        |workspace, repository, window, cx| {
            branches_popup::popover(workspace, repository, window, cx)
        },
        cx,
    );

    git_ui_core::set_file_history_opener(
        |workspace, project_path, window, cx| {
            let Some((repo_id, log_source)) =
                git_graph::resolve_file_history_target_from_project_path(
                    workspace,
                    project_path,
                    cx,
                )
            else {
                return;
            };
            let git_store = workspace.project().read(cx).git_store().clone();
            git_graph::open_or_reuse_graph(
                workspace, repo_id, git_store, log_source, None, window, cx,
            );
        },
        cx,
    );

    git_ui_core::set_commit_dialog_opener(
        |folder, agent_working, repository, modal_layer, window, cx| {
            open_detached_commit_dialog(folder, agent_working, repository, modal_layer, window, cx);
        },
        cx,
    );

    cx.observe_new(|editor: &mut Editor, _, cx| {
        conflict_view::register_editor(editor, editor.buffer().clone(), cx);
    })
    .detach();

    cx.observe_new(|workspace: &mut Workspace, _, cx| {
        ProjectDiff::register(workspace, cx);
        staged_diff::StagedDiff::register(workspace, cx);
        unstaged_diff::UnstagedDiff::register(workspace, cx);
        branch_diff::BranchDiff::register(workspace, cx);
        CommitModal::register(workspace);
        git_panel::register(workspace);
        changes_panel::register(workspace);
        repository_selector::register(workspace);
        register_branch_popup_actions(workspace);

        workspace.register_action(
            |workspace, action: &zed_actions::CreateWorktree, window, cx| {
                git_ui_core::worktree_service::handle_create_worktree(
                    workspace, action, window, None, cx,
                );
            },
        );
        workspace.register_action(
            |workspace, action: &zed_actions::SwitchWorktree, window, cx| {
                git_ui_core::worktree_service::handle_switch_worktree(
                    workspace, action, window, None, cx,
                );
            },
        );
        git_ui_core::worktree_dialog::register(workspace);

        workspace.register_action(|workspace, _: &zed_actions::git::Worktree, window, cx| {
            let focused_dock = workspace.focused_dock_position(window, cx);
            let project = workspace.project().clone();
            let workspace_handle = workspace.weak_handle();
            workspace.toggle_modal(window, cx, |window, cx| {
                git_ui_core::worktree_picker::WorktreePicker::new_modal(
                    project,
                    workspace_handle,
                    focused_dock,
                    window,
                    cx,
                )
            });
        });

        workspace.register_action(
            |workspace, action: &zed_actions::OpenWorktreeInNewWindow, window, cx| {
                git_ui_core::worktree_service::handle_open_worktree_in_new_window(
                    workspace, action, window, cx,
                );
            },
        );

        let project = workspace.project().read(cx);
        if project.is_read_only(cx) {
            return;
        }
        if !project.is_via_collab() {
            register_branch_operation_actions(workspace);
            workspace.register_action(
                |workspace, action: &zed_actions::git::CreatePullRequest, window, cx| {
                    if let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) {
                        panel.update(cx, |panel, cx| {
                            panel.create_pull_request(action, window, cx);
                        });
                    }
                },
            );
            workspace.register_action(|workspace, _: &git::Fetch, window, cx| {
                let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                    return;
                };
                panel.update(cx, |panel, cx| {
                    panel.fetch(true, window, cx);
                });
            });
            workspace.register_action(|workspace, _: &git::FetchFrom, window, cx| {
                let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                    return;
                };
                panel.update(cx, |panel, cx| {
                    panel.fetch(false, window, cx);
                });
            });
            workspace.register_action(|workspace, _: &git::Push, window, cx| {
                let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                    return;
                };
                panel.update(cx, |panel, cx| {
                    panel.push(false, false, window, cx);
                });
            });
            workspace.register_action(|workspace, _: &git::PushTo, window, cx| {
                let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                    return;
                };
                panel.update(cx, |panel, cx| {
                    panel.push(false, true, window, cx);
                });
            });
            workspace.register_action(force_push);
            workspace.register_action(|workspace, _: &git::Pull, window, cx| {
                let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                    return;
                };
                panel.update(cx, |panel, cx| {
                    panel.pull(false, window, cx);
                });
            });
            workspace.register_action(|workspace, _: &git::PullRebase, window, cx| {
                let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                    return;
                };
                panel.update(cx, |panel, cx| {
                    panel.pull(true, window, cx);
                });
            });
        }
        workspace.register_action(|workspace, action: &git::StashAll, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.stash_all(action, window, cx);
            });
        });
        workspace.register_action(|workspace, action: &git::StashStaged, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.stash_staged(action, window, cx);
            });
        });
        workspace.register_action(|workspace, action: &git::StashTracked, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.stash_tracked(action, window, cx);
            });
        });
        workspace.register_action(|workspace, action: &git::StashPop, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.stash_pop(action, window, cx);
            });
        });
        workspace.register_action(|workspace, action: &git::StashApply, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.stash_apply(action, window, cx);
            });
        });
        workspace.register_action(|workspace, action: &git::StageAll, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.stage_all(action, window, cx);
            });
        });
        workspace.register_action(|workspace, action: &git::UnstageAll, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.unstage_all(action, window, cx);
            });
        });
        workspace.register_action(|workspace, _: &git::Uncommit, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.uncommit(window, cx);
            })
        });
        workspace.register_action(|workspace, _action: &git::Init, window, cx| {
            let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
                return;
            };
            panel.update(cx, |panel, cx| {
                panel.git_init(window, cx);
            });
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
        workspace.register_action(show_ref_picker);
        text_diff_view::register(workspace);
    })
    .detach();
}

fn register_branch_popup_actions(workspace: &mut Workspace) {
    workspace.register_action(|workspace, _: &zed_actions::git::Branch, window, cx| {
        branches_popup::open_modal(workspace, window, cx);
    });
    workspace.register_action(|workspace, _: &zed_actions::git::Switch, window, cx| {
        branches_popup::open_modal(workspace, window, cx);
    });
    workspace.register_action(
        |workspace, _: &zed_actions::git::CheckoutBranch, window, cx| {
            branches_popup::open_modal(workspace, window, cx);
        },
    );
    workspace.register_action(stash_picker::open);
}

fn register_branch_operation_actions(workspace: &mut Workspace) {
    workspace.register_action(|workspace, _: &git::UpdateProject, window, cx| {
        if let Some(context) = active_branch_context(workspace, cx) {
            window.defer(cx, move |window, cx| {
                branch_operations::integrate::update_project(context, window, cx);
            });
        }
    });
    workspace.register_action(|workspace, _: &git::NewBranch, window, cx| {
        if let Some(context) = active_branch_context(workspace, cx) {
            window.defer(cx, move |window, cx| {
                branch_operations::checkout::new_branch(context, window, cx);
            });
        }
    });
    workspace.register_action(|workspace, _: &git::CheckoutTagOrRevision, window, cx| {
        if let Some(context) = active_branch_context(workspace, cx) {
            window.defer(cx, move |window, cx| {
                branch_operations::checkout::checkout_tag_or_revision(context, window, cx);
            });
        }
    });
    workspace.register_action(|workspace, _: &git::PushDialog, window, cx| {
        if let Some(context) = active_branch_context(workspace, cx) {
            window.defer(cx, move |window, cx| {
                branch_operations::manage::push_current(context, window, cx);
            });
        }
    });
}

/// Opens the commit dialog for a repository that another window asked for, in that
/// window's modal layer. The Git panel of an editor workspace owns the dialog; one
/// without a panel gets a detached one, which works in the repository and is dropped
/// with it.
fn open_detached_commit_dialog(
    folder: std::path::PathBuf,
    agent_working: bool,
    repository: Entity<Repository>,
    modal_layer: Entity<ModalLayer>,
    window: &mut Window,
    cx: &mut App,
) {
    eprintln!("DEBUG opener: called");
    let Some((editor_window, workspace)) = editor_workspace(cx) else {
        eprintln!("DEBUG opener: no editor workspace");
        return;
    };
    eprintln!("DEBUG opener: workspace found");
    let _ = workspace;
    let panel = editor_window
        .update(cx, |multi_workspace, window, cx| {
            let workspace = multi_workspace.workspace().clone();
            workspace
                .read(cx)
                .panel::<git_panel::GitPanel>(cx)
                .unwrap_or_else(|| {
                    let panel = workspace.update(cx, |workspace, cx| {
                        git_panel::GitPanel::new_detached(workspace, repository.clone(), window, cx)
                    });
                    workspace.update(cx, |workspace, cx| {
                        workspace.add_panel(panel.clone(), window, cx);
                    });
                    panel
                })
        })
        .ok();
    let Some(panel) = panel else {
        eprintln!("DEBUG opener: no panel");
        return;
    };
    eprintln!("DEBUG opener: panel found, deferring");
    window.defer(cx, move |window, cx| {
        eprintln!("DEBUG opener: deferred ran");
        panel.update(cx, |panel, cx| {
            panel.open_detached_commit(repository, folder, agent_working, modal_layer, window, cx);
        });
    });
}

fn editor_workspace(
    cx: &App,
) -> Option<(
    gpui::WindowHandle<workspace::MultiWorkspace>,
    Entity<Workspace>,
)> {
    let mut candidates: Vec<(
        gpui::WindowHandle<workspace::MultiWorkspace>,
        Entity<Workspace>,
    )> = Vec::new();
    if let Some(app_state) = workspace::AppState::try_global(cx) {
        candidates = app_state
            .workspace_store
            .read(cx)
            .workspaces_with_windows()
            .filter_map(|(handle, workspace)| {
                let workspace = workspace.upgrade()?;
                let editor_window = handle.downcast::<workspace::MultiWorkspace>()?;
                Some((editor_window, workspace))
            })
            .collect::<Vec<_>>();
    }
    // A workspace made outside the global store (a test's editor window) is still an
    // editor window: find it among the windows on screen.
    if candidates.is_empty() {
        candidates = cx
            .windows()
            .into_iter()
            .filter_map(|handle| handle.downcast::<workspace::MultiWorkspace>())
            .filter_map(|editor_window| {
                let workspace = editor_window
                    .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
                    .ok()?;
                Some((editor_window, workspace))
            })
            .collect();
    }
    candidates
        .iter()
        .find(|(_, workspace)| {
            workspace
                .read(cx)
                .panel::<git_panel::GitPanel>(cx)
                .is_some()
        })
        .or_else(|| candidates.first())
        .cloned()
}

/// `git: force push` goes through the same protected-branch check and confirmation as the
/// Push dialog's Force Push.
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

fn active_branch_context(
    workspace: &Workspace,
    cx: &App,
) -> Option<branch_operations::BranchContext> {
    let repository = workspace.project().read(cx).active_repository(cx)?;
    Some(branch_operations::BranchContext::new(
        workspace.weak_handle(),
        repository,
    ))
}

fn open_file_diff(
    entry: GitStatusEntry,
    repository: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) {
    window.defer(cx, move |window, cx| {
        SoloDiffView::open_or_focus(entry, repository, workspace.clone(), window, cx)
            .detach_and_notify_err(workspace, window, cx);
    });
}

fn file_diff_entry(
    workspace: &Workspace,
    cx: &App,
) -> Option<(GitStatusEntry, Entity<Repository>)> {
    let project_path = workspace.active_item(cx)?.project_path(cx)?;

    workspace
        .project()
        .read(cx)
        .repositories(cx)
        .values()
        .find_map(|repository| {
            let repo_path = repository
                .read(cx)
                .project_path_to_repo_path(&project_path, cx)?;
            let status_entry = repository.read(cx).status_for_path(&repo_path)?;
            Some((
                GitStatusEntry {
                    repo_path,
                    status: status_entry.status,
                    staging: status_entry.status.staging(),
                },
                repository.clone(),
            ))
        })
}

fn open_modified_files(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
        return;
    };
    let modified_paths: Vec<_> = panel.update(cx, |panel, cx| {
        let Some(repo) = panel.active_repository.as_ref() else {
            return Vec::new();
        };
        let repo = repo.read(cx);
        repo.cached_status()
            .filter_map(|entry| {
                if entry.status.is_modified() {
                    repo.repo_path_to_project_path(&entry.repo_path, cx)
                } else {
                    None
                }
            })
            .collect()
    });
    for path in modified_paths {
        workspace.open_path(path, None, true, window, cx).detach();
    }
}

pub fn git_status_icon(status: FileStatus) -> impl IntoElement {
    GitStatusIcon::new(status)
}

fn rename_current_branch(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(panel) = workspace.panel::<git_panel::GitPanel>(cx) else {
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

fn copy_branch_name(workspace: &mut Workspace, cx: &mut Context<Workspace>) {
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

enum RefLookup {
    Idle,
    Found(CommitDetails),
    NotFound,
}

struct RefPickerModal {
    input: Entity<InputField>,
    repo: Entity<Repository>,
    // The workspace's modal layer owns this modal, so a strong handle would keep the closed
    // window's workspace and project alive.
    workspace: WeakEntity<Workspace>,
    lookup: RefLookup,
    lookup_task: Option<Task<()>>,
}

impl RefPickerModal {
    fn new(
        repo: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputField::new(window, cx, "Enter git ref..."));
        notify_on_input(cx, &input, window, |this, window, cx| {
            this.lookup(window, cx)
        });
        Self {
            input,
            repo,
            workspace,
            lookup: RefLookup::Idle,
            lookup_task: None,
        }
    }

    fn lookup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let git_ref = self.input.read(cx).text(cx);
        let git_ref = git_ref.trim().to_string();

        if git_ref.is_empty() {
            self.lookup = RefLookup::Idle;
            cx.notify();
            return;
        }

        let repo = self.repo.clone();
        self.lookup_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;

            let result = repo.update(cx, |repo, _| repo.show(git_ref.clone())).await;

            this.update(cx, |this, cx| {
                this.lookup = match result {
                    Ok(Ok(details)) => RefLookup::Found(details),
                    Ok(Err(_)) | Err(_) => RefLookup::NotFound,
                };
                cx.notify();
            })
            .ok();
        }));
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let git_ref = self.input.read(cx).text(cx);
        let git_ref = git_ref.trim();

        if git_ref.is_empty() {
            cx.emit(DismissEvent);
            return;
        }

        let git_ref_string = git_ref.to_string();

        let repo = self.repo.clone();
        let workspace = self.workspace.clone();

        window
            .spawn(cx, async move |cx| -> anyhow::Result<()> {
                let show_future = repo.update(cx, |repo, _| repo.show(git_ref_string.clone()));
                let show_result = show_future.await;

                match show_result {
                    Ok(Ok(details)) => {
                        workspace.update_in(cx, |workspace, window, cx| {
                            CommitView::open(
                                details.sha.to_string(),
                                repo.downgrade(),
                                workspace.weak_handle(),
                                None,
                                None,
                                window,
                                cx,
                            );
                        })?;
                    }
                    Ok(Err(_)) | Err(_) => {
                        workspace.update(cx, |workspace, cx| {
                            let error = anyhow::anyhow!("View commit failed");
                            Self::show_git_error_toast(&git_ref_string, error, workspace, cx);
                        })?;
                    }
                }

                Ok(())
            })
            .detach();
        cx.emit(DismissEvent);
    }

    fn show_git_error_toast(
        _git_ref: &str,
        error: anyhow::Error,
        workspace: &mut Workspace,
        cx: &mut Context<Workspace>,
    ) {
        let toast = Toast::new(NotificationId::unique::<()>(), error.to_string());
        workspace.show_toast(toast, cx);
    }
}

impl EventEmitter<DismissEvent> for RefPickerModal {}
impl ModalView for RefPickerModal {}
impl Focusable for RefPickerModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for RefPickerModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let commit_preview = match &self.lookup {
            RefLookup::Found(details) => {
                let commit_time = OffsetDateTime::from_unix_timestamp(details.commit_timestamp)
                    .unwrap_or_else(|_| OffsetDateTime::now_utc());
                let local_offset =
                    time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
                let formatted_time = time_format::format_localized_timestamp(
                    commit_time,
                    OffsetDateTime::now_utc(),
                    local_offset,
                    time_format::TimestampFormat::Relative,
                );
                let subject = details.message.lines().next().unwrap_or("").to_string();
                let author_and_subject = format!("{}  ·  {}", details.author_name, subject);
                Some(
                    h_flex()
                        .w_full()
                        .h(px(20.))
                        .px(px(8.))
                        .gap(px(8.))
                        .overflow_x_hidden()
                        .child(
                            Icon::new(IconName::GitCommit)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Label::new(author_and_subject)
                                    .size(LabelSize::Small)
                                    .truncate()
                                    .color(Color::Muted),
                            ),
                        )
                        .child(
                            Label::new(formatted_time)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        ),
                )
            }
            RefLookup::Idle | RefLookup::NotFound => None,
        };
        let not_found = matches!(self.lookup, RefLookup::NotFound);
        let body = v_flex()
            .w_full()
            .px(ui::DIALOG_METRICS.padding_x)
            .gap(px(8.))
            .child(self.input.clone())
            .when_some(commit_preview, |this, row| this.child(row))
            .when(not_found, |this| {
                this.child(
                    Label::new("No commit found")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
            });
        let can_view = matches!(self.lookup, RefLookup::Found(_));

        v_flex()
            .key_context("RefPickerModal")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                Modal::new("ref-picker-modal", None)
                    .header(ModalHeader::new().headline("View Commit"))
                    .show_dismiss(true)
                    .child(body)
                    .footer(dialog_footer(
                        "ref-picker",
                        "View",
                        !can_view,
                        cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                        cx.listener(|this, _, window, cx| this.confirm(&Confirm, window, cx)),
                    )),
            )
    }
}

fn show_ref_picker(
    workspace: &mut Workspace,
    _: &git::ViewCommit,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(repo) = workspace.project().read(cx).active_repository(cx) else {
        return;
    };

    let workspace_handle = cx.weak_entity();
    workspace.toggle_modal(window, cx, |window, cx| {
        RefPickerModal::new(repo, workspace_handle, window, cx)
    });
}

fn render_remote_button(
    id: impl Into<SharedString>,
    branch: &Branch,
    keybinding_target: Option<FocusHandle>,
    show_fetch_button: bool,
    in_progress_operation: Option<RemoteOperationKind>,
    menu_handle: PopoverMenuHandle<ContextMenu>,
    cx: &App,
) -> Option<impl IntoElement> {
    let id = id.into();
    let upstream = branch.upstream.as_ref();
    match upstream {
        Some(Upstream {
            tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus { ahead, behind }),
            ..
        }) => match (*ahead, *behind) {
            (0, 0) if show_fetch_button => Some(remote_button::render_fetch_button(
                keybinding_target,
                id,
                in_progress_operation,
                menu_handle,
                cx,
            )),
            (0, 0) => None,
            (ahead, 0) => Some(remote_button::render_push_button(
                keybinding_target,
                id,
                ahead,
                in_progress_operation,
                menu_handle,
                cx,
            )),
            (ahead, behind) => Some(remote_button::render_pull_button(
                keybinding_target,
                id,
                ahead,
                behind,
                in_progress_operation,
                menu_handle,
                cx,
            )),
        },
        Some(Upstream {
            tracking: UpstreamTracking::Gone,
            ..
        }) => Some(remote_button::render_republish_button(
            keybinding_target,
            id,
            in_progress_operation,
            menu_handle,
            cx,
        )),
        None => Some(remote_button::render_publish_button(
            keybinding_target,
            id,
            in_progress_operation,
            menu_handle,
            cx,
        )),
    }
}

mod remote_button {
    use crate::git_panel::RemoteOperationKind;
    use gpui::{Action, Anchor, AnyView, ClickEvent, FocusHandle};
    use ui::{
        ButtonLike, ContextMenu, PopoverMenu, PopoverMenuHandle, Spinner, SplitButton, Tooltip,
        prelude::*, strong_text,
    };

    pub fn render_fetch_button(
        keybinding_target: Option<FocusHandle>,
        id: SharedString,
        in_progress_operation: Option<RemoteOperationKind>,
        menu_handle: PopoverMenuHandle<ContextMenu>,
        cx: &App,
    ) -> SplitButton {
        split_button(
            id,
            "Fetch",
            0,
            0,
            Some(IconName::ArrowCircle),
            keybinding_target.clone(),
            in_progress_operation,
            menu_handle,
            move |_, window, cx| window.dispatch_action(Box::new(git::Fetch), cx),
            move |_window, cx| {
                git_action_tooltip(
                    "Fetch updates from remote",
                    &git::Fetch,
                    "git fetch",
                    keybinding_target.clone(),
                    cx,
                )
            },
            cx,
        )
    }

    pub fn render_push_button(
        keybinding_target: Option<FocusHandle>,
        id: SharedString,
        ahead: u32,
        in_progress_operation: Option<RemoteOperationKind>,
        menu_handle: PopoverMenuHandle<ContextMenu>,
        cx: &App,
    ) -> SplitButton {
        split_button(
            id,
            "Push",
            ahead as usize,
            0,
            None,
            keybinding_target.clone(),
            in_progress_operation,
            menu_handle,
            move |_, window, cx| window.dispatch_action(Box::new(git::Push), cx),
            move |_window, cx| {
                git_action_tooltip(
                    "Push committed changes to remote",
                    &git::Push,
                    "git push",
                    keybinding_target.clone(),
                    cx,
                )
            },
            cx,
        )
    }

    pub fn render_pull_button(
        keybinding_target: Option<FocusHandle>,
        id: SharedString,
        ahead: u32,
        behind: u32,
        in_progress_operation: Option<RemoteOperationKind>,
        menu_handle: PopoverMenuHandle<ContextMenu>,
        cx: &App,
    ) -> SplitButton {
        split_button(
            id,
            "Pull",
            ahead as usize,
            behind as usize,
            None,
            keybinding_target.clone(),
            in_progress_operation,
            menu_handle,
            move |_, window, cx| window.dispatch_action(Box::new(git::Pull), cx),
            move |_window, cx| {
                git_action_tooltip(
                    "Pull",
                    &git::Pull,
                    "git pull",
                    keybinding_target.clone(),
                    cx,
                )
            },
            cx,
        )
    }

    pub fn render_publish_button(
        keybinding_target: Option<FocusHandle>,
        id: SharedString,
        in_progress_operation: Option<RemoteOperationKind>,
        menu_handle: PopoverMenuHandle<ContextMenu>,
        cx: &App,
    ) -> SplitButton {
        split_button(
            id,
            "Publish",
            0,
            0,
            Some(IconName::ExpandUp),
            keybinding_target.clone(),
            in_progress_operation,
            menu_handle,
            move |_, window, cx| window.dispatch_action(Box::new(git::Push), cx),
            move |_window, cx| {
                git_action_tooltip(
                    "Publish branch to remote",
                    &git::Push,
                    "git push --set-upstream",
                    keybinding_target.clone(),
                    cx,
                )
            },
            cx,
        )
    }

    pub fn render_republish_button(
        keybinding_target: Option<FocusHandle>,
        id: SharedString,
        in_progress_operation: Option<RemoteOperationKind>,
        menu_handle: PopoverMenuHandle<ContextMenu>,
        cx: &App,
    ) -> SplitButton {
        split_button(
            id,
            "Republish",
            0,
            0,
            Some(IconName::ExpandUp),
            keybinding_target.clone(),
            in_progress_operation,
            menu_handle,
            move |_, window, cx| window.dispatch_action(Box::new(git::Push), cx),
            move |_window, cx| {
                git_action_tooltip(
                    "Re-publish branch to remote",
                    &git::Push,
                    "git push --set-upstream",
                    keybinding_target.clone(),
                    cx,
                )
            },
            cx,
        )
    }

    fn in_progress_tooltip(operation: RemoteOperationKind) -> &'static str {
        match operation {
            RemoteOperationKind::Fetch => "Fetch in Progress…",
            RemoteOperationKind::Pull => "Pull in Progress…",
            RemoteOperationKind::Push => "Push in Progress…",
        }
    }

    fn git_action_tooltip(
        label: impl Into<SharedString>,
        action: &dyn Action,
        command: impl Into<SharedString>,
        focus_handle: Option<FocusHandle>,
        cx: &mut App,
    ) -> AnyView {
        let label = label.into();
        let command = command.into();

        if let Some(handle) = focus_handle {
            Tooltip::with_meta_in(label, Some(action), command, &handle, cx)
        } else {
            Tooltip::with_meta(label, Some(action), command, cx)
        }
    }

    fn render_git_action_menu(
        id: impl Into<ElementId>,
        keybinding_target: Option<FocusHandle>,
        menu_handle: PopoverMenuHandle<ContextMenu>,
    ) -> impl IntoElement {
        PopoverMenu::new(id.into())
            .trigger(crate::render_split_button_chevron_trigger(
                "split-button-right",
            ))
            .with_handle(menu_handle)
            .menu(move |window, cx| {
                Some(ContextMenu::build(window, cx, |context_menu, _, _| {
                    context_menu
                        .when_some(keybinding_target.clone(), |el, keybinding_target| {
                            el.context(keybinding_target)
                        })
                        .action("Fetch", git::Fetch.boxed_clone())
                        .action("Fetch From", git::FetchFrom.boxed_clone())
                        .action("Pull", git::Pull.boxed_clone())
                        .action("Pull (Rebase)", git::PullRebase.boxed_clone())
                        .separator()
                        .action("Push", git::Push.boxed_clone())
                        .action("Push To", git::PushTo.boxed_clone())
                        .action("Force Push", git::ForcePush.boxed_clone())
                }))
            })
            .anchor(Anchor::TopRight)
    }

    #[allow(clippy::too_many_arguments)]
    fn split_button(
        id: SharedString,
        left_label: impl Into<SharedString>,
        ahead_count: usize,
        behind_count: usize,
        left_icon: Option<IconName>,
        keybinding_target: Option<FocusHandle>,
        in_progress_operation: Option<RemoteOperationKind>,
        menu_handle: PopoverMenuHandle<ContextMenu>,
        left_on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
        cx: &App,
    ) -> SplitButton {
        let left_label: SharedString = left_label.into();
        let label_selector = left_label.clone();
        let should_render_counts = left_icon.is_none() && (ahead_count > 0 || behind_count > 0);
        let is_in_progress = in_progress_operation.is_some();
        let spinner_id = ElementId::Name(format!("remote-button-spinner-{left_label}").into());

        let count = |icon: IconName, count: usize| {
            h_flex()
                .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
                .child(
                    Label::new(count.to_string())
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
        };

        let icon = left_icon.map(|icon| {
            h_flex()
                .w(px(16.))
                .h(px(16.))
                .flex_none()
                .justify_center()
                .child(if is_in_progress {
                    Spinner::new(spinner_id)
                        .size(IconSize::Small)
                        .color(Color::Disabled)
                        .into_any_element()
                } else {
                    Icon::new(icon)
                        .size(IconSize::Small)
                        .color(Color::Muted)
                        .into_any_element()
                })
        });

        let left = ButtonLike::new_rounded_left(format!("split-button-left-{}", id))
            .size(ButtonSize::Default)
            .disabled(is_in_progress)
            .child(
                h_flex()
                    .gap(px(4.))
                    .when_some(icon, |this, icon| this.child(icon))
                    .when(should_render_counts, |this| {
                        this.when(behind_count > 0, |this| {
                            this.child(count(IconName::ArrowDown, behind_count))
                        })
                        .when(ahead_count > 0, |this| {
                            this.child(count(IconName::ArrowUp, ahead_count))
                        })
                    })
                    .child(
                        div()
                            .debug_selector(move || format!("remote-button-{label_selector}"))
                            .child(
                                Label::new(left_label)
                                    .color(Color::Custom(strong_text(cx)))
                                    .when(is_in_progress, |this| this.color(Color::Disabled)),
                            ),
                    ),
            )
            .on_click(left_on_click)
            .tooltip(move |window, cx| {
                if let Some(operation) = in_progress_operation {
                    Tooltip::simple(in_progress_tooltip(operation), cx)
                } else {
                    tooltip(window, cx)
                }
            });

        let right = render_git_action_menu(
            format!("split-button-right-{}", id),
            keybinding_target,
            menu_handle,
        )
        .into_any_element();

        SplitButton::new(left, right)
    }
}

pub(crate) fn render_split_button_chevron_trigger(id: impl Into<ElementId>) -> ButtonLike {
    ButtonLike::new_rounded_right(id)
        .size(ButtonSize::Default)
        .width(DefiniteLength::from(px(22.)))
        .height(DefiniteLength::from(px(22.)))
        .child(Icon::new(IconName::ChevronDown).color(Color::Muted))
}

/// A visual representation of a file's Git status.
#[derive(IntoElement, RegisterComponent)]
pub struct GitStatusIcon {
    status: FileStatus,
}

impl GitStatusIcon {
    pub fn new(status: FileStatus) -> Self {
        Self { status }
    }
}

impl RenderOnce for GitStatusIcon {
    fn render(self, _window: &mut ui::Window, cx: &mut App) -> impl IntoElement {
        let status = self.status;

        let (icon_name, color) = if status.is_conflicted() {
            (
                IconName::Warning,
                cx.theme().colors().version_control_conflict,
            )
        } else if status.is_deleted() {
            (
                IconName::SquareMinus,
                cx.theme().colors().version_control_deleted,
            )
        } else if status.is_modified() {
            (
                IconName::SquareDot,
                cx.theme().colors().version_control_modified,
            )
        } else {
            (
                IconName::SquarePlus,
                cx.theme().colors().version_control_added,
            )
        };

        Icon::new(icon_name).color(Color::Custom(color))
    }
}

// View this component preview using `workspace: open component-preview`
impl Component for GitStatusIcon {
    fn scope() -> ComponentScope {
        ComponentScope::VersionControl
    }

    fn description() -> &'static str {
        "An icon that visually represents the git status of a file, \
        using a distinct glyph and color for modified, added, deleted, and conflicted states."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        fn tracked_file_status(code: StatusCode) -> FileStatus {
            FileStatus::Tracked(git::status::TrackedStatus {
                index_status: code,
                worktree_status: code,
            })
        }

        let modified = tracked_file_status(StatusCode::Modified);
        let added = tracked_file_status(StatusCode::Added);
        let deleted = tracked_file_status(StatusCode::Deleted);
        let conflict = UnmergedStatus {
            first_head: UnmergedStatusCode::Updated,
            second_head: UnmergedStatusCode::Updated,
        }
        .into();

        v_flex()
            .gap(px(24.))
            .children(vec![example_group(vec![
                single_example("Modified", GitStatusIcon::new(modified).into_any_element()),
                single_example("Added", GitStatusIcon::new(added).into_any_element()),
                single_example("Deleted", GitStatusIcon::new(deleted).into_any_element()),
                single_example(
                    "Conflicted",
                    GitStatusIcon::new(conflict).into_any_element(),
                ),
            ])])
            .into_any_element()
    }
}

struct GitCloneModal {
    panel: Entity<GitPanel>,
    input: Entity<InputField>,
}

impl GitCloneModal {
    pub fn show(panel: Entity<GitPanel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputField::new(window, cx, "Enter repository URL…"));
        notify_on_input(cx, &input, window, |this, _window, cx| {
            this.refresh_address_error(cx)
        });
        let focus_handle = input.read(cx).focus_handle(cx);
        window.focus(&focus_handle, cx);
        Self { panel, input }
    }

    fn address_problem(&self, cx: &App) -> Option<&'static str> {
        clone::clone_address_problem(&self.input.read(cx).text(cx))
    }

    fn refresh_address_error(&mut self, cx: &mut Context<Self>) {
        let problem = self.address_problem(cx);
        self.input
            .update(cx, |input, cx| input.set_error(problem, cx));
        cx.notify();
    }

    fn can_clone(&self, cx: &App) -> bool {
        !self.input.read(cx).is_empty(cx) && self.address_problem(cx).is_none()
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_clone(cx) {
            return;
        }
        let repo = self.input.read(cx).text(cx);
        self.panel
            .update(cx, |panel, cx| panel.git_clone(repo, window, cx));
        cx.emit(DismissEvent);
    }
}

impl Focusable for GitCloneModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for GitCloneModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clone_disabled = !self.can_clone(cx);
        let help = h_flex()
            .flex_none()
            .mt(px(4.))
            .gap(px(8.))
            .child(
                Label::new("Clone a repository from GitHub or other sources.")
                    .size(LabelSize::Small)
                    .color(Color::Placeholder),
            )
            .child(
                ButtonLink::new("Learn More", "https://github.com/git-guides/git-clone")
                    .label_size(LabelSize::Small),
            );
        v_flex()
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| this.confirm(window, cx)))
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                Modal::new("git-clone-modal", None)
                    .header(ModalHeader::new().headline("Git Clone"))
                    .show_dismiss(true)
                    .section(Section::new().child(self.input.clone()).child(help))
                    .footer(dialog_footer(
                        "git-clone",
                        "Clone",
                        clone_disabled,
                        cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                        cx.listener(|this, _, window, cx| this.confirm(window, cx)),
                    )),
            )
    }
}

impl EventEmitter<DismissEvent> for GitCloneModal {}

impl ModalView for GitCloneModal {}

#[cfg(test)]
mod view_commit_tests {
    use super::*;

    use gpui::{TestAppContext, VisualTestContext, WindowHandle};
    use language::language_settings::AllLanguageSettings;
    use project::project_settings::ProjectSettings;
    use project::{FakeFs, Project, WorktreeSettings};
    use serde_json::json;
    use settings::{Settings as _, SettingsStore};
    use std::path::Path;
    use std::sync::Arc;
    use theme::LoadThemes;
    use util::path;
    use workspace::WorkspaceSettings;

    #[test]
    fn cloned_directory_name_matches_git() {
        for url in [
            "https://example.com/owner/project.git",
            "https://example.com/owner/project.git/",
            "git@example.com:project.git",
            "/srv/repositories/project/.git",
        ] {
            assert_eq!(clone::repository_directory_name(url), "project", "{url}");
        }
    }

    fn init_test(cx: &mut TestAppContext) {
        zlog::init_test();
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(LoadThemes::JustBase, cx);
            AllLanguageSettings::register(cx);
            editor::init(cx);
            ProjectSettings::register(cx);
            WorktreeSettings::register(cx);
            WorkspaceSettings::register(cx);
        });
    }

    async fn setup_git_repo(cx: &mut TestAppContext) -> Arc<FakeFs> {
        let fs = FakeFs::new(cx.background_executor.clone());
        fs.insert_tree(
            "/root",
            json!({
                "project": {
                    ".git": {},
                    "src": {
                        "main.rs": "fn main() {}"
                    }
                }
            }),
        )
        .await;
        fs
    }

    async fn create_test_workspace(
        fs: Arc<FakeFs>,
        cx: &mut TestAppContext,
    ) -> (Entity<Project>, WindowHandle<Workspace>) {
        let project = Project::test(fs.clone(), [Path::new(path!("/root/project"))], cx).await;
        let workspace =
            cx.add_window(|window, cx| Workspace::test_new(project.clone(), window, cx));
        cx.read(|cx| {
            project
                .read(cx)
                .worktrees(cx)
                .next()
                .unwrap()
                .read(cx)
                .as_local()
                .unwrap()
                .scan_complete()
        })
        .await;
        (project, workspace)
    }

    #[gpui::test]
    async fn test_show_ref_picker_with_repository(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = setup_git_repo(cx).await;

        fs.set_status_for_repo(
            Path::new("/root/project/.git"),
            &[("src/main.rs", git::status::StatusCode::Modified.worktree())],
        );

        let (_project, workspace) = create_test_workspace(fs, cx).await;
        let cx = &mut VisualTestContext::from_window(*workspace, cx);

        let initial_modal_state = workspace
            .read_with(cx, |workspace, cx| {
                workspace.active_modal::<RefPickerModal>(cx).is_some()
            })
            .unwrap_or(false);

        #[expect(
            clippy::let_underscore_must_use,
            reason = "The error has to be handled"
        )]
        let _ = workspace.update(cx, |workspace, window, cx| {
            show_ref_picker(workspace, &git::ViewCommit, window, cx);
        });

        let final_modal_state = workspace
            .read_with(cx, |workspace, cx| {
                workspace.active_modal::<RefPickerModal>(cx).is_some()
            })
            .unwrap_or(false);

        assert!(!initial_modal_state);
        assert!(final_modal_state);
    }

    #[gpui::test]
    async fn test_closing_window_with_ref_picker_releases_project(cx: &mut TestAppContext) {
        init_test(cx);
        let fs = setup_git_repo(cx).await;
        fs.set_status_for_repo(
            Path::new("/root/project/.git"),
            &[("src/main.rs", git::status::StatusCode::Modified.worktree())],
        );
        let (project, workspace) = create_test_workspace(fs, cx).await;
        let cx = &mut VisualTestContext::from_window(*workspace, cx);
        let weak_project = project.downgrade();
        drop(project);

        workspace
            .update(cx, |workspace, window, cx| {
                show_ref_picker(workspace, &git::ViewCommit, window, cx);
                assert!(workspace.active_modal::<RefPickerModal>(cx).is_some());
                window.remove_window();
            })
            .expect("the window is open");
        cx.run_until_parked();

        assert!(weak_project.upgrade().is_none());
    }
}

#[cfg(test)]
#[path = "clone_address_tests.rs"]
mod clone_address_tests;
