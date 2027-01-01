use super::{
    BRANCH_ROW_HEIGHT, COMMIT_MESSAGE_BANNER_LINES, COMMIT_MESSAGE_LINES, COMMIT_MESSAGE_MIN_LINES,
    CommitModal, FOOTER_HEIGHT, HEADER_HEIGHT, SECTION_GAP, commit_contents,
};
use crate::git_panel::commit_title_exceeds_limit;
use crate::git_panel_settings::GitPanelSettings;
use gpui::*;
use settings::Settings;
use theme_settings::ThemeSettings;
use ui::{
    BANNER_PADDING_Y, Banner, Button, ButtonLink, ButtonSize, ButtonStyle, CloseButton,
    CloseButtonSize, DIALOG_METRICS, DialogWidth, EmptyState, FIELD_HEIGHT, FIELD_LINE_HEIGHT,
    IconName, Label, Severity, WithScrollbar, prelude::*, strong_text,
};
use util::ResultExt as _;

impl Render for CommitModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let max_title_length = GitPanelSettings::get_global(cx).commit_title_max_length;
        let title_exceeds_limit = if max_title_length > 0 {
            let text = self.message_field.read(cx).text(cx);
            text.lines()
                .next()
                .is_some_and(|title| commit_title_exceeds_limit(title, max_title_length))
        } else {
            false
        };
        let has_repository = self.git_panel.read(cx).active_repository.as_ref().is_some();
        let desired_lines = self.message_lines(
            window,
            title_exceeds_limit || self.commit_error.is_some(),
            cx,
        );
        let desired_line_range = Some((desired_lines, desired_lines));
        let current_line_range = self.message_field.read(cx).line_range();
        if current_line_range != desired_line_range {
            self.message_field.update(cx, |field, cx| {
                field.set_lines(desired_lines..=desired_lines, cx);
            });
        }
        let title = if self.git_panel.read(cx).amend_pending() {
            "Amend"
        } else {
            "Commit"
        };

        v_flex()
            .id("commit-modal")
            .key_context("GitCommit")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(super::CommitModal::dismiss))
            .on_action(cx.listener(super::CommitModal::on_commit))
            .on_action(cx.listener(super::CommitModal::on_toggle_skip_hooks))
            .on_action(cx.listener(super::CommitModal::on_amend))
            .on_action(cx.listener(super::CommitModal::increase_font_size))
            .on_action(cx.listener(super::CommitModal::decrease_font_size))
            .on_action(cx.listener(super::CommitModal::reset_font_size))
            .on_action(
                cx.listener(|this, _: &zed_actions::git::Branch, window, cx| {
                    this.toggle_branch_selector(window, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &zed_actions::git::CheckoutBranch, window, cx| {
                    this.toggle_branch_selector(window, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &zed_actions::git::Switch, window, cx| {
                    this.toggle_branch_selector(window, cx);
                }),
            )
            .dialog_surface(DialogWidth::Medium, window, cx)
            .child(
                h_flex()
                    .flex_none()
                    .min_w_0()
                    .px(DIALOG_METRICS.padding_x)
                    .pt(DIALOG_METRICS.header_padding_top)
                    .pb(DIALOG_METRICS.header_padding_bottom)
                    .gap(px(8.))
                    .child(
                        Label::new(title)
                            .color(Color::Custom(strong_text(cx)))
                            .weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(h_flex().flex_1().min_w_0())
                    .child(
                        CloseButton::new("commit-modal-close", CloseButtonSize::Header).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.close(cx);
                            }),
                        ),
                    ),
            )
            .child(self.render_body(
                window,
                cx,
                has_repository,
                title_exceeds_limit,
                max_title_length,
            ))
            .child(self.render_footer(window, cx))
    }
}

impl CommitModal {
    fn render_body(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        has_repository: bool,
        title_exceeds_limit: bool,
        max_title_length: usize,
    ) -> impl IntoElement {
        if !has_repository {
            // The offer is taller than the smallest window leaves the body, so it scrolls
            // like the repository body instead of being cut off below the dialog.
            return v_flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .debug_selector(|| "commit-modal-body".into())
                .vertical_scrollbar_for(&self.body_scroll_handle, window, cx)
                .overflow_y_scroll()
                .track_scroll(&self.body_scroll_handle)
                .child(
                    div().flex_none().min_h_full().child(
                        EmptyState::new(IconName::GitBranch, "No Git repository")
                            .detail("This project isn\u{2019}t under version control.")
                            .action(
                                Button::new(
                                    "commit-modal-initialize-repository",
                                    "Initialize Repository",
                                )
                                .size(ButtonSize::Medium)
                                .style(ButtonStyle::Secondary)
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(Box::new(git::Init), cx);
                                }),
                            ),
                    ),
                )
                .into_any_element();
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .debug_selector(|| "commit-modal-body".into())
            .vertical_scrollbar_for(&self.body_scroll_handle, window, cx)
            .overflow_y_scroll()
            .track_scroll(&self.body_scroll_handle)
            .child(
                v_flex()
                    .min_w_0()
                    .px(DIALOG_METRICS.padding_x)
                    .gap(SECTION_GAP)
                    .child(self.render_branch_row(window, cx))
                    .when_some(
                        self.opening_context
                            .as_ref()
                            .map(|context| context.folder.clone()),
                        |this, folder| {
                            let name = folder
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| folder.to_string_lossy().into_owned());
                            this.child(
                                div().debug_selector(|| "commit-modal-folder".into()).child(
                                    Label::new(format!("Committing in {name}"))
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                ),
                            )
                        },
                    )
                    .when_some(
                        self.opening_context
                            .as_ref()
                            .and_then(|context| context.agent_working_note.clone()),
                        |this, note| {
                            this.child(
                                div()
                                    .debug_selector(|| "commit-modal-agent-working".into())
                                    .child(
                                        Label::new(note)
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .truncate(),
                                    ),
                            )
                        },
                    )
                    .child(self.message_field.clone())
                    .when_some(
                        commit_contents::render(&self.git_panel, self.batch_commit, cx),
                        |this, contents| this.child(contents),
                    )
                    .when(
                        self.git_panel.read(cx).commit_blocked_by_buffer_error(),
                        |this| {
                            this.when_some(
                                self.git_panel.read(cx).commit_buffer_error().cloned(),
                                |this, error| {
                                    this.child(
                                        div()
                                            .debug_selector(|| {
                                                "commit-modal-buffer-error-banner".into()
                                            })
                                            .child(
                                                Banner::new().severity(Severity::Error).child(
                                                    h_flex()
                                                        .min_w_0()
                                                        .gap(px(8.))
                                                        .child(Label::new(error).truncate()),
                                                ),
                                            ),
                                    )
                                },
                            )
                        },
                    )
                    .when_some(self.commit_error.clone(), |this, error| {
                        let workspace = self.git_panel.read(cx).workspace.clone();
                        let output = self
                            .commit_error_output
                            .clone()
                            .unwrap_or_else(|| error.clone());
                        this.child(
                            div()
                                .debug_selector(|| "commit-modal-error-banner".into())
                                .child(
                                    Banner::new().severity(Severity::Error).child(
                                        h_flex()
                                            .min_w_0()
                                            .gap(px(8.))
                                            .child(Label::new(error).truncate())
                                            .child(ButtonLink::action(
                                                "commit-show-log",
                                                "Show Log",
                                                move |_, window, cx| {
                                                    let output = output.clone();
                                                    workspace
                                                        .update(cx, |workspace, cx| {
                                                            crate::git_panel::open_output(
                                                                "commit", workspace, &output,
                                                                window, cx,
                                                            );
                                                        })
                                                        .log_err();
                                                },
                                            )),
                                    ),
                                ),
                        )
                    })
                    .when(self.commit_error.is_none() && title_exceeds_limit, |this| {
                        this.child(Banner::new().severity(Severity::Warning).child(Label::new(
                            format!(
                                "Commit message title exceeds {max_title_length}-character limit."
                            ),
                        )))
                    }),
            )
            .into_any_element()
    }

    /// How many lines the message field gets: the usual count, less when the window is too
    /// short for the dialog at that count, but never less than the minimum.
    fn message_lines(&self, window: &Window, banner_shown: bool, cx: &App) -> usize {
        let preferred = if banner_shown {
            COMMIT_MESSAGE_BANNER_LINES
        } else {
            COMMIT_MESSAGE_LINES
        };
        let line_height = editor_line_height(cx);
        let banner_height = if banner_shown {
            SECTION_GAP + BANNER_PADDING_Y * 2. + window.line_height()
        } else {
            px(0.)
        };
        let preferred_height =
            field_height(preferred, line_height) + BRANCH_ROW_HEIGHT + SECTION_GAP + banner_height;
        let natural = preferred_height + HEADER_HEIGHT + FOOTER_HEIGHT;
        let fitted = available_dialog_height(window);
        if natural <= fitted {
            return preferred;
        }
        let surplus_lines = ((natural - fitted) / line_height).ceil() as usize;
        preferred
            .saturating_sub(surplus_lines)
            .max(COMMIT_MESSAGE_MIN_LINES)
    }
}

fn field_height(lines: usize, line_height: Pixels) -> Pixels {
    FIELD_HEIGHT + line_height * (lines.saturating_sub(1) as f32)
}

/// The editor's line height at the commit message font size, as the editor computes it.
fn editor_line_height(cx: &App) -> Pixels {
    let font_size = ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx);
    (font_size + px(7.)).max(FIELD_LINE_HEIGHT)
}

/// The height `dialog_surface` leaves the dialog in this window: its top offset and the margin
/// below it, whichever binds.
fn available_dialog_height(window: &Window) -> Pixels {
    let viewport = window.viewport_size();
    let margin = ui::SurfaceKind::Dialog.standard().viewport_margin;
    (viewport.height - ui::DIALOG_TOP_OFFSET - margin)
        .min(viewport.height - margin * 2.)
        .max(px(0.))
}
