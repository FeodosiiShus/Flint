use super::*;
use gpui::{AnyElement, ClickEvent, Context, IntoElement, Render, Window};
use ui::{
    Button, ButtonLink, ButtonSize, ButtonStyle, DropdownMenu, GLASS_RADIUS_MEDIUM, Spinner,
    ToggleButtonGroup, ToggleButtonGroupSize, ToggleButtonSimple, Tooltip, danger_color,
    flat_card_fill,
};

impl NewWorktreeForm {
    fn render_repository_menu(&self, _cx: &mut Context<Self>) -> AnyElement {
        let label: SharedString = self
            .repository
            .as_ref()
            .map(|repository| repository.name.clone())
            .unwrap_or_else(|| SharedString::new_static("Choose a repository"));
        let tooltip: SharedString = self
            .repository
            .as_ref()
            .map(|repository| {
                repository
                    .work_directory
                    .compact()
                    .to_string_lossy()
                    .to_string()
            })
            .unwrap_or_default()
            .into();
        DropdownMenu::new(
            "new-worktree-repository",
            label,
            self.repository_menu.clone(),
        )
        .full_width(true)
        .trigger_tooltip(Tooltip::text(tooltip))
        .into_any_element()
    }

    fn move_branch_selection(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let step = if down { 1isize } else { -1 };
        self.branch_list.update(cx, |picker, cx| {
            let count = picker.delegate.match_count();
            if count == 0 {
                return;
            }
            let current = picker.delegate.selected_index();
            let next = ((current as isize + step + count as isize) % count as isize) as usize;
            picker.set_selected_index(next, None, true, window, cx);
            cx.notify();
        });
        self.take_list_choice(window, cx);
    }

    fn branch_filter_field(&self, cx: &mut Context<Self>) -> Div {
        div()
            .debug_selector(|| "worktree-branch-filter".into())
            .w_full()
            .child(self.branch_filter.clone())
            .on_action(cx.listener(|this, _: &menu::SelectNext, window, cx| {
                this.move_branch_selection(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, window, cx| {
                this.move_branch_selection(false, window, cx)
            }))
    }

    fn render_branch_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let status: Option<(SharedString, Color, bool)> = match &self.refs {
            RefsState::Loading => self.loading.placeholder_visible().then(|| {
                (
                    SharedString::new_static("Loading branches…"),
                    Color::Muted,
                    true,
                )
            }),
            RefsState::Failed(error) => Some((
                format!("Cannot read the branches: {error}").into(),
                Color::Custom(danger_color(cx)),
                false,
            )),
            RefsState::NoRepository => Some((
                SharedString::new_static("Choose a repository"),
                Color::Muted,
                false,
            )),
            RefsState::Loaded(_) => None,
        };
        let well = v_flex()
            .debug_selector(|| "worktree-branch-list".into())
            .w_full()
            .h(BRANCH_LIST_HEIGHT)
            .px(px(4.))
            .py(px(4.))
            .rounded(GLASS_RADIUS_MEDIUM)
            .bg(flat_card_fill(cx))
            .overflow_hidden();
        match status {
            Some((status, color, loading)) => well.child(
                h_flex()
                    .debug_selector(|| "worktree-branches-status".into())
                    .w_full()
                    .min_h(px(28.))
                    .px(px(8.))
                    .gap(px(8.))
                    .min_w_0()
                    .when(loading, |this| {
                        this.child(Spinner::new("worktree-branches-loading"))
                    })
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(status)
                                .color(color)
                                .when(loading, |label| label.truncate()),
                        ),
                    ),
            ),
            None => well.child(self.branch_list.clone()),
        }
        .into_any_element()
    }

    fn name_field_shows_problem(&self, cx: &App) -> bool {
        self.mode == BranchMode::New && self.branch_name_input.read(cx).has_error()
    }

    fn render_branch_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let problem = self
            .shown_branch_problem(cx)
            .filter(|_| self.loaded_refs().is_some() && !self.name_field_shows_problem(cx));
        if let Some(problem) = problem {
            let open_worktree = (self.mode == BranchMode::Existing
                && !self.filter_hides_every_branch(cx))
            .then(|| {
                self.chosen_checkout
                    .as_ref()
                    .filter(|entry| !entry.is_head)
                    .and_then(|entry| entry.checked_out_at.clone())
            })
            .flatten();
            return Some(
                h_flex()
                    .debug_selector(|| "worktree-branch-problem".into())
                    .w_full()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        Label::new(problem)
                            .size(LabelSize::Small)
                            .color(Color::Custom(danger_color(cx))),
                    )
                    .when(open_worktree.is_some(), |this| {
                        this.child(
                            ButtonLink::action(
                                "new-worktree-open-existing",
                                "Open Worktree",
                                cx.listener(|this, _, _, cx| this.open_checked_out_worktree(cx)),
                            )
                            .label_size(LabelSize::Small),
                        )
                    })
                    .into_any_element(),
            );
        }
        self.branch_notice()
            .filter(|_| !self.filter_hides_every_branch(cx))
            .map(|notice| {
                Label::new(notice)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .into_any_element()
            })
    }

    fn render_location_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let preview = self.worktree_path(cx);
        let problem = self.shown_location_problem(cx);
        let folder_field = div()
            .debug_selector(|| "new-worktree-folder".into())
            .w(px(200.))
            .flex_none()
            .child(self.tab_stop(
                FormField::Folder,
                div().w_full().child(self.folder_name_input.clone()),
                cx,
            ));
        let location_field = h_flex()
            .flex_1()
            .min_w(px(260.))
            .gap(px(8.))
            .items_end()
            .child(
                div()
                    .debug_selector(|| "new-worktree-location".into())
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.tab_stop(
                        FormField::Location,
                        div().w_full().child(self.location_input.clone()),
                        cx,
                    )),
            )
            .child(
                div()
                    .debug_selector(|| "new-worktree-browse".into())
                    .flex_none()
                    .child(
                        Button::new("new-worktree-browse", "Browse…")
                            .size(ButtonSize::Medium)
                            .style(ButtonStyle::Secondary)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.browse_for_location(window, cx)
                            })),
                    ),
            );
        let status = match (problem, preview) {
            (Some(problem), _) => Label::new(problem)
                .size(LabelSize::Small)
                .color(Color::Custom(danger_color(cx)))
                .into_any_element(),
            (None, Some(path)) => h_flex()
                .w_full()
                .gap(px(6.))
                .min_w_0()
                .child(
                    Icon::new(IconName::GitWorktree)
                        .size(IconSize::XSmall)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(path.compact().to_string_lossy().to_string())
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .truncate_start(),
                )
                .into_any_element(),
            (None, None) => div().into_any_element(),
        };
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(px(12.))
                    .items_end()
                    .child(folder_field)
                    .child(location_field),
            )
            .child(status)
            .into_any_element()
    }

    pub(super) fn shown_branch_problem_for_submit(&self, cx: &App) -> Option<String> {
        if self.mode == BranchMode::New
            && self.branch_name_editor.read(cx).text(cx).trim().is_empty()
        {
            return self
                .branch_name_input
                .read(cx)
                .has_error()
                .then_some("Specify name for the new branch".to_string());
        }
        self.branch_problem(cx)
    }

    pub fn reject_submit(&mut self, problem: &str, cx: &mut Context<Self>) {
        if self.mode == BranchMode::New
            && self.branch_name_editor.read(cx).text(cx).trim().is_empty()
            && problem == "Specify name for the new branch"
        {
            self.branch_name_input.update(cx, |field, cx| {
                field.set_error(
                    Some(SharedString::new_static("Specify name for the new branch")),
                    cx,
                );
            });
        }
        cx.notify();
    }

    pub(super) fn branch_name_edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.branch_name_input.update(cx, |field, cx| {
            field.set_error(None::<SharedString>, cx);
        });
        self.follow_branch_with_folder_name(window, cx);
        cx.notify();
    }

    pub(super) fn resolve_prefilled_branch_name(
        &mut self,
        prefill: &NewWorktreePrefill,
        refs: &LoadedRefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(prefilled) = prefill.branch_name.as_deref() else {
            return;
        };
        if self.mode != BranchMode::New || self.branch_name_editor.read(cx).text(cx) != prefilled {
            return;
        }
        let unique = refs.unique_branch_name(prefilled);
        if unique == prefilled {
            return;
        }
        self.branch_name_input.update(cx, |field, cx| {
            field.set_text(&unique, window, cx);
        });
    }

    pub fn problem_focus_handle(&self, problem: &str, cx: &App) -> FocusHandle {
        if self.shown_location_problem(cx).as_deref() == Some(problem) {
            if folder_name_problem(&self.folder_name(cx)).as_deref() == Some(problem) {
                return self.folder_name_input.focus_handle(cx);
            }
            return self.location_input.focus_handle(cx);
        }
        if self.shown_branch_problem(cx).as_deref() == Some(problem) {
            return self.branch_name_input.focus_handle(cx);
        }
        self.focus_handle(cx)
    }

    pub fn refusal_cleared(
        &self,
        refused: &Result<NewWorktreeRequest, String>,
        request: &Result<NewWorktreeRequest, String>,
        cx: &App,
    ) -> bool {
        match refused {
            Ok(_) => refused != request,
            Err(problem) => {
                self.shown_branch_problem(cx).as_deref() != Some(problem)
                    && self.shown_location_problem(cx).as_deref() != Some(problem)
            }
        }
    }
}

impl LoadedRefs {
    pub(super) fn unique_branch_name(&self, base: &str) -> String {
        if !is_valid_branch_name(base) || new_branch_problem(base, self).is_none() {
            return base.to_string();
        }
        for suffix in 2..1000 {
            let candidate = format!("{base}-{suffix}");
            if new_branch_problem(&candidate, self).is_none() {
                return candidate;
            }
        }
        base.to_string()
    }
}

impl Render for NewWorktreeForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode_toggle = ToggleButtonGroup::single_row(
            "new-worktree-branch-mode",
            [
                ToggleButtonSimple::new(
                    "New Branch",
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.set_mode(BranchMode::New, window, cx)
                    }),
                ),
                ToggleButtonSimple::new(
                    "Existing Branch",
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.set_mode(BranchMode::Existing, window, cx)
                    }),
                ),
            ],
        )
        .size(ToggleButtonGroupSize::Medium)
        .label_size(LabelSize::Default)
        .auto_width()
        .selected_index(match self.mode {
            BranchMode::New => 0,
            BranchMode::Existing => 1,
        });
        let list_label = match self.mode {
            BranchMode::New => "Based on",
            BranchMode::Existing => "Check out",
        };
        let branch_list = self.render_branch_list(cx);
        let branch_hint = self.render_branch_hint(cx);
        v_flex()
            .key_context("NewWorktreeForm")
            .w_full()
            .gap(px(12.))
            .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
                if !this.branch_list_focused(window, cx) {
                    this.submit(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &menu::SecondaryConfirm, window, cx| {
                if !this.branch_list_focused(window, cx) {
                    this.submit(true, cx);
                }
            }))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(px(12.))
                    .items_end()
                    .child(
                        v_flex()
                            .debug_selector(|| "new-worktree-repository-field".into())
                            .flex_1()
                            .min_w(px(220.))
                            .gap(px(4.))
                            .child(Label::new("Repository"))
                            .child(self.render_repository_menu(cx)),
                    )
                    .child(
                        v_flex()
                            .debug_selector(|| "new-worktree-mode-field".into())
                            .flex_none()
                            .gap(px(4.))
                            .child(Label::new("Branch"))
                            .child(mode_toggle),
                    ),
            )
            .when(self.mode == BranchMode::New, |this| {
                this.child(self.tab_stop(
                    FormField::Name,
                    div().w_full().child(self.branch_name_input.clone()),
                    cx,
                ))
            })
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(8.))
                            .child(
                                v_flex()
                                    .w_full()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .debug_selector(move || {
                                                format!("new-worktree-label-{list_label}")
                                            })
                                            .child(Label::new(list_label)),
                                    )
                                    .child(self.branch_filter_field(cx)),
                            )
                            .child(branch_list),
                    )
                    .children(branch_hint),
            )
            .child(self.render_location_section(cx))
    }
}
