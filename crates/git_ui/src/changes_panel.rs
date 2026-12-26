use std::ops::Range;

use git::status::FileStatus;
use gpui::{
    Action, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    Pixels, Render, SharedString, Subscription, WeakEntity, Window, actions, px, uniform_list,
};
use project::{
    Project,
    git_store::{GitStoreEvent, Repository, RepositoryEvent, StatusEntry},
};
use ui::{Label, LabelSize, prelude::*};
use workspace::{
    Workspace,
    dock::{DockPosition, Panel, PanelEvent},
};

actions!(
    git_changes_panel,
    [
        /// Shows or focuses the Changes panel.
        ToggleFocus
    ]
);

const PANEL_KEY: &str = "GitChangesPanel";
const PANEL_NAME: &str = "Changes";
const DEFAULT_WIDTH: Pixels = ui::SIDEBAR_WIDTH;
const MIN_WIDTH: Pixels = px(240.);

fn status_letter(status: FileStatus) -> &'static str {
    if status.is_conflicted() {
        "!"
    } else if status.is_untracked() {
        "U"
    } else if status.is_created() {
        "A"
    } else if status.is_deleted() {
        "D"
    } else {
        "M"
    }
}

fn status_color(status: FileStatus) -> Color {
    if status.is_conflicted() {
        Color::Error
    } else if status.is_untracked() || status.is_created() {
        Color::Success
    } else if status.is_deleted() {
        Color::Error
    } else {
        Color::Modified
    }
}

pub struct ChangesPanel {
    project: Entity<Project>,
    workspace: WeakEntity<Workspace>,
    repository: Option<Entity<Repository>>,
    entries: Vec<StatusEntry>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ChangesPanel {
    pub async fn load(
        workspace: WeakEntity<Workspace>,
        mut cx: gpui::AsyncWindowContext,
    ) -> anyhow::Result<Entity<Self>> {
        workspace.update_in(&mut cx, |workspace, window, cx| {
            Self::new(workspace, window, cx)
        })
    }

    pub fn new(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let project = workspace.project().clone();
        let workspace_handle = cx.entity().downgrade();
        let git_store = project.read(cx).git_store().clone();
        cx.new(|cx| {
            let focus_handle = cx.focus_handle();
            let subscription = cx.subscribe_in(
                &git_store,
                window,
                move |this: &mut Self, _git_store, event: &GitStoreEvent, _window, cx| match event {
                    GitStoreEvent::RepositoryUpdated(
                        _,
                        RepositoryEvent::StatusesChanged | RepositoryEvent::HeadChanged,
                        true,
                    )
                    | GitStoreEvent::RepositoryAdded
                    | GitStoreEvent::RepositoryRemoved(_)
                    | GitStoreEvent::ActiveRepositoryChanged(_) => this.refresh(cx),
                    GitStoreEvent::RepositoryUpdated(_, _, _)
                    | GitStoreEvent::GlobalConfigurationUpdated
                    | GitStoreEvent::IndexWriteError(_)
                    | GitStoreEvent::JobsUpdated
                    | GitStoreEvent::ConflictsUpdated
                    | GitStoreEvent::DiffBaseChanged(_)
                    | GitStoreEvent::ConsoleUpdated => {}
                },
            );
            let mut this = Self {
                project,
                workspace: workspace_handle,
                repository: None,
                entries: Vec::new(),
                focus_handle,
                _subscriptions: vec![subscription],
            };
            this.refresh(cx);
            this
        })
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.repository = self.project.read(cx).active_repository(cx);
        self.entries = self
            .repository
            .as_ref()
            .map(|repository| {
                repository
                    .read(cx)
                    .cached_status()
                    .filter(|entry| entry.status.has_changes())
                    .collect()
            })
            .unwrap_or_default();
        cx.notify();
    }

    pub fn entries(&self) -> &[StatusEntry] {
        &self.entries
    }

    fn change_count(&self) -> usize {
        self.entries.len()
    }

    fn render_change_row(&self, entry: &StatusEntry, cx: &mut Context<Self>) -> AnyElement {
        let label = entry.repo_path.as_unix_str().to_string();
        let debug_label = label.clone();
        let badge = status_letter(entry.status);
        let badge_color = status_color(entry.status);
        let hover_color = cx.theme().colors().ghost_element_hover;
        let diff_stat = entry.diff_stat;
        let project_path = self.repository.as_ref().and_then(|repository| {
            repository
                .read(cx)
                .repo_path_to_project_path(&entry.repo_path, cx)
        });
        let workspace = self.workspace.clone();
        h_flex()
            .id(SharedString::from(format!("git-change-{debug_label}")))
            .debug_selector(move || format!("git_changes_entry_{debug_label}"))
            .w_full()
            .px_1()
            .py_0p5()
            .gap_2()
            .rounded_sm()
            .cursor_pointer()
            .hover(move |style| style.bg(hover_color))
            .on_click(move |_, window, cx| {
                let Some(project_path) = project_path.clone() else {
                    return;
                };
                workspace
                    .update(cx, |workspace, cx| {
                        crate::project_diff::ProjectDiff::deploy_at_project_path(
                            workspace,
                            project_path,
                            window,
                            cx,
                        );
                    })
                    .ok();
            })
            .child(Label::new(badge).size(LabelSize::XSmall).color(badge_color))
            .child(Label::new(label).size(LabelSize::Small).truncate())
            .when_some(diff_stat, |row, stat| {
                row.child(
                    h_flex()
                        .ml_auto()
                        .gap_1()
                        .child(
                            Label::new(format!("+{}", stat.added))
                                .size(LabelSize::XSmall)
                                .color(Color::Success),
                        )
                        .child(
                            Label::new(format!("-{}", stat.deleted))
                                .size(LabelSize::XSmall)
                                .color(Color::Error),
                        ),
                )
            })
            .into_any_element()
    }
}

impl Focusable for ChangesPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<PanelEvent> for ChangesPanel {}

impl Render for ChangesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let border_color = cx.theme().colors().border_variant;
        let panel_background = cx.theme().colors().panel_background;
        let header = h_flex()
            .px_2()
            .py_1()
            .gap_2()
            .border_b_1()
            .border_color(border_color)
            .child(
                Label::new("Changes")
                    .size(LabelSize::Small)
                    .weight(gpui::FontWeight::SEMIBOLD),
            )
            .child(
                Label::new(self.change_count().to_string())
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            );
        let body = if self.entries.is_empty() {
            div()
                .p_3()
                .child(
                    Label::new("No uncommitted changes")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element()
        } else {
            uniform_list(
                "git-changes-body",
                self.entries.len(),
                cx.processor(|this, range: Range<usize>, _window, cx| {
                    this.entries
                        .get(range)
                        .unwrap_or_default()
                        .iter()
                        .map(|entry| div().pb_px().child(this.render_change_row(entry, cx)))
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h_0()
            .p_1()
            .into_any_element()
        };
        v_flex()
            .key_context("GitChangesPanel")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(panel_background)
            .child(header)
            .child(body)
    }
}

impl Panel for ChangesPanel {
    fn persistent_name() -> &'static str {
        PANEL_NAME
    }

    fn panel_key() -> &'static str {
        PANEL_KEY
    }

    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        DockPosition::Left
    }

    fn position_is_valid(&self, _position: DockPosition) -> bool {
        true
    }

    fn set_position(
        &mut self,
        _position: DockPosition,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn default_size(&self, _window: &Window, _cx: &App) -> Pixels {
        DEFAULT_WIDTH
    }

    fn min_size(&self, _window: &Window, _cx: &App) -> Option<Pixels> {
        Some(MIN_WIDTH)
    }

    fn icon(&self, _window: &Window, _cx: &App) -> Option<ui::IconName> {
        Some(ui::IconName::FileDiff)
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some(PANEL_NAME)
    }

    fn icon_label(&self, _window: &Window, _cx: &App) -> Option<String> {
        let count = self.change_count();
        (count > 0).then(|| count.to_string())
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn activation_priority(&self) -> u32 {
        3
    }
}

pub fn register(workspace: &mut Workspace) {
    workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
        workspace.toggle_panel_focus::<ChangesPanel>(window, cx);
    });
}

#[cfg(test)]
mod deep_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_letters_distinguish_change_kinds() {
        let untracked = FileStatus::Untracked;
        assert_eq!(status_letter(untracked), "U");
        assert_ne!(
            status_letter(untracked),
            status_letter(FileStatus::Tracked(git::status::TrackedStatus {
                index_status: git::status::StatusCode::Modified,
                worktree_status: git::status::StatusCode::Unmodified,
            }))
        );
    }
}
