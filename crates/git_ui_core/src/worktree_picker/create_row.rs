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
    let tooltip = disabled_tooltip.unwrap_or(outcome);
    let row_selector = id.clone();

    let item = ListItem::new(id)
        .popup_row_style(ui::PopupRowStyle::Picker)
        .inset(true)
        .spacing(ListItemSpacing::Dense)
        .toggle_state(selected)
        .disabled(is_disabled)
        .start_slot(
            Icon::new(IconName::Plus)
                .map(|this| {
                    if is_disabled {
                        this.color(Color::Disabled)
                    } else {
                        this.color(Color::Muted)
                    }
                })
                .size(IconSize::Medium),
        )
        .child(
            v_flex()
                .debug_selector(|| "worktree-create-label".into())
                .w_full()
                .min_w_0()
                .child(
                    Label::new(label)
                        .truncate()
                        .when(is_disabled, |this| this.color(Color::Disabled)),
                ),
        )
        .tooltip(Tooltip::element(move |_, _| {
            let text = tooltip.clone();
            let selector = tooltip.clone();
            div()
                .debug_selector(move || format!("worktree-create-outcome: {selector}"))
                .child(Label::new(text))
                .into_any_element()
        }));

    div()
        .debug_selector(move || format!("worktree-create-row: {row_selector}"))
        .child(item)
        .into_any_element()
}
