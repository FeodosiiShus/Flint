use std::ops::Range;

use git::{repository::RepoPath, status::FileStatus};
use gpui::{
    Action, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    Pixels, Render, SharedString, Subscription, WeakEntity, Window, actions, px, uniform_list,
};
use menu::{Confirm, SelectNext, SelectPrevious};
use project::{
    Project, ProjectPath,
    git_store::{GitStoreEvent, Repository, RepositoryEvent, StatusEntry},
};
use ui::{EmptyState, ListItem, Spinner, Tooltip, prelude::*};
use util::ResultExt as _;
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
const ROW_HEIGHT: Pixels = px(24.);
const STATUS_WIDTH: Pixels = px(12.);
const TEXT_INSET: Pixels = px(8.);
/// The longest tail of a path that still says where a file is without crowding its name.
const MAX_FOLDER_LENGTH: usize = 20;

/// The last two folders of the path, or only the last one when two are too long.
fn folder_label(parent: &str) -> &str {
    let mut separators = parent.rmatch_indices('/').map(|(index, _)| index);
    let Some(last) = separators.next() else {
        return parent;
    };
    let two = separators
        .next()
        .map_or(parent, |index| &parent[index + 1..]);
    if two.len() <= MAX_FOLDER_LENGTH {
        two
    } else {
        &parent[last + 1..]
    }
}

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
        Color::Deleted
    } else {
        Color::Modified
    }
}

fn added_label(count: u32) -> Label {
    Label::new(format!("+{count}"))
        .size(LabelSize::Small)
        .color(Color::Created)
        .flex_none()
}

fn deleted_label(count: u32) -> Label {
    Label::new(format!("\u{2212}{count}"))
        .size(LabelSize::Small)
        .color(Color::Deleted)
        .flex_none()
}

/// Conflicts first and deletions last. Between them project files come before those in dot
/// folders, and a file comes before its companions: `button.tsx`, then `button.module.css`.
fn list_order(entry: &StatusEntry) -> (u8, bool, &str, usize, &str) {
    let path = entry.repo_path.as_unix_str();
    let (parent, file_name) = path.rsplit_once('/').unwrap_or(("", path));
    let rank = if entry.status.is_conflicted() {
        0
    } else if entry.status.is_deleted() {
        2
    } else {
        1
    };
    let is_hidden = parent.split('/').any(|folder| folder.starts_with('.'));
    let suffixes = file_name.matches('.').count();
    (rank, is_hidden, parent, suffixes, file_name)
}

pub struct ChangesPanel {
    project: Entity<Project>,
    workspace: WeakEntity<Workspace>,
    repository: Option<Entity<Repository>>,
    entries: Vec<StatusEntry>,
    added: u32,
    deleted: u32,
    selected: Option<RepoPath>,
    loading: bool,
    scan_error: Option<SharedString>,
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
        let workspace_entity = cx.entity();
        cx.new(|cx| {
            let focus_handle = cx.focus_handle();
            let subscription = cx.subscribe_in(
                &git_store,
                window,
                move |this: &mut Self, _git_store, event: &GitStoreEvent, _window, cx| match event {
                    GitStoreEvent::RepositoryUpdated(
                        _,
                        RepositoryEvent::StatusesChanged
                        | RepositoryEvent::HeadChanged
                        | RepositoryEvent::ScanCompleted,
                        true,
                    )
                    | GitStoreEvent::RepositoryAdded
                    | GitStoreEvent::RepositoryRemoved(_)
                    | GitStoreEvent::ActiveRepositoryChanged(_) => this.refresh(cx),
                    GitStoreEvent::RepositoryUpdated(
                        _,
                        RepositoryEvent::ScanError(error),
                        true,
                    ) => {
                        this.scan_error = error.clone().map(SharedString::from);
                        this.refresh(cx);
                    }
                    GitStoreEvent::RepositoryUpdated(_, _, _)
                    | GitStoreEvent::GlobalConfigurationUpdated
                    | GitStoreEvent::JobsUpdated
                    | GitStoreEvent::ConflictsUpdated
                    | GitStoreEvent::DiffBaseChanged(_)
                    | GitStoreEvent::ConsoleUpdated
                    | GitStoreEvent::IndexWriteError(_) => {}
                },
            );
            let active_item_subscription = cx.subscribe_in(
                &workspace_entity,
                window,
                |this: &mut Self, workspace, event: &workspace::Event, _window, cx| {
                    if let workspace::Event::ActiveItemChanged = event {
                        let project_path = workspace
                            .read(cx)
                            .active_item(cx)
                            .and_then(|item| item.project_path(cx));
                        if let Some(project_path) = project_path {
                            this.select_project_path(&project_path, cx);
                        }
                    }
                },
            );
            let mut this = Self {
                project,
                workspace: workspace_handle,
                repository: None,
                entries: Vec::new(),
                added: 0,
                deleted: 0,
                selected: None,
                loading: false,
                scan_error: None,
                focus_handle,
                _subscriptions: vec![subscription, active_item_subscription],
            };
            this.refresh(cx);
            this
        })
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let repository = self.project.read(cx).active_repository(cx);
        let replaced = self.repository.as_ref().is_some_and(|previous| {
            repository.as_ref().map(Entity::entity_id) != Some(previous.entity_id())
        });
        if replaced {
            self.scan_error = None;
        }
        self.repository = repository;
        self.loading = self.scan_error.is_none()
            && self
                .repository
                .as_ref()
                .is_some_and(|repository| repository.read(cx).scan_id < 2);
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
        self.entries
            .sort_by(|first, second| list_order(first).cmp(&list_order(second)));
        (self.added, self.deleted) = self
            .entries
            .iter()
            .filter_map(|entry| entry.diff_stat)
            .fold((0, 0), |(added, deleted), stat| {
                (added + stat.added, deleted + stat.deleted)
            });
        cx.notify();
    }

    fn select_project_path(&mut self, project_path: &ProjectPath, cx: &mut Context<Self>) {
        let Some(repo_path) = self.repository.as_ref().and_then(|repository| {
            repository
                .read(cx)
                .project_path_to_repo_path(project_path, cx)
        }) else {
            return;
        };
        if self.selected.as_ref() != Some(&repo_path) {
            self.selected = Some(repo_path);
            cx.notify();
        }
    }

    pub fn entries(&self) -> &[StatusEntry] {
        &self.entries
    }

    /// The added and deleted lines the summary shows.
    #[cfg(test)]
    pub(crate) fn line_totals(&self) -> (u32, u32) {
        (self.added, self.deleted)
    }

    fn change_count(&self) -> usize {
        self.entries.len()
    }

    fn select_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(index) {
            self.selected = Some(entry.repo_path.clone());
            cx.notify();
        }
    }

    fn move_selection(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        let current = self.selected.as_ref().and_then(|selected| {
            self.entries
                .iter()
                .position(|entry| &entry.repo_path == selected)
        });
        let next = match (current, forward) {
            (None, true) => 0,
            (None, false) => self.entries.len() - 1,
            (Some(index), true) => (index + 1).min(self.entries.len() - 1),
            (Some(index), false) => index.saturating_sub(1),
        };
        self.select_row(next, cx);
    }

    fn confirm_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo_path) = self.selected.clone() else {
            return;
        };
        let project_path = self.repository.as_ref().and_then(|repository| {
            repository
                .read(cx)
                .repo_path_to_project_path(&repo_path, cx)
        });
        let Some(project_path) = project_path else {
            return;
        };
        self.workspace
            .update(cx, |workspace, cx| {
                crate::project_diff::ProjectDiff::deploy_at_project_path(
                    workspace,
                    project_path,
                    window,
                    cx,
                );
            })
            .log_err();
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.clone() else {
            return;
        };
        self.scan_error = None;
        self.loading = true;
        repository.update(cx, |repository, cx| repository.rescan(cx));
        cx.spawn(async move |this, cx| {
            let barrier = repository.update(cx, |repository, _| repository.barrier());
            barrier.await.ok();
            this.update(cx, |this, cx| this.refresh(cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn render_summary(&self, cx: &App) -> impl IntoElement {
        // Quieter than the rows below it in dark themes.
        let count_color = if cx.theme().appearance().is_light() {
            Color::Muted
        } else {
            Color::Placeholder
        };
        let count = self.change_count();
        let files = if count == 1 { "file" } else { "files" };
        h_flex()
            .debug_selector(|| "git_changes_summary".into())
            .flex_none()
            .h(ROW_HEIGHT)
            .px(ui::SIDEBAR_INSET + TEXT_INSET)
            .gap(px(8.))
            .overflow_hidden()
            .whitespace_nowrap()
            .child(
                Label::new(format!("{count} {files}"))
                    .size(LabelSize::Small)
                    .color(count_color),
            )
            .child(added_label(self.added))
            .child(deleted_label(self.deleted))
    }

    fn render_change_row(
        &self,
        entry: &StatusEntry,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let full_path = entry.repo_path.as_unix_str();
        let (parent, file_name) = full_path.rsplit_once('/').unwrap_or(("", full_path));
        let folder = folder_label(parent).to_string();
        let full_path = SharedString::from(full_path.to_string());
        let debug_label = full_path.clone();
        let diff_stat = entry.diff_stat;
        let repo_path = entry.repo_path.clone();
        let is_selected = self.selected.as_ref() == Some(&repo_path);
        let name_color = if is_selected {
            Color::Custom(ui::strong_text(cx))
        } else {
            Color::Default
        };
        let project_path = self.repository.as_ref().and_then(|repository| {
            repository
                .read(cx)
                .repo_path_to_project_path(&entry.repo_path, cx)
        });
        let workspace = self.workspace.clone();
        let row_id = SharedString::from(format!("git-change-{full_path}"));
        let row = ListItem::dense(row_id)
            .gap(px(6.))
            .toggle_state(is_selected)
            .focused(is_selected && self.focus_handle.is_focused(window))
            .tooltip(Tooltip::text(full_path))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected = Some(repo_path.clone());
                cx.notify();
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
                    .log_err();
            }))
            .start_slot(
                h_flex().flex_none().w(STATUS_WIDTH).justify_center().child(
                    Label::new(status_letter(entry.status))
                        .size(LabelSize::Small)
                        .color(status_color(entry.status)),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(
                        div().min_w_0().child(
                            Label::new(file_name.to_string())
                                .color(name_color)
                                .truncate(),
                        ),
                    )
                    .when(!folder.is_empty(), |this| {
                        this.child(
                            // Gives way long before the name does.
                            div().min_w_0().map(|mut this| {
                                this.style().flex_shrink = Some(1000.);
                                this.child(
                                    Label::new(folder)
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder)
                                        .truncate(),
                                )
                            }),
                        )
                    }),
            )
            .when_some(diff_stat, |row, stat| {
                row.end_slot(
                    h_flex()
                        .flex_none()
                        .gap(px(6.))
                        .when(stat.added > 0, |this| this.child(added_label(stat.added)))
                        .when(stat.deleted > 0, |this| {
                            this.child(deleted_label(stat.deleted))
                        }),
                )
            });
        div()
            .debug_selector(move || format!("git_changes_entry_{debug_label}"))
            .w_full()
            .child(row)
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
        let body = if let Some(error) = self.scan_error.clone() {
            let panel = cx.entity().downgrade();
            EmptyState::new(IconName::Warning, "Couldn\u{2019}t read the changes")
                .detail(error)
                .error(move |_, _, cx| {
                    panel.update(cx, |panel, cx| panel.retry(cx)).ok();
                })
                .into_any_element()
        } else if self.loading {
            v_flex()
                .debug_selector(|| "git-changes-loading-view".into())
                .flex_1()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(Spinner::new("git-changes-loading"))
                .child(Label::new("Loading changes\u{2026}").color(Color::Placeholder))
                .into_any_element()
        } else if self.entries.is_empty() {
            let empty = if self.repository.is_none() {
                EmptyState::new(IconName::GitBranch, "No Git repository")
                    .detail("This project isn\u{2019}t under version control.")
                    .action(
                        Button::new("initialize-repository", "Initialize Repository")
                            .size(ButtonSize::Medium)
                            .style(ButtonStyle::Secondary)
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(git::Init), cx);
                            }),
                    )
            } else {
                EmptyState::new(IconName::Check, "No uncommitted changes")
            };
            v_flex().flex_1().min_h_0().child(empty).into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .child(self.render_summary(cx))
                .child(
                    uniform_list(
                        "git-changes-body",
                        self.entries.len(),
                        cx.processor(|this, range: Range<usize>, window, cx| {
                            this.entries
                                .get(range)
                                .unwrap_or_default()
                                .iter()
                                .map(|entry| this.render_change_row(entry, window, cx))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .flex_1()
                    .min_h_0(),
                )
                .into_any_element()
        };
        v_flex()
            .key_context("GitChangesPanel")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(true, cx)))
            .on_action(
                cx.listener(|this, _: &SelectPrevious, _, cx| this.move_selection(false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Confirm, window, cx| this.confirm_selected(window, cx)),
            )
            .size_full()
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

    fn position_is_valid(&self, position: DockPosition) -> bool {
        position == DockPosition::Left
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
    fn the_list_is_ordered_as_designed() {
        use git::status::StatusCode::{Added, Deleted, Modified};
        let entry = |path: &str, status_code: git::status::StatusCode| StatusEntry {
            repo_path: RepoPath::new(path).expect("a relative path"),
            status: FileStatus::Tracked(git::status::TrackedStatus {
                index_status: status_code,
                worktree_status: git::status::StatusCode::Unmodified,
            }),
            diff_stat: None,
            staged_diff_stat: None,
            unstaged_diff_stat: None,
        };
        let mut entries = [
            entry(".agents/references/variables.md", Modified),
            entry("packages/ui/src/button.module.css", Modified),
            entry("packages/ui/src/button.test.tsx", Added),
            entry("packages/ui/src/button.tsx", Modified),
            entry("packages/ui/src/old-button.css", Deleted),
        ];
        entries.sort_by(|first, second| list_order(first).cmp(&list_order(second)));
        let names = entries
            .iter()
            .filter_map(|entry| entry.repo_path.as_unix_str().rsplit('/').next())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "button.tsx",
                "button.module.css",
                "button.test.tsx",
                "variables.md",
                "old-button.css"
            ]
        );
    }

    #[test]
    fn folder_labels_keep_at_most_two_short_folders() {
        assert_eq!(folder_label(""), "");
        assert_eq!(folder_label("src"), "src");
        assert_eq!(folder_label("packages/ui/src"), "ui/src");
        assert_eq!(
            folder_label(".agents/skills/css-best-practices/references"),
            "references"
        );
    }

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
