use super::*;

/// Fetch, pull, push and the dialogs they need: choosing a remote, asking for
/// credentials, and showing what the remote answered. The panel owns the gate
/// that lets only one remote operation run at a time.
pub(crate) struct RemoteOperations;

pub(crate) struct RemoteRequest {
    pub repo: Entity<Repository>,
    pub always_select: bool,
    pub is_push: bool,
}

pub(crate) struct PushRepositoryRequest {
    pub repo: Entity<Repository>,
    pub force_push: bool,
    pub select_remote: bool,
}

fn pulled_remote(
    result: anyhow::Result<Option<Remote>>,
    this: &WeakEntity<GitPanel>,
    cx: &mut AsyncWindowContext,
) -> Option<Remote> {
    match result {
        Ok(Some(remote)) => Some(remote),
        Ok(None) => None,
        Err(e) => {
            log::error!("Failed to get current remote: {}", e);
            this.update(cx, |this, cx| panel_show_error_toast(this, "pull", e, cx))
                .ok();
            None
        }
    }
}

fn push_options(force_push: bool, branch: &git::repository::Branch) -> Option<PushOptions> {
    if force_push {
        return Some(PushOptions::Force);
    }
    match &branch.upstream {
        Some(Upstream {
            tracking: UpstreamTracking::Gone,
            ..
        })
        | None => Some(PushOptions::SetUpstream),
        _ => None,
    }
}

async fn push_remote(
    remote: impl Future<Output = anyhow::Result<Option<Remote>>>,
    context: &BranchContext,
    cx: &mut AsyncWindowContext,
) -> Result<Remote, ()> {
    let remote = remote.await.and_then(|remote| {
        remote
            .context("No remote available to push to. Add a remote to be able to publish changes.")
    });
    match remote {
        Ok(remote) => Ok(remote),
        Err(error) => {
            log::error!("Failed to get current remote: {}", error);
            cx.update(|_, cx| {
                if let Some(notice) = push_not_started_notice(&error) {
                    context.notify(notice, cx);
                }
            })
            .ok();
            Err(())
        }
    }
}

fn open_pull_request_page(
    remote_urls: &collections::HashMap<String, String>,
    remote_name: &str,
    source_branch: &str,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<()> {
    let remote_url = remote_urls
        .get(remote_name)
        .with_context(|| format!("Remote {remote_name} has no URL"))?;
    cx.update(|_, cx| {
        let provider_registry = GitHostingProviderRegistry::global(cx);
        let (provider, parsed_remote) = git::parse_git_remote_url(provider_registry, remote_url)
            .with_context(|| format!("Unsupported remote URL: {remote_url}"))?;
        let url = provider
            .build_create_pull_request_url(&parsed_remote, source_branch)
            .context("Unable to construct pull request URL")?;
        cx.open_url(url.as_str());
        anyhow::Ok(())
    })?
}

struct PullRequest<'a> {
    repo: &'a Entity<Repository>,
    branch: &'a git::repository::Branch,
    rebase: bool,
    remote: Remote,
}

async fn pull_remote(
    request: PullRequest<'_>,
    this: WeakEntity<GitPanel>,
    cx: &mut AsyncWindowContext,
) -> anyhow::Result<anyhow::Result<RemoteCommandOutput>> {
    let PullRequest {
        repo,
        branch,
        rebase,
        remote,
    } = request;
    let askpass = this.update_in(cx, |this, window, cx| {
        RemoteOperations.askpass_delegate(this, format!("git pull {}", remote.name), window, cx)
    })?;
    let branch_name = branch
        .upstream
        .is_none()
        .then(|| branch.name().to_owned().into());
    let pull = repo.update(cx, |repo, cx| {
        repo.pull(branch_name, remote.name.clone(), rebase, askpass, cx)
    });
    Ok(pull.await?)
}

fn fetch_action(options: &FetchOptions) -> RemoteAction {
    match options {
        FetchOptions::All | FetchOptions::Unshallow => RemoteAction::Fetch(None),
        FetchOptions::Remote(remote) | FetchOptions::RemoteBranch { remote, .. } => {
            RemoteAction::Fetch(Some(remote.clone()))
        }
    }
}

impl RemoteOperations {
    pub(crate) fn can_push_and_pull(&self, panel: &GitPanel, cx: &App) -> bool {
        !panel.project.read(cx).is_via_collab()
    }

    pub(crate) fn start_remote_operation(
        &self,
        panel: &mut GitPanel,
        kind: RemoteOperationKind,
        cx: &mut Context<GitPanel>,
    ) -> bool {
        if !panel.pending.start_remote_operation(kind) {
            return false;
        }
        cx.notify();
        true
    }

    pub(crate) fn resolve_conflicts_after_pull(
        &self,
        panel: &GitPanel,
        repository: Entity<Repository>,
        rebase: bool,
        window: &Window,
        cx: &mut Context<GitPanel>,
    ) {
        merge_tool::resolve_conflicts_after_pull(
            PanelCommands::conflict_context(panel, repository, window),
            rebase,
            cx,
        );
    }

    pub(crate) fn render_remote_button(&self, panel: &GitPanel, cx: &App) -> Option<AnyElement> {
        let branch = panel.active_repository.as_ref()?.read(cx).branch.clone();
        if !self.can_push_and_pull(panel, cx) {
            return None;
        }
        Some(
            h_flex()
                .gap(px(4.))
                .flex_shrink_0()
                .when_some(branch, |this, branch| {
                    let focus_handle = Some(panel.focus_handle(cx));
                    this.children(render_remote_button(
                        "remote-button",
                        &branch,
                        focus_handle,
                        true,
                        panel.pending.remote_operation(),
                        panel.pending.remote_menu_handle(),
                        cx,
                    ))
                })
                .into_any_element(),
        )
    }

    pub(crate) fn fetch(
        &self,
        panel: &mut GitPanel,
        is_fetch_all: bool,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        if !self.can_push_and_pull(panel, cx) {
            return;
        }

        let Some(repo) = panel.active_repository.clone() else {
            return;
        };
        if !self.start_remote_operation(panel, RemoteOperationKind::Fetch, cx) {
            return;
        }

        let askpass = self.askpass_delegate(panel, "git fetch", window, cx);
        let this = cx.weak_entity();

        let fetch_options = if is_fetch_all {
            Task::ready(Some(FetchOptions::All))
        } else {
            self.get_fetch_options(panel, window, cx)
        };

        window
            .spawn(cx, async move |cx| {
                let _clear_pending_remote_operation = cx.on_drop(&this, |this, cx| {
                    this.pending.clear_remote_operation();
                    cx.notify();
                });

                let Some(fetch_options) = fetch_options.await else {
                    return Ok(());
                };
                let fetch = repo.update(cx, |repo, cx| {
                    repo.fetch(fetch_options.clone(), askpass, cx)
                });

                let remote_message = fetch.await?;
                this.update(cx, |this, cx| {
                    let action = fetch_action(&fetch_options);
                    match remote_message {
                        Ok(remote_message) => {
                            RemoteOperations.show_remote_output(this, action, remote_message, cx)
                        }
                        Err(e) => {
                            log::error!("Error while fetching {:?}", e);
                            panel_show_error_toast(this, action.name(), e, cx)
                        }
                    }

                    anyhow::Ok(())
                })
                .ok();
                anyhow::Ok(())
            })
            .detach_and_log_err(cx);
    }

    pub(crate) fn pull(
        &self,
        panel: &mut GitPanel,
        rebase: bool,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        if !self.can_push_and_pull(panel, cx) {
            return;
        }
        let Some(repo) = panel.active_repository.clone() else {
            return;
        };
        let Some(branch) = repo.read(cx).branch.clone() else {
            return;
        };
        if !self.start_remote_operation(panel, RemoteOperationKind::Pull, cx) {
            return;
        }

        let remote = self.get_remote(
            panel,
            RemoteRequest {
                repo: repo.clone(),
                always_select: false,
                is_push: false,
            },
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let _clear_pending_remote_operation = cx.on_drop(&this, |this, cx| {
                this.pending.clear_remote_operation();
                cx.notify();
            });

            let remote = match pulled_remote(remote.await, &this, cx) {
                Some(remote) => remote,
                None => return Ok(()),
            };

            let remote_message = pull_remote(
                PullRequest {
                    repo: &repo,
                    branch: &branch,
                    rebase,
                    remote: remote.clone(),
                },
                this.clone(),
                cx,
            )
            .await?;

            let action = RemoteAction::Pull(remote);
            this.update_in(cx, |this, window, cx| {
                match remote_message {
                    Ok(remote_message) => {
                        RemoteOperations.show_remote_output(this, action, remote_message, cx)
                    }
                    Err(e) => {
                        log::error!("Error while pulling {:?}", e);
                        panel_show_error_toast(this, action.name(), e, cx)
                    }
                }
                RemoteOperations.resolve_conflicts_after_pull(this, repo, rebase, window, cx);
            })
            .ok();

            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    pub(crate) fn push(
        &self,
        panel: &mut GitPanel,
        force_push: bool,
        select_remote: bool,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        if let Some(repository) = panel.active_repository.clone() {
            if let Some(task) = self.push_repository(
                panel,
                PushRepositoryRequest {
                    repo: repository,
                    force_push,
                    select_remote,
                },
                window,
                cx,
            ) {
                task.detach_and_log_err(cx);
            }
        }
    }

    pub(crate) fn push_repository(
        &self,
        panel: &mut GitPanel,
        request: PushRepositoryRequest,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> Option<Task<anyhow::Result<()>>> {
        let PushRepositoryRequest {
            repo,
            force_push,
            select_remote,
        } = request;
        if !self.can_push_and_pull(panel, cx) {
            return None;
        }
        let Some(branch) = repo.read(cx).branch.clone() else {
            return None;
        };
        if !self.start_remote_operation(panel, RemoteOperationKind::Push, cx) {
            return None;
        }

        let options = push_options(force_push, &branch);
        let remote = self.get_remote(
            panel,
            RemoteRequest {
                repo: repo.clone(),
                always_select: select_remote,
                is_push: true,
            },
            window,
            cx,
        );
        let context = BranchContext::new(panel.workspace.clone(), repo);

        let task = cx.spawn_in(window, async move |this, cx| {
            let _clear_pending_remote_operation = cx.on_drop(&this, |this, cx| {
                this.pending.clear_remote_operation();
                cx.notify();
            });

            let remote = match push_remote(remote, &context, cx).await {
                Ok(remote) => remote,
                Err(()) => return Ok(()),
            };

            let upstream = branch.upstream.as_ref().filter(|upstream| {
                matches!(upstream.tracking, UpstreamTracking::Tracked(_))
                    && upstream.remote_name() == Some(&*remote.name)
            });
            let protected_branches = cx.update(|_, cx| protected_branch_patterns(cx))?;
            let remote_branch = push_target_branch(branch.name(), upstream, &protected_branches);
            let target = PushTarget {
                branch: branch.name().to_owned().into(),
                remote: remote.name,
                remote_branch: remote_branch.into(),
            };
            let request = PushRequest {
                pushed_commits: upstream_ahead_count(&branch, &target),
                target,
                options,
                upstream_to_set: None,
            };
            push_and_report(context, request, cx).await;

            anyhow::Ok(())
        });
        Some(task)
    }

    fn get_fetch_options(
        &self,
        panel: &GitPanel,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> Task<Option<FetchOptions>> {
        let repo = panel.active_repository.clone();
        let workspace = panel.workspace.clone();

        cx.spawn_in(window, async move |_, cx| {
            let repo = repo?;
            let remotes = repo
                .update(cx, |repo, _| repo.get_remotes(None, false))
                .await
                .ok()?
                .log_err()?;

            let mut remotes: Vec<_> = remotes.into_iter().map(FetchOptions::Remote).collect();
            if remotes.len() > 1 {
                remotes.push(FetchOptions::All);
            }
            let selection = cx
                .update(|window, cx| {
                    picker_prompt::prompt(
                        "Pick which remote to fetch",
                        remotes.iter().map(|r| r.name()).collect(),
                        workspace,
                        window,
                        cx,
                    )
                })
                .ok()?
                .await?;
            remotes.get(selection).cloned()
        })
    }

    fn get_remote(
        &self,
        panel: &mut GitPanel,
        request: RemoteRequest,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> impl Future<Output = anyhow::Result<Option<Remote>>> + use<> {
        let RemoteRequest {
            repo,
            always_select,
            is_push,
        } = request;
        let workspace = panel.workspace.clone();
        let mut cx = window.to_async(cx);

        async move {
            let current_remotes: Vec<Remote> = repo
                .update(&mut cx, |repo, _| {
                    let current_branch = if always_select {
                        None
                    } else {
                        let current_branch = repo.branch.as_ref().context("No active branch")?;
                        Some(current_branch.name().to_string())
                    };
                    anyhow::Ok(repo.get_remotes(current_branch, is_push))
                })?
                .await??;

            let current_remotes: Vec<_> = current_remotes
                .into_iter()
                .map(|remotes| remotes.name)
                .collect();
            let selection = cx
                .update(|window, cx| {
                    picker_prompt::prompt(
                        remote_picker_prompt(is_push),
                        current_remotes.clone(),
                        workspace,
                        window,
                        cx,
                    )
                })?
                .await;

            Ok(selection
                .and_then(|selection| current_remotes.get(selection).cloned())
                .map(|name| Remote { name }))
        }
    }

    pub(crate) fn askpass_delegate(
        &self,
        panel: &GitPanel,
        operation: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) -> AskPassDelegate {
        let workspace = panel.workspace.clone();
        let operation = operation.into();
        let window = window.window_handle();
        AskPassDelegate::new_with_cancellation(
            &mut cx.to_async(),
            move |prompt, tx, cancellation, cx| {
                window
                    .update(cx, |_, window, cx| {
                        workspace.update(cx, |workspace, cx| {
                            workspace.toggle_modal(window, cx, |window, cx| {
                                AskPassModal::new(
                                    operation.clone(),
                                    prompt.into(),
                                    tx,
                                    cancellation,
                                    window,
                                    cx,
                                )
                            });
                        })
                    })
                    .ok();
            },
        )
    }

    pub fn create_pull_request(
        &self,
        panel: &GitPanel,
        action: &zed_actions::git::CreatePullRequest,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        let pushed_branch = (|| {
            let repo = panel
                .active_repository
                .clone()
                .ok_or_else(|| anyhow::anyhow!("No active repository"))?;
            let requested = action.remote_name.clone().zip(action.remote_branch.clone());
            let current_branch = repo.read(cx).branch.clone();
            let (remote_name, source_branch) =
                pull_request_target(requested, current_branch.as_ref())?;
            anyhow::Ok((repo, remote_name, source_branch))
        })();

        cx.spawn_in(window, async move |panel, cx| {
            let result: anyhow::Result<()> = async {
                let (repo, remote_name, source_branch) = pushed_branch?;
                let remote_urls = repo.update(cx, |repo, _| repo.remote_urls()).await??;
                open_pull_request_page(&remote_urls, &remote_name, &source_branch, cx)
            }
            .await;

            if let Err(error) = result {
                log::error!("Error while creating pull request {error:?}");
                panel
                    .update(cx, |panel, cx| {
                        panel_show_error_toast(panel, "create pull request", error, cx)
                    })
                    .log_err();
            }
        })
        .detach();
    }

    pub(crate) fn git_clone(
        &self,
        panel: &mut GitPanel,
        repo: String,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        let workspace = panel.workspace.clone();

        crate::clone::clone_and_open(
            repo.into(),
            workspace,
            window,
            cx,
            Arc::new(|_workspace: &mut workspace::Workspace, _window, _cx| {}),
        );
    }

    pub(crate) fn git_init(
        &self,
        panel: &mut GitPanel,
        window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        let worktrees = panel
            .project
            .read(cx)
            .visible_worktrees(cx)
            .filter(|worktree| !worktree.read(cx).is_single_file())
            .collect::<Vec<_>>();

        let worktree = if let [worktree] = worktrees.as_slice() {
            Task::ready(Some(worktree.clone()))
        } else if worktrees.is_empty() {
            let result = window.prompt(
                PromptLevel::Warning,
                "Unable to initialize a git repository",
                Some("Open a directory first"),
                &["OK"],
                cx,
            );
            cx.background_executor()
                .spawn(async move {
                    result.await.ok();
                })
                .detach();
            return;
        } else {
            let worktree_directories = worktrees
                .iter()
                .map(|worktree| worktree.read(cx).abs_path())
                .map(|worktree_abs_path| {
                    if let Ok(path) = worktree_abs_path.strip_prefix(util::paths::home_dir()) {
                        Path::new("~")
                            .join(path)
                            .to_string_lossy()
                            .to_string()
                            .into()
                    } else {
                        worktree_abs_path.to_string_lossy().into_owned().into()
                    }
                })
                .collect_vec();
            let prompt = picker_prompt::prompt(
                "Where would you like to initialize this git repository?",
                worktree_directories,
                panel.workspace.clone(),
                window,
                cx,
            );

            cx.spawn(async move |_, _| match prompt.await {
                Some(ix) => worktrees.get(ix).cloned(),
                None => None,
            })
        };

        cx.spawn_in(window, async move |this, cx| {
            let worktree = match worktree.await {
                Some(worktree) => worktree,
                None => {
                    return;
                }
            };

            let Ok(result) = this.update(cx, |this, cx| {
                let fallback_branch_name = GitPanelSettings::get_global(cx)
                    .fallback_branch_name
                    .clone();
                this.project.read(cx).git_init(
                    worktree.read(cx).abs_path(),
                    fallback_branch_name,
                    cx,
                )
            }) else {
                return;
            };

            let result = result.await;

            this.update_in(cx, |this, _, cx| match result {
                Ok(()) => {}
                Err(e) => panel_show_error_toast(this, "init", e, cx),
            })
            .ok();
        })
        .detach();
    }

    fn show_remote_output(
        &self,
        panel: &mut GitPanel,
        action: RemoteAction,
        info: RemoteCommandOutput,
        cx: &mut Context<GitPanel>,
    ) {
        let Some(workspace) = panel.workspace.upgrade() else {
            return;
        };
        workspace.update(cx, |workspace, cx| {
            let SuccessMessage { message, style } = remote_output::format_output(&action, info);
            let workspace_weak = cx.weak_entity();
            let operation = action.name();

            let status_toast = StatusToast::new(message, cx, move |this, _cx| {
                use remote_output::SuccessStyle::*;
                let this = this.severity(match style {
                    Toast => Severity::Info,
                    ToastWithLog { .. } => Severity::Success,
                });
                match style {
                    Toast => this,
                    ToastWithLog { output } => this.action("View Log", move |window, cx| {
                        let output = output.clone();
                        let output =
                            format!("stdout:\n{}\nstderr:\n{}", output.stdout, output.stderr);
                        workspace_weak
                            .update(cx, move |workspace, cx| {
                                open_output(operation, workspace, &output, window, cx)
                            })
                            .ok();
                    }),
                }
            });
            workspace.toggle_status_toast(status_toast, cx)
        });
    }
}
