use crate::commit_view::CommitView;
use anyhow::Result;
use askpass::AskPassDelegate;
use editor::hover_markdown_style;
use futures::Future;
use git::blame::BlameEntry;
use git::repository::CommitSummary;
use git::{GitRemote, commit::ParsedCommitMessage};
use git_ui_core::askpass_modal::AskPassModal;
use git_ui_core::notifications::show_error_toast;
use gpui::{
    AbsoluteLength, AnyElement, App, Asset, Element, Entity, FontWeight, MouseButton,
    ParentElement, Pixels, Render, ScrollHandle, StatefulInteractiveElement, Task, WeakEntity,
    Window, prelude::*,
};
use markdown::{Markdown, MarkdownElement};
use notifications::status_toast::StatusToast;
use project::git_store::{Repository, UnshallowState};
use std::hash::Hash;
use time::{OffsetDateTime, UtcOffset};
use ui::{
    Avatar, Banner, Chip, CopyButton, Divider, PRESSED_FILL_OPACITY, Severity, SurfaceMotion,
    TOOLTIP_CURSOR_OFFSET, Tooltip, WithScrollbar, light_fill, prelude::*, strong_text,
};
use workspace::Workspace;

#[derive(Clone, Debug)]
pub struct CommitDetails {
    pub sha: SharedString,
    pub author_name: SharedString,
    pub author_email: SharedString,
    pub commit_time: OffsetDateTime,
    pub message: Option<ParsedCommitMessage>,
    pub tag_names: Vec<SharedString>,
    pub boundary: bool,
}

const MAX_COMMIT_TOOLTIP_TAG_CHIPS: usize = 2;

pub(crate) fn commit_tag_chips(tag_names: &[SharedString]) -> Option<impl IntoElement> {
    if tag_names.is_empty() {
        return None;
    }

    let (visible_tags, hidden_tags) =
        tag_names.split_at(tag_names.len().min(MAX_COMMIT_TOOLTIP_TAG_CHIPS));

    Some(
        h_flex()
            .flex_none()
            .max_w(relative(0.6))
            .gap(px(4.))
            .min_w_0()
            .children(visible_tags.iter().map(|tag_name| {
                Chip::new(tag_name.clone())
                    .icon(IconName::TagLabel)
                    .truncate()
            }))
            .when(!hidden_tags.is_empty(), |this| {
                let hidden_tags = hidden_tags.to_vec();
                this.child(
                    Chip::new(format!("+{}", hidden_tags.len())).tooltip(Tooltip::element(
                        move |_window, cx| {
                            v_flex()
                                .gap(px(4.))
                                .children(itertools::Itertools::intersperse_with(
                                    hidden_tags.iter().map(|tag_name| {
                                        Label::new(tag_name.clone())
                                            .size(LabelSize::Small)
                                            .buffer_font(cx)
                                            .into_any_element()
                                    }),
                                    || Divider::horizontal().into_any_element(),
                                ))
                                .into_any_element()
                        },
                    )),
                )
            }),
    )
}

pub struct CommitAvatar<'a> {
    sha: &'a SharedString,
    author_email: Option<SharedString>,
    remote: Option<&'a GitRemote>,
    size: Option<AbsoluteLength>,
}

impl<'a> CommitAvatar<'a> {
    pub fn new(
        sha: &'a SharedString,
        author_email: Option<SharedString>,
        remote: Option<&'a GitRemote>,
    ) -> Self {
        Self {
            sha,
            author_email,
            remote,
            size: None,
        }
    }

    pub fn from_commit_details(details: &'a CommitDetails) -> Self {
        Self {
            sha: &details.sha,
            author_email: Some(details.author_email.clone()),
            remote: details
                .message
                .as_ref()
                .and_then(|details| details.remote.as_ref()),
            size: None,
        }
    }

    pub fn size(mut self, size: impl Into<AbsoluteLength>) -> Self {
        self.size = Some(size.into());
        self
    }

    pub fn rendered_size(size: impl Into<AbsoluteLength>, window: &Window) -> Pixels {
        size.into().to_pixels(window.rem_size())
    }

    pub fn render(&'a self, window: &mut Window, cx: &mut App) -> AnyElement {
        match self.avatar(window, cx) {
            None => {
                let container_size = self.size.map(|size| Self::rendered_size(size, window));

                h_flex()
                    .when_some(container_size, |this, size| this.size(size))
                    .justify_center()
                    .rounded_full()
                    .bg(light_fill(PRESSED_FILL_OPACITY, cx))
                    .child(
                        Icon::new(IconName::Person)
                            .color(Color::Muted)
                            .size(IconSize::Medium),
                    )
                    .into_any_element()
            }
            Some(avatar) => avatar
                .when_some(self.size, |this, size| this.size(size))
                .into_any_element(),
        }
    }

    pub fn avatar(&'a self, window: &mut Window, cx: &mut App) -> Option<Avatar> {
        // Bail early if the email isn't available yet. Without it,
        // the GitHub provider skips the fast CDN path and falls back
        // to an unauthenticated per-commit API call that is slow and
        // rate-limited. Worse, a failed lookup gets permanently
        // cached under the key (sha, host) — so even when the email
        // arrives on a later render, the cached None shadows the
        // fast path forever.
        self.author_email.as_ref()?;

        let remote = self
            .remote
            .filter(|remote| remote.host_supports_avatars())?;
        let avatar_url =
            CommitAvatarAsset::new(remote.clone(), self.sha.clone(), self.author_email.clone());

        let url = window.use_asset::<CommitAvatarAsset>(&avatar_url, cx)??;
        Some(Avatar::new(url.to_string()))
    }
}

#[derive(Clone, Debug)]
struct CommitAvatarAsset {
    sha: SharedString,
    author_email: Option<SharedString>,
    remote: GitRemote,
}

impl Hash for CommitAvatarAsset {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.sha.hash(state);
        self.remote.host.name().hash(state);
    }
}

impl CommitAvatarAsset {
    fn new(remote: GitRemote, sha: SharedString, author_email: Option<SharedString>) -> Self {
        Self {
            remote,
            sha,
            author_email,
        }
    }
}

impl Asset for CommitAvatarAsset {
    type Source = Self;
    type Output = Option<SharedString>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let client = cx.http_client();

        async move {
            source
                .remote
                .avatar_url(source.sha, source.author_email, client)
                .await
                .map(|url| SharedString::from(url.to_string()))
        }
    }
}

pub struct CommitTooltip {
    commit: CommitDetails,
    scroll_handle: ScrollHandle,
    markdown: Entity<Markdown>,
    repository: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
}

impl CommitTooltip {
    pub fn blame_entry(
        blame: &BlameEntry,
        details: Option<ParsedCommitMessage>,
        tag_names: Vec<SharedString>,
        repository: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let commit_time = blame
            .committer_time
            .and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok())
            .unwrap_or(OffsetDateTime::now_utc());

        Self::new(
            CommitDetails {
                sha: blame.sha.to_string().into(),
                commit_time,
                author_name: blame
                    .author
                    .clone()
                    .unwrap_or("<no name>".to_string())
                    .into(),
                author_email: blame.author_mail.clone().unwrap_or("".to_string()).into(),
                message: details,
                tag_names,
                boundary: blame.boundary,
            },
            repository,
            workspace,
            cx,
        )
    }

    pub fn new(
        commit: CommitDetails,
        repository: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let markdown_source = commit
            .message
            .as_ref()
            .map(|message| SharedString::from(message.body().to_string()))
            .unwrap_or_default();
        let markdown = cx.new(|cx| Markdown::new(markdown_source, None, None, cx));
        Self {
            commit,
            repository,
            workspace,
            scroll_handle: ScrollHandle::new(),
            markdown,
        }
    }

    fn render_message(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let text_color = cx.theme().colors().text;
        let mut markdown_style = hover_markdown_style(window, cx);
        markdown_style.base_text_style.color = text_color;
        self.commit
            .message
            .as_ref()
            .map(|message| {
                v_flex()
                    .gap(px(4.))
                    .child(
                        Label::new(message.subject().to_string())
                            .weight(FontWeight::SEMIBOLD)
                            .color(Color::Custom(strong_text(cx))),
                    )
                    .when(!message.body().is_empty(), |this| {
                        this.child(
                            MarkdownElement::new(self.markdown.clone(), markdown_style)
                                .scroll_handle(self.scroll_handle.clone()),
                        )
                    })
                    .into_any()
            })
            .unwrap_or_else(|| {
                Label::new("<no commit message>")
                    .color(Color::Placeholder)
                    .into_any_element()
            })
    }

    fn render_footer(
        &self,
        short_commit_id: SharedString,
        full_sha: String,
        absolute_timestamp: String,
    ) -> impl IntoElement {
        let pull_request = self
            .commit
            .message
            .as_ref()
            .and_then(|details| details.pull_request.clone());
        let tag_names = self.commit.tag_names.clone();
        let repo = self.repository.clone();
        let workspace = self.workspace.clone();
        let commit_summary = CommitSummary {
            sha: self.commit.sha.clone(),
            subject: self
                .commit
                .message
                .as_ref()
                .map_or(Default::default(), |message| {
                    SharedString::from(message.subject().to_string())
                }),
            commit_timestamp: self.commit.commit_time.unix_timestamp(),
            author_name: self.commit.author_name.clone(),
            has_parent: false,
        };
        h_flex()
            .w_full()
            .pt(px(4.))
            .gap(px(4.))
            .child(
                Label::new(absolute_timestamp)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder),
            )
            .child(div().flex_1().min_w_0())
            .children(commit_tag_chips(&tag_names))
            .when_some(pull_request, |this, pr| {
                this.child(
                    Button::new("pull-request-button", format!("#{}", pr.number))
                        .style(ButtonStyle::Ghost)
                        .color(Color::Muted)
                        .start_icon(
                            Icon::new(IconName::PullRequest)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cx.open_url(pr.url.as_str())
                        }),
                )
            })
            .child(
                Button::new("commit-sha-button", short_commit_id)
                    .style(ButtonStyle::Ghost)
                    .color(Color::Muted)
                    .start_icon(
                        Icon::new(IconName::FileGit)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .on_click(move |_, window, cx| {
                        CommitView::open(
                            commit_summary.sha.to_string(),
                            repo.downgrade(),
                            workspace.clone(),
                            None,
                            None,
                            window,
                            cx,
                        );
                        cx.stop_propagation();
                    }),
            )
            .child(CopyButton::new("copy-commit-sha", full_sha).tooltip_label("Copy SHA"))
    }
}

impl Render for CommitTooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let avatar = CommitAvatar::from_commit_details(&self.commit)
            .size(px(24.))
            .render(window, cx);
        let author = self.commit.author_name.clone();
        let author_email = self.commit.author_email.clone();
        let short_commit_id = self
            .commit
            .sha
            .get(0..git::SHORT_SHA_LENGTH)
            .map(|sha| sha.to_string().into())
            .unwrap_or_else(|| self.commit.sha.clone());
        let full_sha = self.commit.sha.to_string();
        let local_offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
        let absolute_timestamp = time_format::format_localized_timestamp(
            self.commit.commit_time,
            OffsetDateTime::now_utc(),
            local_offset,
            time_format::TimestampFormat::MediumAbsolute,
        );
        let text_color = cx.theme().colors().text;
        let message = self.render_message(window, cx);
        let boundary_notice = self
            .commit
            .boundary
            .then(|| {
                shallow_boundary_notice(
                    self.repository.clone(),
                    self.workspace.clone(),
                    px(8.),
                    window,
                    cx,
                )
            })
            .flatten();

        let ui_font = theme::theme_settings(cx).ui_font(cx).clone();
        let card = v_flex()
            .w(px(440.))
            .p(px(11.))
            .gap(px(8.))
            .popup_surface(cx)
            .font(ui_font)
            .text_ui(cx)
            .text_color(text_color)
            .occlude()
            .on_mouse_move(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(avatar)
                    .child(
                        Label::new(author)
                            .color(Color::Custom(strong_text(cx)))
                            .truncate()
                            .flex_none(),
                    )
                    .when(!author_email.is_empty(), |this| {
                        this.child(
                            Label::new(author_email)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder)
                                .truncate(),
                        )
                    }),
            )
            .children(boundary_notice)
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(
                        div()
                            .id("inline-blame-commit-message")
                            .w_full()
                            .track_scroll(&self.scroll_handle)
                            .max_h(px(200.))
                            .overflow_y_scroll()
                            .child(message),
                    )
                    .vertical_scrollbar_for(&self.scroll_handle, window, cx),
            )
            .child(self.render_footer(short_commit_id, full_sha, absolute_timestamp));
        let positioned = div().pl(px(8.)).pt(TOOLTIP_CURSOR_OFFSET).child(card);
        SurfaceMotion::TOOLTIP.present("tooltip-motion", positioned, cx)
    }
}

pub(crate) fn blame_entry_timestamp(
    blame_entry: &BlameEntry,
    format: time_format::TimestampFormat,
) -> String {
    match blame_entry.author_offset_date_time() {
        Ok(timestamp) => {
            let local_offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
            time_format::format_localized_timestamp(
                timestamp,
                time::OffsetDateTime::now_utc(),
                local_offset,
                format,
            )
        }
        Err(_) => "Error parsing date".to_string(),
    }
}

pub fn blame_entry_relative_timestamp(blame_entry: &BlameEntry) -> String {
    match blame_entry.author_offset_date_time() {
        Ok(timestamp) => {
            let difference = time::OffsetDateTime::now_utc() - timestamp;
            let minutes = difference.whole_minutes();
            let hours = difference.whole_hours();
            let days = difference.whole_days();
            if minutes < 60 {
                format!("{}m", minutes.max(1))
            } else if hours < 24 {
                format!("{hours}h")
            } else if days < 7 {
                format!("{days}d")
            } else if days < 28 {
                format!("{}w", days / 7)
            } else {
                format!("{}mo", (days / 30).max(1))
            }
        }
        Err(_) => "Error parsing date".to_string(),
    }
}

pub(crate) fn shallow_boundary_notice(
    repository: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    gap: Pixels,
    _window: &Window,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let unshallow_state = repository.read(cx).unshallow_state();
    if unshallow_state == UnshallowState::Unshallowed {
        return None;
    }
    let in_flight = unshallow_state == UnshallowState::InProgress;
    let can_fetch = workspace
        .read_with(cx, |workspace, cx| {
            !workspace.project().read(cx).is_via_collab()
        })
        .unwrap_or(false);
    Some(
        v_flex()
            .flex_none()
            .gap(gap)
            .child(
                Banner::new()
                    .severity(Severity::Warning)
                    .wrap_content(true)
                    .child(
                        Label::new(
                            "Shallow clone boundary: earlier history is missing, so these lines may come from an older commit.",
                        )
                        .size(LabelSize::Small),
                    ),
            )
            .when(can_fetch, |this| {
                this.child(
                    Button::new("fetch-unshallow", "Fetch Missing History")
                        .style(ButtonStyle::Secondary)
                        .loading(in_flight)
                        .disabled(in_flight)
                        .tooltip(Tooltip::text(
                            "Run `git fetch --unshallow` to download the full history",
                        ))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            fetch_unshallow(
                                repository.clone(),
                                workspace.clone(),
                                window,
                                cx,
                            )
                            .detach_and_log_err(cx);
                        }),
                )
            }),
    )
}

pub(crate) fn fetch_unshallow(
    repository: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<()>> {
    if repository.read(cx).unshallow_state() != UnshallowState::Idle {
        return Task::ready(Ok(()));
    }
    let askpass = {
        let workspace = workspace.clone();
        let window_handle = window.window_handle();
        AskPassDelegate::new_with_cancellation(
            &mut cx.to_async(),
            move |prompt, tx, cancellation, cx| {
                window_handle
                    .update(cx, |_, window, cx| {
                        workspace
                            .update(cx, |workspace, cx| {
                                workspace.toggle_modal(window, cx, |window, cx| {
                                    AskPassModal::new(
                                        "git fetch --unshallow".into(),
                                        prompt.into(),
                                        tx,
                                        cancellation,
                                        window,
                                        cx,
                                    )
                                });
                            })
                            .ok();
                    })
                    .ok();
            },
        )
    };
    let fetch = repository.update(cx, |repository, cx| repository.fetch_unshallow(askpass, cx));
    window.refresh();
    window.spawn(cx, async move |cx| {
        let result = match fetch.await {
            Ok(result) => result,
            Err(canceled) => Err(anyhow::Error::from(canceled)),
        };
        cx.update(|window, cx| {
            window.refresh();
            let Some(workspace) = workspace.upgrade() else {
                return Ok(());
            };
            match result {
                Ok(_) => {
                    workspace.update(cx, |workspace, cx| {
                        let toast = StatusToast::new(
                            "Fetched the missing commit history",
                            cx,
                            |this, _| {
                                this.icon(
                                    Icon::new(IconName::GitBranch)
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                )
                            },
                        );
                        workspace.toggle_status_toast(toast, cx);
                    });
                    Ok(())
                }
                Err(error) => {
                    show_error_toast(workspace, "fetch --unshallow", error, cx);
                    Err(anyhow::anyhow!("git fetch --unshallow failed"))
                }
            }
        })?
    })
}
