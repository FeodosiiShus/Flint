use crate::{
    commit_tooltip::{
        CommitAvatar, CommitTooltip, blame_entry_relative_timestamp, blame_entry_timestamp,
        commit_tag_chips, shallow_boundary_notice,
    },
    commit_view::{CommitView, GitBlob, build_buffer, worktree_id_for_repo_path},
};
use anyhow::Context as _;
use editor::{BlameRenderer, Editor, GitBlame, MultiBuffer, hover_markdown_style};
use git::{
    Oid,
    blame::BlameEntry,
    commit::ParsedCommitMessage,
    repository::{CommitSummary, RepoPath},
};
use gpui::{
    ClipboardItem, Entity, FontWeight, MouseButton, Pixels, ScrollHandle, Subscription, TextStyle,
    TextStyleRefinement, UnderlineStyle, WeakEntity, prelude::*,
};
use markdown::{Markdown, MarkdownElement};
use project::{git_store::Repository, project_settings::ProjectSettings};
use settings::Settings as _;
use std::sync::Arc;
use theme::ActiveTheme;
use theme_settings::ThemeSettings;
use time::OffsetDateTime;
use ui::{ContextMenu, CopyButton, WithScrollbar, prelude::*, strong_text, window_fills};
use util::paths::PathStyle;
use workspace::{Workspace, notifications::NotifyTaskExt as _};

const GIT_BLAME_MAX_AUTHOR_CHARS_DISPLAYED: usize = 20;
const BLAME_COLUMN_WIDTH: f32 = 248.;
const BLAME_COLUMN_MARGIN_LEFT: Pixels = px(16.);
const BLAME_COLUMN_GAP: Pixels = px(8.);
const BLAME_NAME_WIDTH: Pixels = px(104.);
const MAX_RELATIVE_TIMESTAMP_CHARS: usize = 22;
const BLAME_ROW_MULTIPLIER: usize = 0x9e37_79b1;

pub struct GitBlameRenderer;

fn blame_row_token(sha: Oid, row: usize) -> usize {
    usize::from(sha)
        .wrapping_mul(BLAME_ROW_MULTIPLIER)
        .wrapping_add(row)
}

fn format_blame_text(blame_entry: &BlameEntry, cx: &App) -> String {
    let relative_timestamp =
        blame_entry_timestamp(blame_entry, time_format::TimestampFormat::Relative);
    let author = blame_entry.author.as_deref().unwrap_or_default();
    let summary_enabled = ProjectSettings::get_global(cx)
        .git
        .inline_blame
        .show_commit_summary;

    match blame_entry.summary.as_ref() {
        Some(summary) if summary_enabled => {
            format!("{author}, {relative_timestamp} - {summary}")
        }
        _ => format!("{author}, {relative_timestamp}"),
    }
}

impl BlameRenderer for GitBlameRenderer {
    fn max_author_length(&self) -> usize {
        0
    }

    fn blame_entry_non_text_width(&self, _window: &Window, cx: &App) -> Pixels {
        let settings = ThemeSettings::get_global(cx);
        let font_id = cx.text_system().resolve_font(&settings.buffer_font);
        let font_size = settings.buffer_font_size(cx);
        let ch_advance = cx
            .text_system()
            .ch_advance(font_id, font_size)
            .unwrap_or(px(0.));
        let reserved_chars = git::SHORT_SHA_LENGTH + MAX_RELATIVE_TIMESTAMP_CHARS;
        (px(BLAME_COLUMN_WIDTH) - ch_advance * reserved_chars as f32).max(px(0.))
    }

    fn render_blame_entry(
        &self,
        style: &TextStyle,
        blame_entry: BlameEntry,
        details: Option<ParsedCommitMessage>,
        tag_names: Vec<SharedString>,
        repository: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        editor: Entity<Editor>,
        ix: usize,
        is_first_of_block: bool,
        is_highlighted: bool,
        is_hovered: bool,
        _window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let fills = window_fills(cx);
        let blame_row = blame_row_token(blame_entry.sha, ix);
        let mut row = h_flex()
            .id(("blame", blame_row))
            .w(px(BLAME_COLUMN_WIDTH))
            .h(style.line_height)
            .items_center()
            .pl(BLAME_COLUMN_MARGIN_LEFT)
            .gap(BLAME_COLUMN_GAP)
            .when(is_highlighted, |this| this.bg(fills.open))
            .when(is_hovered, |this| this.bg(fills.hover))
            .cursor_pointer();

        if is_first_of_block {
            let relative_timestamp = blame_entry_relative_timestamp(&blame_entry);
            let short_commit_id = blame_entry.sha.display_short();
            let author_name = blame_entry.author.as_deref().unwrap_or("<no name>");
            let name =
                util::truncate_and_trailoff(author_name, GIT_BLAME_MAX_AUTHOR_CHARS_DISPLAYED);
            let index: u32 = blame_entry.sha.into();
            let sha_color = cx.theme().accents().color_for_index(index);
            row = row
                .child(
                    Label::new(short_commit_id)
                        .size(LabelSize::Small)
                        .buffer_font(cx)
                        .color(Color::Custom(sha_color)),
                )
                .child(
                    div().w(BLAME_NAME_WIDTH).flex_none().min_w_0().child(
                        Label::new(name)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .child(div().flex_1().min_w_0())
                .child(
                    Label::new(relative_timestamp)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                );
        }

        let hover_sha = blame_entry.sha;
        let editor_for_hover = editor.clone();
        Some(
            row.on_hover(move |hovered, _window, cx| {
                editor_for_hover.update(cx, |editor, cx| {
                    if *hovered {
                        editor.set_hovered_blame(Some(hover_sha), Some(blame_row), cx);
                    } else if editor.hovered_blame_row() == Some(blame_row) {
                        editor.set_hovered_blame(None, None, cx);
                    }
                });
            })
            .on_mouse_down(MouseButton::Right, {
                let blame_entry = blame_entry.clone();
                let details = details.clone();
                let editor = editor.clone();
                let repository = repository.clone();
                let workspace = workspace.clone();
                move |event, window, cx| {
                    cx.stop_propagation();

                    deploy_blame_entry_context_menu(
                        &blame_entry,
                        details.as_ref(),
                        editor.clone(),
                        repository.clone(),
                        workspace.clone(),
                        event.position,
                        window,
                        cx,
                    );
                }
            })
            .on_click({
                let repository = repository.clone();
                let workspace = workspace.clone();
                move |_, window, cx| {
                    CommitView::open(
                        blame_entry.sha.to_string(),
                        repository.downgrade(),
                        workspace.clone(),
                        None,
                        None,
                        window,
                        cx,
                    )
                }
            })
            .when(!editor.read(cx).has_mouse_context_menu(), |el| {
                el.hoverable_tooltip(move |_window, cx| {
                    cx.new(|cx| {
                        CommitTooltip::blame_entry(
                            &blame_entry,
                            details.clone(),
                            tag_names.clone(),
                            repository.clone(),
                            workspace.clone(),
                            cx,
                        )
                    })
                    .into()
                })
            })
            .into_any(),
        )
    }

    fn render_inline_blame_entry(
        &self,
        style: &TextStyle,
        blame_entry: BlameEntry,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let text = format_blame_text(&blame_entry, cx);

        Some(
            h_flex()
                .id("inline-blame")
                .w_full()
                .h(style.line_height)
                // An annotation at the end of the line, like IntelliJ's inlays and code vision:
                // the UI font, one pixel under the editor font.
                .items_center()
                .gap(px(4.))
                .child(
                    Icon::new(IconName::FileGit)
                        .size(IconSize::XSmall)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
                .into_any(),
        )
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render_blame_entry_popover(
        &self,
        blame: BlameEntry,
        scroll_handle: ScrollHandle,
        details: Option<ParsedCommitMessage>,
        tag_names: Vec<SharedString>,
        markdown: Entity<Markdown>,
        repository: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let commit_time = blame
            .committer_time
            .and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok())
            .unwrap_or(OffsetDateTime::now_utc());

        let sha = blame.sha.to_string().into();
        let author: SharedString = blame
            .author
            .clone()
            .unwrap_or("<no name>".to_string())
            .into();
        let author_email = blame.author_mail.as_deref().unwrap_or_default();
        let author_email_for_avatar = blame.author_mail.as_ref().map(|email| {
            SharedString::from(
                email
                    .trim_start_matches('<')
                    .trim_end_matches('>')
                    .to_string(),
            )
        });
        let avatar = CommitAvatar::new(
            &sha,
            author_email_for_avatar,
            details.as_ref().and_then(|it| it.remote.as_ref()),
        )
        .size(px(20.))
        .render(window, cx);

        let short_commit_id = sha
            .get(..git::SHORT_SHA_LENGTH)
            .map(|sha| sha.to_string().into())
            .unwrap_or_else(|| sha.clone());
        let local_offset = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
        let absolute_timestamp = time_format::format_localized_timestamp(
            commit_time,
            OffsetDateTime::now_utc(),
            local_offset,
            time_format::TimestampFormat::MediumAbsolute,
        );
        let link_color = cx.theme().colors().text_accent;
        let text_color = cx.theme().colors().text;
        let markdown_style = {
            let mut style = hover_markdown_style(window, cx);
            style.base_text_style.color = text_color;
            style.link.refine(&TextStyleRefinement {
                color: Some(link_color),
                underline: Some(UnderlineStyle {
                    color: Some(link_color.opacity(0.4)),
                    thickness: px(1.0),
                    ..Default::default()
                }),
                ..Default::default()
            });
            style
        };

        let message = details
            .as_ref()
            .map(|details| {
                v_flex()
                    .gap(px(4.))
                    .child(
                        Label::new(details.subject().to_string())
                            .weight(FontWeight::SEMIBOLD)
                            .color(Color::Custom(strong_text(cx))),
                    )
                    .when(!details.body().is_empty(), |this| {
                        this.child(
                            MarkdownElement::new(markdown.clone(), markdown_style)
                                .scroll_handle(scroll_handle.clone()),
                        )
                    })
                    .into_any()
            })
            .unwrap_or_else(|| {
                Label::new("<no commit message>")
                    .color(Color::Placeholder)
                    .into_any_element()
            });

        let pull_request = details
            .as_ref()
            .and_then(|details| details.pull_request.clone());

        let commit_summary = CommitSummary {
            sha: sha.clone(),
            subject: details
                .as_ref()
                .and_then(|details| {
                    Some(
                        details
                            .message
                            .split('\n')
                            .next()?
                            .trim_end()
                            .to_string()
                            .into(),
                    )
                })
                .unwrap_or_default(),
            commit_timestamp: commit_time.unix_timestamp(),
            author_name: author.clone(),
            has_parent: false,
        };
        let boundary_notice = blame
            .boundary
            .then(|| shallow_boundary_notice(repository.clone(), workspace.clone(), px(12.), cx))
            .flatten();

        Some(
            v_flex()
                .w(px(450.))
                .p(px(11.))
                .gap(px(12.))
                .popup_surface(cx)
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
                                Label::new(author_email.to_owned())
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
                                .track_scroll(&scroll_handle)
                                .max_h(window.line_height() * 12.)
                                .overflow_y_scroll()
                                .child(message),
                        )
                        .vertical_scrollbar_for(&scroll_handle, window, cx),
                )
                .child(
                    h_flex()
                        .w_full()
                        .h(px(22.))
                        .gap(px(8.))
                        .child(
                            Label::new(absolute_timestamp)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                        .child(div().flex_1().min_w_0())
                        .children(commit_tag_chips(&tag_names))
                        .child(
                            h_flex()
                                .gap(px(2.))
                                .when_some(pull_request, |this, pr| {
                                    this.child(
                                        Button::new(
                                            "pull-request-button",
                                            format!("#{}", pr.number),
                                        )
                                        .style(ButtonStyle::Ghost)
                                        .color(Color::Muted)
                                        .start_icon(
                                            Icon::new(IconName::PullRequest)
                                                .size(IconSize::Small)
                                                .color(Color::Muted),
                                        )
                                        .on_click(
                                            move |_, _, cx| {
                                                cx.stop_propagation();
                                                cx.open_url(pr.url.as_str())
                                            },
                                        ),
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
                                                commit_summary.sha.clone().into(),
                                                repository.downgrade(),
                                                workspace.clone(),
                                                None,
                                                None,
                                                window,
                                                cx,
                                            );
                                            cx.stop_propagation();
                                        }),
                                )
                                .child(
                                    CopyButton::new("copy-blame-sha", sha.to_string())
                                        .tooltip_label("Copy SHA"),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn open_blame_commit(
        &self,
        blame_entry: BlameEntry,
        repository: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut App,
    ) {
        CommitView::open(
            blame_entry.sha.to_string(),
            repository.downgrade(),
            workspace,
            None,
            None,
            window,
            cx,
        )
    }

    fn open_blame_revision(
        &self,
        path: RepoPath,
        revision: Oid,
        repository: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut App,
    ) {
        open_buffer_blame_at_revision(repository, workspace, path, revision, window, cx);
    }
}

fn deploy_blame_entry_context_menu(
    blame_entry: &BlameEntry,
    details: Option<&ParsedCommitMessage>,
    editor: Entity<Editor>,
    repository: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    position: gpui::Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let highlighted_sha = editor
        .read(cx)
        .blame()
        .and_then(|blame| blame.read(cx).highlighted_sha());
    let context_menu = ContextMenu::build(window, cx, move |menu, _, _| {
        let sha = format!("{}", blame_entry.sha);
        let blame_revision = blame_entry.revision_target(highlighted_sha);
        let blame_previous_revision = blame_entry.previous_revision_target();
        let has_blame_targets = blame_revision.is_some() || blame_previous_revision.is_some();
        menu.fixed_width(px(240.).into())
            .on_blur_subscription(Subscription::new(|| {}))
            .entry("Copy Commit SHA", None, move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(sha.clone()));
            })
            .when_some(
                details.and_then(|details| details.permalink.clone()),
                |this, url| {
                    this.entry("Open Commit Permalink", None, move |_, cx| {
                        cx.open_url(url.as_str())
                    })
                },
            )
            .when(has_blame_targets, |this| this.separator())
            .when_some(blame_revision, |this, (revision, path)| {
                let repository = repository.clone();
                let workspace = workspace.clone();
                this.entry("Blame Revision", None, move |window, cx| {
                    open_buffer_blame_at_revision(
                        repository.clone(),
                        workspace.clone(),
                        path.clone(),
                        revision,
                        window,
                        cx,
                    );
                })
            })
            .when_some(blame_previous_revision, |this, (revision, path)| {
                let repository = repository.clone();
                let workspace = workspace.clone();
                this.entry("Blame Previous Revision", None, move |window, cx| {
                    open_buffer_blame_at_revision(
                        repository.clone(),
                        workspace.clone(),
                        path.clone(),
                        revision,
                        window,
                        cx,
                    );
                })
            })
    });

    editor.update(cx, move |editor, cx| {
        editor.hide_blame_popover(false, cx);
        editor.deploy_mouse_context_menu(position, context_menu, window, cx);
        cx.notify();
    });
}

fn open_buffer_blame_at_revision(
    repository: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    path: RepoPath,
    revision: Oid,
    window: &mut Window,
    cx: &mut App,
) {
    window
        .spawn(cx, {
            let workspace = workspace.clone();
            async move |cx| {
                let (language_registry, worktree_id) =
                    workspace.read_with(cx, |workspace, cx| {
                        let project = workspace.project().read(cx);
                        (
                            project.languages().clone(),
                            worktree_id_for_repo_path(repository.read(cx), project, &path, cx),
                        )
                    })?;
                let worktree_id = worktree_id.context("project has no worktrees")?;

                let file_name = path
                    .file_name()
                    .map(|name| name.to_string())
                    .unwrap_or_else(|| path.display(PathStyle::local()).to_string());
                let display_name = format!("{file_name} @ {}", revision.display_short());

                let activated_existing = workspace.update_in(cx, |workspace, window, cx| {
                    activate_existing_blame_editor(
                        workspace,
                        &repository,
                        &path,
                        revision,
                        window,
                        cx,
                    )
                })?;
                if activated_existing {
                    return Ok(());
                }

                let (content, blame) = repository
                    .update(cx, |repository, cx| {
                        repository.blame_buffer_at_revision(path.clone(), revision, cx)
                    })
                    .await?;

                let file = Arc::new(GitBlob {
                    path: path.clone(),
                    worktree_id,
                    is_deleted: false,
                    is_binary: false,
                    display_name: display_name.clone(),
                }) as Arc<dyn language::File>;

                let buffer = build_buffer(content, file, &language_registry, cx).await?;

                workspace.update_in(cx, |workspace, window, cx| {
                    if activate_existing_blame_editor(
                        workspace,
                        &repository,
                        &path,
                        revision,
                        window,
                        cx,
                    ) {
                        return;
                    }

                    let project = workspace.project().clone();
                    let multi_buffer = cx.new(|cx| MultiBuffer::singleton(buffer.clone(), cx));
                    let editor = cx.new(|cx| {
                        let mut editor = Editor::for_multibuffer(
                            multi_buffer.clone(),
                            Some(project.clone()),
                            window,
                            cx,
                        );
                        editor.set_read_only(true);
                        editor.set_should_serialize(false, cx);
                        editor
                    });
                    let git_blame = cx.new(|cx| {
                        GitBlame::new_static(
                            multi_buffer,
                            project,
                            repository,
                            [(buffer, blame)],
                            Some(revision),
                            cx,
                        )
                    });
                    editor.update(cx, |editor, cx| editor.set_blame(git_blame, window, cx));
                    workspace.add_item_to_active_pane(Box::new(editor), None, true, window, cx);
                })
            }
        })
        .detach_and_notify_err(workspace, window, cx);
}

fn activate_existing_blame_editor(
    workspace: &mut Workspace,
    repository: &Entity<Repository>,
    path: &RepoPath,
    revision: Oid,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> bool {
    match existing_blame_editor(workspace, repository, path, revision, cx) {
        Some(existing) => {
            workspace.activate_item(&existing, true, true, window, cx);
            true
        }
        None => false,
    }
}

fn existing_blame_editor(
    workspace: &Workspace,
    repository: &Entity<Repository>,
    path: &RepoPath,
    revision: Oid,
    cx: &App,
) -> Option<Entity<Editor>> {
    workspace
        .panes()
        .iter()
        .flat_map(|pane| pane.read(cx).items())
        .find_map(|item| {
            let editor = item.downcast::<Editor>()?;
            let blame = editor.read(cx).blame()?;
            if blame.read(cx).highlighted_sha() != Some(revision) {
                return None;
            }
            let buffer = editor.read(cx).buffer().read(cx).as_singleton()?;
            let buffer_id = buffer.read(cx).remote_id();
            if blame.read(cx).repository(cx, buffer_id).as_ref() != Some(repository) {
                return None;
            }
            let file = buffer.read(cx).file()?;
            let blob = (file.as_ref() as &dyn std::any::Any).downcast_ref::<GitBlob>()?;
            (blob.path == *path).then_some(editor)
        })
}
