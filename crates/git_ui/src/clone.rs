use gpui::*;
use notifications::status_toast::StatusToast;
use std::path::PathBuf;
use std::sync::Arc;
use ui::{
    CloseButton, CloseButtonSize, Color, IconSize, Label, Severity, SharedString, Spinner,
    prelude::*, strong_text,
};
use util::ResultExt;
use workspace::{
    self, Workspace,
    notifications::{NotificationId, SuppressEvent},
};

struct CloneProgressToast {
    name: SharedString,
    focus_handle: FocusHandle,
    this_handle: Entity<Self>,
}

impl CloneProgressToast {
    fn new(name: impl Into<SharedString>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            name: name.into(),
            focus_handle: cx.focus_handle(),
            this_handle: cx.entity(),
        })
    }
}

impl Focusable for CloneProgressToast {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DismissEvent> for CloneProgressToast {}
impl EventEmitter<SuppressEvent> for CloneProgressToast {}
impl workspace::notifications::Notification for CloneProgressToast {}

impl Render for CloneProgressToast {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = self.this_handle.clone();
        h_flex()
            .id("git-clone-progress")
            .w(px(360.))
            .px(px(11.))
            .py(px(11.))
            .gap(px(8.))
            .items_start()
            .balloon_surface(cx)
            .child(
                h_flex()
                    .flex_none()
                    .pt(px(2.))
                    .child(Spinner::new("git-clone-progress-spinner").size(IconSize::Medium)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(
                        Label::new(format!("Cloning {}", self.name))
                            .color(Color::Custom(strong_text(cx)))
                            .weight(FontWeight::SEMIBOLD),
                    )
                    .child(Label::new("Git is cloning the repository\u{2026}").color(Color::Muted)),
            )
            .child(
                CloseButton::new("git-clone-progress-close", CloseButtonSize::Header).on_click(
                    move |_, _, cx| {
                        handle.update(cx, |_, cx| cx.emit(DismissEvent));
                    },
                ),
            )
    }
}

pub(crate) fn repository_directory_name(repo_url: &str) -> &str {
    let url = repo_url.trim_end_matches('/');
    let url = url.strip_suffix("/.git").unwrap_or(url);
    let name = url.rsplit(['/', ':']).next().unwrap_or(url);
    name.strip_suffix(".git").unwrap_or(name)
}

async fn ask_clone_destination(
    repo_name: &str,
    has_worktrees: bool,
    cx: &mut AsyncWindowContext,
) -> Option<usize> {
    if !has_worktrees {
        // Don't ask if project is empty
        return Some(0);
    }
    cx.update(|window, cx| {
        window.prompt(
            gpui::PromptLevel::Info,
            &format!("Git Clone: {repo_name}"),
            None,
            &[
                PromptButton::ok("Add repo to project"),
                PromptButton::new("Open repo in new project"),
            ],
            cx,
        )
    })
    .ok()?
    .await
    .ok()
}

fn report_clone_failure(
    workspace: &WeakEntity<Workspace>,
    message: String,
    cx: &mut AsyncWindowContext,
) {
    workspace
        .update(cx, |workspace, cx| {
            let workspace_weak = cx.weak_entity();
            let output = message.clone();
            let toast = StatusToast::new("git clone failed", cx, move |this, _| {
                this.severity(Severity::Error).message(message).action(
                    "View Log",
                    move |window, cx| {
                        let output = output.clone();
                        workspace_weak
                            .update(cx, move |workspace, cx| {
                                git_ui_core::notifications::open_output(
                                    "clone", workspace, &output, window, cx,
                                )
                            })
                            .ok();
                    },
                )
            });
            workspace.toggle_status_toast(toast, cx);
        })
        .log_err();
}

fn create_worktree_after_clone(
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
    destination_path: PathBuf,
    on_success: Arc<
        dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Send + Sync + 'static,
    >,
) {
    let create_task = workspace.project().update(cx, |project, cx| {
        project.create_worktree(destination_path.as_path(), true, cx)
    });
    let workspace_weak = cx.weak_entity();
    cx.spawn_in(window, async move |_window, cx| {
        if create_task.await.log_err().is_some() {
            workspace_weak
                .update_in(cx, |workspace, window, cx| {
                    (on_success)(workspace, window, cx);
                })
                .ok();
        }
    })
    .detach();
}

pub fn clone_and_open(
    repo_url: SharedString,
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
    on_success: Arc<
        dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Send + Sync + 'static,
    >,
) {
    let destination_prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(SharedString::new_static("Select as Repository Destination")),
    });

    window
        .spawn(cx, async move |cx| {
            let mut paths = destination_prompt.await.ok()?.ok()??;
            let mut destination_dir = paths.pop()?;

            let repo_name = repository_directory_name(&repo_url).to_owned();

            workspace
                .update(cx, |workspace, cx| {
                    workspace.show_notification(
                        NotificationId::named(SharedString::from("git-clone-progress")),
                        cx,
                        |cx| CloneProgressToast::new(repo_name.clone(), cx),
                    );
                })
                .ok()?;

            let clone_task = workspace
                .update(cx, |workspace, cx| {
                    let fs = workspace.app_state().fs.clone();
                    let destination_dir = destination_dir.clone();
                    let repo_url = repo_url.clone();
                    cx.spawn(async move |_workspace, _cx| {
                        fs.git_clone(destination_dir.as_path(), &repo_url).await
                    })
                })
                .ok()?;

            let clone_result = clone_task.await;
            workspace
                .update(cx, |workspace, cx| {
                    workspace.dismiss_notification(
                        &NotificationId::named(SharedString::from("git-clone-progress")),
                        cx,
                    );
                })
                .ok();
            if let Err(error) = clone_result {
                report_clone_failure(&workspace, error.to_string(), cx);
                return None;
            }
            let has_worktrees = workspace
                .read_with(cx, |workspace, cx| {
                    workspace.project().read(cx).worktrees(cx).next().is_some()
                })
                .ok()?;

            let prompt_answer = ask_clone_destination(&repo_name, has_worktrees, cx).await?;

            destination_dir.push(&repo_name);

            match prompt_answer {
                0 => {
                    workspace
                        .update_in(cx, |workspace, window, cx| {
                            create_worktree_after_clone(
                                workspace,
                                window,
                                cx,
                                destination_dir.clone(),
                                on_success.clone(),
                            );
                        })
                        .ok()?;
                }
                1 => {
                    workspace
                        .update(cx, move |workspace, cx| {
                            let app_state = workspace.app_state().clone();
                            let destination_path = destination_dir.clone();
                            let on_success = on_success.clone();

                            workspace::open_new(
                                Default::default(),
                                app_state,
                                cx,
                                move |workspace, window, cx| {
                                    cx.activate(true);
                                    create_worktree_after_clone(
                                        workspace,
                                        window,
                                        cx,
                                        destination_path.clone(),
                                        on_success.clone(),
                                    );
                                },
                            )
                            .detach();
                        })
                        .ok();
                }
                _ => {}
            }

            Some(())
        })
        .detach();
}

pub(crate) fn clone_address_problem(address: &str) -> Option<&'static str> {
    let address = address.trim();
    if address.is_empty() {
        return None;
    }
    // A single word is a folder next to the chosen one, which git clones too.
    let has_remote_prefix = address.contains("://") || address.contains('@');
    let has_whitespace = has_remote_prefix && address.chars().any(char::is_whitespace);
    has_whitespace.then_some("This isn\u{2019}t the address of a repository.")
}
