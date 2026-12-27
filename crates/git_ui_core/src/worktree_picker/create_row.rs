use super::*;
use project::project_settings::ProjectSettings;
use settings::Settings as _;

impl WorktreePickerDelegate {
    /// What "Create Now" does with a create row, which the row does not show otherwise: it never
    /// makes a branch, and it picks the folder itself.
    pub(super) fn create_now_outcome(&self, name: Option<&str>, cx: &App) -> SharedString {
        let project = self.project.read(cx);
        let path = name
            .filter(|_| !self.has_multiple_repositories)
            .zip(project.active_repository(cx))
            .and_then(|(name, repository)| {
                let setting = &ProjectSettings::get_global(cx).git.worktree_directory;
                repository
                    .read(cx)
                    .path_for_new_linked_worktree(name, setting)
                    .log_err()
            });
        let folder = match path {
            Some(path) => path.compact().display().to_string(),
            None => "in a new folder".to_string(),
        };
        format!("Create Now: detached HEAD, no new branch · {folder}").into()
    }
}

pub(super) fn create_new_list_item(
    id: SharedString,
    label: SharedString,
    disabled_tooltip: Option<SharedString>,
    outcome: SharedString,
    selected: bool,
) -> AnyElement {
    let is_disabled = disabled_tooltip.is_some();

    ListItem::new(id)
        .inset(true)
        .spacing(ListItemSpacing::Sparse)
        .toggle_state(selected)
        .disabled(is_disabled)
        .child(
            h_flex()
                .w_full()
                .gap(px(8.))
                .child(
                    Icon::new(IconName::Plus)
                        .map(|this| {
                            if is_disabled {
                                this.color(Color::Disabled)
                            } else {
                                this.color(Color::Muted)
                            }
                        })
                        .size(IconSize::Small),
                )
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .child(
                            Label::new(label).when(is_disabled, |this| this.color(Color::Disabled)),
                        )
                        .when(!is_disabled, |this| {
                            let selector = outcome.clone();
                            this.child(
                                div()
                                    .debug_selector(move || {
                                        format!("worktree-create-outcome: {selector}")
                                    })
                                    .child(
                                        Label::new(outcome)
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .truncate_start(),
                                    ),
                            )
                        }),
                ),
        )
        .when_some(disabled_tooltip, |this, reason| {
            this.tooltip(Tooltip::text(reason))
        })
        .into_any_element()
}
