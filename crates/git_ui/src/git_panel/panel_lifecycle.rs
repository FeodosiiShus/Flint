use super::*;
use crate::git_panel::CommitTextSuggester;

/// The panel's lifecycle: following the active repository, reopening its
/// commit buffer, restoring drafts, and serializing the panel. These run as
/// the panel's own work; the staged-state and commit flows live elsewhere.
pub(crate) fn serialization_key(workspace: &Workspace) -> Option<String> {
    workspace
        .database_id()
        .map(|id| i64::from(id).to_string())
        .or(workspace.session_id())
        .map(|id| format!("{}-{:?}", GIT_PANEL_KEY, id))
}

pub(crate) fn serialize(panel: &mut GitPanel, cx: &mut Context<GitPanel>) {
    let signoff_enabled = panel.commit_toggles.signoff_enabled();
    let commit_messages = panel.commit_message.serialized_commit_messages(panel, cx);
    let kvp = KeyValueStore::global(cx);

    let serialization_task = cx.spawn(async move |git_panel, cx| {
        cx.background_executor()
            .timer(SERIALIZATION_THROTTLE_TIME)
            .await;
        let Some(serialization_key) = git_panel
            .update(cx, |git_panel, cx| {
                git_panel
                    .workspace
                    .read_with(cx, |workspace, _| {
                        panel_lifecycle::serialization_key(workspace)
                    })
                    .ok()
                    .flatten()
            })
            .ok()
            .flatten()
        else {
            return;
        };
        cx.background_spawn(
            async move {
                kvp.write_kvp(
                    serialization_key,
                    serde_json::to_string(&SerializedGitPanel {
                        signoff_enabled,
                        commit_messages,
                    })?,
                )
                .await?;
                anyhow::Ok(())
            }
            .log_err(),
        )
        .await;
    });
    panel.pending.set_serialization_task(serialization_task);
}

pub(crate) fn schedule_update(
    panel: &mut GitPanel,
    window: &mut Window,
    cx: &mut Context<GitPanel>,
) {
    let new_active_repository = panel.project.read(cx).active_repository(cx);
    let active_repository_changed = panel.active_repository.as_ref().map(Entity::entity_id)
        != new_active_repository.as_ref().map(Entity::entity_id);
    if active_repository_changed {
        if panel.commit_toggles.set_skip_hooks_enabled(false) {
            cx.notify();
        }
        if panel.commit_toggles.amend_pending() {
            // Leaving a repository with a pending amend: undo it so the amend
            // state doesn't carry over to the newly active repository. The
            // commit editor still holds the previous repository's buffer here
            // (`reopen_commit_buffer` swaps it asynchronously below), so this
            // restores the pre-amend draft into that repository's buffer.
            AmendAndToggles::set_amend_pending(panel, false, cx);
        }
    }
    panel.active_repository = new_active_repository;
    panel_lifecycle::reopen_commit_buffer(panel, window, cx);
    let update_task = cx.spawn(async move |git_panel, cx| {
        cx.background_executor().timer(UPDATE_DEBOUNCE).await;
        git_panel
            .update(cx, |git_panel, cx| {
                PanelCommands::update_status_entries(git_panel, cx)
            })
            .ok();
    });
    panel.changes.set_update_task(update_task);
}

pub(crate) fn reopen_commit_buffer(
    panel: &mut GitPanel,
    window: &mut Window,
    cx: &mut Context<GitPanel>,
) {
    let Some(active_repo) = panel.active_repository.clone() else {
        panel.commit_message.set_reopen_task(Task::ready(()));
        panel.pending.set_pending_commit_modal(None);
        return;
    };
    let active_repository_abs_path = active_repo
        .read(cx)
        .work_directory_abs_path
        .to_string_lossy()
        .into_owned();
    let load_buffer = active_repo.update(cx, |active_repo, cx| {
        let project = panel.project.read(cx);
        active_repo.open_commit_buffer(
            Some(project.languages().clone()),
            project.buffer_store().clone(),
            cx,
        )
    });
    let load_template = CommitTextSuggester.load_commit_template(panel, cx);
    panel.commit_message.show_loading_commit_buffer(
        &panel.project.clone(),
        &active_repo,
        window,
        cx,
    );

    let reopen_task = cx.spawn_in(window, async move |git_panel, cx| {
        let result = async {
            // Set up the buffer before awaiting the commit template as the
            // request may never resolve (for example, a collab host that
            // doesn't know about `LoadCommitTemplate`) and must not block the
            // commit editor from attaching to the shared buffer.
            let buffer = load_buffer.await?;
            git_panel.update_in(cx, |git_panel, window, cx| {
                panel_lifecycle::attach_loaded_buffer(
                    git_panel,
                    LoadedBuffer {
                        buffer: &buffer,
                        active_repo: &active_repo,
                        active_repository_abs_path: &active_repository_abs_path,
                    },
                    window,
                    cx,
                );
            })?;

            git_panel.update_in(cx, |git_panel, window, cx| {
                panel_lifecycle::open_pending_commit_modal(git_panel, &active_repo, window, cx);
            })?;

            let commit_template = load_template.await?;
            git_panel.update(cx, |git_panel, cx| {
                panel_lifecycle::apply_commit_template(git_panel, commit_template, &buffer, cx);
            })?;

            anyhow::Ok(())
        }
        .await;

        if let Err(error) = result {
            report_reopen_failure(
                &git_panel,
                ReopenFailure {
                    active_repo: &active_repo,
                    active_repository_abs_path: &active_repository_abs_path,
                    error,
                },
                cx,
            );
        }
    });
    panel.commit_message.set_reopen_task(reopen_task);
}

pub(crate) struct LoadedBuffer<'a> {
    pub buffer: &'a Entity<Buffer>,
    pub active_repo: &'a Entity<Repository>,
    pub active_repository_abs_path: &'a str,
}

pub(crate) fn attach_loaded_buffer(
    panel: &mut GitPanel,
    loaded: LoadedBuffer<'_>,
    window: &mut Window,
    cx: &mut Context<GitPanel>,
) {
    let buffer = loaded.buffer;
    let active_repo = loaded.active_repo;
    let active_repository_abs_path = loaded.active_repository_abs_path;
    // What was typed while the buffer loaded, and the text it started with.
    let typed_while_loading = panel
        .commit_message
        .loading_buffers()
        .take(active_repo.entity_id())
        .filter(|loading| loading.read(cx).has_edits_since(&Default::default()))
        .map(|loading| {
            let loading = loading.read(cx);
            (loading.text(), loading.base_text().to_string())
        })
        .filter(|(typed, _)| !typed.trim().is_empty());

    if panel
        .commit_message
        .editor()
        .read(cx)
        .buffer()
        .read(cx)
        .as_singleton()
        .as_ref()
        != Some(buffer)
    {
        let project = panel.project.clone();
        panel.commit_message.replace_editor(
            cx.new(|cx| commit_message_editor(buffer.clone(), project, window, cx)),
            buffer.clone(),
        );
    }

    // Create subscription such that, any edit on the commit editor's buffer will be
    // serialized and saved to the database in order to be able to restore it in case
    // there's a disconnect.
    panel
        .commit_message
        .set_buffer_subscription(Some(panel_lifecycle::serialize_on_edit(buffer, cx)));

    // Check whether there's a pending commit message for this repository and, if
    // that's the case, update the buffer's text.
    if let Some(restored_commit_message) = panel
        .commit_message
        .take_restore(active_repository_abs_path)
    {
        panel.commit_toggles.restore_amend(
            restored_commit_message.amend_pending,
            restored_commit_message.original_message,
        );
        if let Some(message) = restored_commit_message.message
            && buffer.read(cx).text().trim().is_empty()
        {
            buffer.update(cx, |buffer, cx| buffer.set_text(message, cx));
        }
    }

    if let Some((typed, started_with)) = typed_while_loading {
        buffer.update(cx, |buffer, cx| {
            let message = merge_draft(typed, buffer.text(), &started_with);
            buffer.set_text(message, cx);
        });
    }
    CommitTextSuggester.refresh_commit_message_language(panel, cx);
    cx.notify();
}

pub(crate) fn open_pending_commit_modal(
    panel: &mut GitPanel,
    active_repo: &Entity<Repository>,
    window: &mut Window,
    cx: &mut Context<GitPanel>,
) {
    if let Some((repository, force_mode)) = panel.pending.take_pending_commit_modal()
        && repository == *active_repo
    {
        panel_lifecycle::open_commit_modal(panel, force_mode, window, cx);
    }
}

pub(crate) fn apply_commit_template(
    panel: &mut GitPanel,
    commit_template: Option<GitCommitTemplate>,
    buffer: &Entity<Buffer>,
    cx: &mut Context<GitPanel>,
) {
    panel.commit_message.set_template(commit_template);
    // Only apply the template if it's non-empty and the buffer has no content, so we
    // never override a commit message that was already in progress.
    if let Some(commit_template) = panel.commit_message.template()
        && !commit_template.template.is_empty()
        && buffer.read(cx).text().trim().is_empty()
    {
        buffer.update(cx, |buffer, cx| {
            buffer.set_text(commit_template.template.clone(), cx);
        });
    }
    CommitTextSuggester.refresh_commit_message_language(panel, cx);
}

pub(crate) fn open_commit_modal(
    panel: &GitPanel,
    force_mode: ForceMode,
    window: &Window,
    cx: &mut Context<GitPanel>,
) {
    let workspace = panel.workspace.clone();
    // Opening the modal updates the workspace and this panel, which may both be in use here.
    window.defer(cx, move |window, cx| {
        workspace
            .update(cx, |workspace, cx| {
                CommitModal::toggle(workspace, Some(force_mode), window, cx)
            })
            .log_err();
    });
}

pub(crate) fn open_commit_modal_for_repository(
    panel: &mut GitPanel,
    repository: Entity<Repository>,
    force_mode: ForceMode,
    window: &mut Window,
    cx: &mut Context<GitPanel>,
) {
    panel.pending.set_pending_commit_modal(None);
    if panel.active_repository.as_ref() == Some(&repository)
        && panel.project.read(cx).active_repository(cx).as_ref() == Some(&repository)
        && repository.read(cx).commit_message_buffer() == Some(panel.commit_message.buffer())
    {
        panel_lifecycle::open_commit_modal(panel, force_mode, window, cx);
        return;
    }

    repository.update(cx, |repository, cx| repository.set_as_active_repository(cx));
    if panel.project.read(cx).active_repository(cx).as_ref() != Some(&repository) {
        panel_show_error_toast(
            panel,
            "commit",
            anyhow::anyhow!("This repository is no longer open in the project"),
            cx,
        );
        return;
    }
    // The `ActiveRepositoryChanged` event emitted above reopens the commit buffer, which then
    // opens the modal. Reopening it here as well could create two buffers for one repository.
    panel
        .pending
        .set_pending_commit_modal(Some((repository, force_mode)));
}

pub(crate) fn serialize_on_edit(
    buffer: &Entity<Buffer>,
    cx: &mut Context<GitPanel>,
) -> Subscription {
    cx.subscribe(buffer, |git_panel, _, event, cx| {
        if matches!(event, BufferEvent::Edited { .. }) {
            CommitTextSuggester.refresh_commit_message_language(git_panel, cx);
            panel_lifecycle::serialize(git_panel, cx);
        }
    })
}

pub(crate) fn show_git_job_queue(
    panel: &GitPanel,
    window: &mut Window,
    cx: &mut Context<GitPanel>,
) {
    let Some(repo) = panel.active_repository.as_ref() else {
        let workspace = panel.workspace.clone();
        cx.defer(move |cx| {
            if let Some(workspace) = workspace.upgrade() {
                workspace.update(cx, |workspace, cx| {
                    struct GitJobQueueToast;
                    workspace.show_toast(
                        workspace::Toast::new(
                            NotificationId::unique::<GitJobQueueToast>(),
                            "No active repository",
                        )
                        .autohide(),
                        cx,
                    );
                });
            }
        });
        return;
    };

    let repo_path = repo.read(cx).work_directory_abs_path.display().to_string();
    let queue_value = repo.read(cx).job_debug_queue().to_debug_value();
    let title = format!("Git Job Queue: {repo_path}");

    let json_language = panel.project.read(cx).languages().language_for_name("JSON");
    let project = panel.project.clone();
    let workspace = panel.workspace.clone();

    window
        .spawn(cx, async move |cx| {
            let json_language = json_language.await.ok();

            // Best-effort: gather runtime diagnostics off the main thread.
            // Any failure inside `gather` is logged and produces an empty
            // section; this `.await` itself cannot meaningfully fail and
            // must never prevent us from showing the queue dump.
            let diagnostics = cx
                .background_spawn(crate::git_runtime_diagnostics::gather())
                .await;

            let mut combined = queue_value;
            if let serde_json::Value::Object(ref mut map) = combined
                && let serde_json::Value::Object(diag_map) = diagnostics
                && !diag_map.is_empty()
            {
                map.insert(
                    "runtime_diagnostics".into(),
                    serde_json::Value::Object(diag_map),
                );
            }

            let text = serde_json::to_string_pretty(&combined).unwrap_or_default();

            let buffer = project
                .update(cx, |project, cx| {
                    project.create_buffer(json_language, false, cx)
                })
                .await?;

            buffer.update(cx, |buffer, cx| {
                buffer.set_text(text, cx);
                buffer.set_capability(language::Capability::ReadWrite, cx);
            });

            workspace.update_in(cx, |workspace, window, cx| {
                let buffer =
                    cx.new(|cx| MultiBuffer::singleton(buffer, cx).with_title(title.clone()));

                workspace.add_item_to_active_pane(
                    Box::new(cx.new(|cx| {
                        let mut editor =
                            Editor::for_multibuffer(buffer, Some(project.clone()), window, cx);
                        editor.set_breadcrumb_header(title);
                        editor.disable_mouse_wheel_zoom();
                        editor
                    })),
                    None,
                    true,
                    window,
                    cx,
                );
            })?;

            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
}
