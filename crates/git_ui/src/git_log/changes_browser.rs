#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1711 lines")
)]
mod model;

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use collections::{HashMap, HashSet};
use file_icons::FileIcons;
use git::Oid;
use git::repository::{CommitData, RepoPath};
use git::status::{TreeDiff, TreeDiffStatus};
use gpui::{
    Anchor, AnyElement, AnyWindowHandle, App, AsyncApp, Context, DismissEvent, Entity,
    EventEmitter, FocusHandle, Focusable, MouseButton, MouseDownEvent, Pixels, Point,
    ScrollStrategy, ScrollWheelEvent, SharedString, Subscription, Task, UniformListScrollHandle,
    WeakEntity, Window, actions, anchored, deferred, px, uniform_list,
};
use project::git_store::{CommitDataState, Repository};
use ui::{ContextMenu, IconButton, IconButtonShape, LoadingGate, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;
use workspace::Workspace;

use self::model::{
    Change, ChangeKind, ChangesData, ChangesState, CommitChanges, NodeKind, StatusAction, TreeNode,
    TreeRow, affected_paths, all_container_ids, ancestors_of, build_tree, changes_state,
    default_expanded, find_node, flatten, ids_of_changes, ids_of_path, merge_parent_changes,
    parent_label, status_text,
};
use super::properties::{LogAppProperties, LogTabProperties};
use crate::commit_view::CommitView;

actions!(
    git_log_changes,
    [
        ShowDiff,
        ShowHistory,
        ExpandAll,
        CollapseAll,
        ToggleGroupByDirectory
    ]
);

const KEY_CONTEXT: &str = "GitLogChanges";
const TREE_KEY_CONTEXT: &str = "GitLogChangesTree menu";
const EMPTY_TREE_SHA: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const ROW_HEIGHT: Pixels = px(24.);
const TREE_LEFT_INSET: Pixels = px(12.);
const TREE_INDENT: Pixels = px(18.);
const RENDERER_INSET: Pixels = px(3.);
const ICON_TEXT_GAP: Pixels = px(2.);
const TOOLBAR_BUTTON_SIZE: Pixels = px(22.);
const TOOLBAR_HORIZONTAL_INSET: Pixels = px(7.);
const DEFAULT_TOOLBAR_HEIGHT: Pixels = px(40.);
const STATUS_LINE_GAP: Pixels = px(2.);
const SELECTION_INSET: Pixels = px(4.);
const SELECTION_RADIUS: Pixels = px(6.);
const INACTIVE_SELECTION_OPACITY: f32 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChangesBrowserEvent {
    TabPropertiesChanged(LogTabProperties),
    AppPropertiesChanged(LogAppProperties),
}

/// What the user asked for a file whose commits were still being read.
struct AfterLoad {
    path: Option<RepoPath>,
    window: AnyWindowHandle,
    action: fn(&mut ChangesBrowser, &mut Window, &mut Context<ChangesBrowser>),
}

pub(crate) struct ChangesBrowser {
    workspace: WeakEntity<Workspace>,
    repository: Option<Entity<Repository>>,
    commits: Vec<Oid>,
    loaded: Vec<CommitChanges>,
    parent_labels: HashMap<Oid, SharedString>,
    range_base: Option<String>,
    app_properties: LogAppProperties,
    tab_properties: LogTabProperties,
    show_anyway: bool,
    toolbar_height: Pixels,
    focus_handle: FocusHandle,
    scroll_handle: UniformListScrollHandle,
    state: ChangesState,
    tree: Vec<TreeNode>,
    rows: Vec<TreeRow>,
    expanded: HashSet<SharedString>,
    selection: Vec<SharedString>,
    selection_anchor: Option<SharedString>,
    loading: LoadingGate,
    after_load: Option<AfterLoad>,
    _load_task: Task<()>,
    context_menu: Option<(Entity<ContextMenu>, Point<Pixels>, Subscription)>,
}

impl ChangesBrowser {
    pub(crate) fn new(
        workspace: WeakEntity<Workspace>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            workspace,
            repository: None,
            commits: Vec::new(),
            loaded: Vec::new(),
            parent_labels: HashMap::default(),
            range_base: None,
            app_properties: LogAppProperties::default(),
            tab_properties: LogTabProperties::default(),
            show_anyway: false,
            toolbar_height: DEFAULT_TOOLBAR_HEIGHT,
            focus_handle: cx.focus_handle(),
            scroll_handle: UniformListScrollHandle::new(),
            state: ChangesState::Changes(ChangesData::default()),
            tree: Vec::new(),
            rows: Vec::new(),
            expanded: HashSet::default(),
            selection: Vec::new(),
            selection_anchor: None,
            loading: LoadingGate::new(),
            after_load: None,
            _load_task: Task::ready(()),
            context_menu: None,
        }
    }

    pub(crate) fn set_commits(
        &mut self,
        repository: Option<Entity<Repository>>,
        commits: Vec<Oid>,
        cx: &mut Context<Self>,
    ) {
        let same_repository = match (&self.repository, &repository) {
            (Some(current), Some(new)) => current == new,
            (None, None) => true,
            _ => false,
        };
        if same_repository && self.commits == commits && !matches!(self.state, ChangesState::Error)
        {
            return;
        }
        self.repository = repository;
        self.commits = commits;
        self.show_anyway = false;
        if !same_repository {
            self.clear(ChangesState::Empty, cx);
        }
        self.load(cx);
    }

    fn clear(&mut self, state: ChangesState, cx: &mut Context<Self>) {
        self.loaded.clear();
        self.parent_labels.clear();
        self.range_base = None;
        self.state = state;
        self.rebuild(true, cx);
    }

    pub(crate) fn set_properties(
        &mut self,
        app_properties: LogAppProperties,
        tab_properties: LogTabProperties,
        cx: &mut Context<Self>,
    ) {
        let grouping_changed = app_properties.changes_group_by_directory
            != self.app_properties.changes_group_by_directory;
        let tree_changed = app_properties.show_changes_from_parents
            != self.app_properties.show_changes_from_parents
            || tab_properties.show_only_affected_changes
                != self.tab_properties.show_only_affected_changes
            || tab_properties.filters.paths != self.tab_properties.filters.paths;
        let selected = self.selected_changes();
        self.app_properties = app_properties;
        self.tab_properties = tab_properties;
        if tree_changed {
            self.rebuild(true, cx);
        } else if grouping_changed {
            self.regroup(selected, cx);
        } else {
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn commits(&self) -> &[Oid] {
        &self.commits
    }

    pub(crate) fn set_toolbar_height(&mut self, height: Pixels, cx: &mut Context<Self>) {
        self.toolbar_height = height;
        cx.notify();
    }

    pub(crate) fn show_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        if self.loading.is_loading() {
            let path = self
                .selected_changes()
                .into_iter()
                .next()
                .map(|change| change.path);
            self.run_after_load(path, Self::show_diff, window);
            return;
        }
        let Some((change, group)) = self.first_change_with_group() else {
            return;
        };
        let is_local = self
            .workspace
            .upgrade()
            .is_some_and(|workspace| workspace.read(cx).project().read(cx).is_local());
        match self.diff_base(group.as_ref()).filter(|_| is_local) {
            Some(base) => CommitView::open_revision_diff(
                base,
                change.commit,
                change.path,
                repository.downgrade(),
                self.workspace.clone(),
                window,
                cx,
            ),
            None => CommitView::open(
                change.commit.to_string(),
                repository.downgrade(),
                self.workspace.clone(),
                None,
                Some(change.path),
                window,
                cx,
            ),
        }
    }

    /// Until the selected commits are read, the files of those selected before stay on screen, and
    /// their commits are not the ones to act on.
    fn run_after_load(
        &mut self,
        path: Option<RepoPath>,
        action: fn(&mut Self, &mut Window, &mut Context<Self>),
        window: &Window,
    ) {
        self.after_load = Some(AfterLoad {
            path,
            window: window.window_handle(),
            action,
        });
    }

    fn first_change_with_group(&self) -> Option<(Change, Option<SharedString>)> {
        let candidates: Vec<&SharedString> = if self.selection.is_empty() {
            self.tree.iter().map(|node| &node.id).collect()
        } else {
            self.selection.iter().collect()
        };
        candidates.into_iter().find_map(|id| {
            let mut changes = Vec::new();
            find_node(&self.tree, id)?.changes(&mut changes);
            let change = changes.into_iter().next()?;
            let group = self
                .tree
                .iter()
                .find(|group| find_node(std::slice::from_ref(*group), id).is_some())
                .map(|group| group.id.clone());
            Some((change, group))
        })
    }

    fn diff_base(&self, group: Option<&SharedString>) -> Option<String> {
        if let (Some(group), [commit]) = (group, self.loaded.as_slice()) {
            let other_parent = commit
                .changes_to_parents
                .iter()
                .enumerate()
                .skip(1)
                .find(|(index, _)| group.as_ref() == format!("tag:parent{index}:"));
            if let Some((_, (parent, _))) = other_parent {
                return Some(parent.to_string());
            }
        }
        self.range_base.clone()
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.after_load = None;
        self.selection.clear();
        self.selection_anchor = None;
        cx.notify();
        let repository = self
            .repository
            .as_ref()
            .filter(|_| !self.commits.is_empty())
            .map(Entity::downgrade);
        let Some(repository) = repository else {
            self._load_task = Task::ready(());
            self.loading.set_loading(false, cx);
            self.clear(ChangesState::Changes(ChangesData::default()), cx);
            return;
        };
        self.loading.set_loading(true, cx);
        let commits = self.commits.clone();
        self._load_task = cx.spawn(async move |this, cx| {
            let result = load_commit_changes(repository, commits, cx).await;
            let after_load = this.update(cx, |this, cx| {
                this.loading.set_loading(false, cx);
                match result {
                    Ok((loaded, parent_labels, range_base)) => {
                        this.loaded = loaded;
                        this.parent_labels = parent_labels;
                        this.range_base = range_base;
                        this.state =
                            changes_state(&this.loaded, &this.parent_labels, this.show_anyway);
                        let selected = this
                            .selection
                            .iter()
                            .flat_map(|id| this.selection_paths(id))
                            .collect::<Vec<_>>();
                        let anchor = this
                            .selection_anchor
                            .clone()
                            .and_then(|id| this.selection_paths(&id).into_iter().next());
                        this.rebuild(true, cx);
                        this.restore_selection(selected, anchor, cx);
                    }
                    Err(error) => {
                        log::error!("error loading changes of the selected commits: {error:#}");
                        this.clear(ChangesState::Error, cx);
                    }
                }
                let after_load = this.after_load.take()?;
                if let Some(path) = after_load.path.as_ref() {
                    let mut ids = Vec::new();
                    ids_of_path(&this.tree, path, &mut ids);
                    let id = ids.into_iter().next()?;
                    this.selection = vec![id.clone()];
                    this.selection_anchor = Some(id);
                } else {
                    this.selection.clear();
                    this.selection_anchor = None;
                }
                Some(after_load)
            });
            if let Ok(Some(AfterLoad { window, action, .. })) = after_load {
                window
                    .update(cx, |_, window, cx| {
                        this.update(cx, |this, cx| action(this, window, cx))
                    })
                    .flatten()
                    .log_err();
            }
        });
    }

    fn repository_name(&self, cx: &App) -> String {
        self.repository
            .as_ref()
            .and_then(|repository| {
                repository
                    .read(cx)
                    .work_directory_abs_path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
            })
            .unwrap_or_default()
    }

    fn selection_paths(&self, id: &SharedString) -> Vec<(RepoPath, Option<SharedString>)> {
        let Some(node) = find_node(&self.tree, id) else {
            return Vec::new();
        };
        let previous_id = matches!(node.kind, NodeKind::Change { .. }).then(|| id.clone());
        let mut changes = Vec::new();
        node.changes(&mut changes);
        changes
            .into_iter()
            .map(|change| (change.path, previous_id.clone()))
            .collect()
    }

    fn restore_selection(
        &mut self,
        selected: Vec<(RepoPath, Option<SharedString>)>,
        anchor: Option<(RepoPath, Option<SharedString>)>,
        cx: &mut Context<Self>,
    ) {
        self.selection.clear();
        self.selection_anchor = None;
        for (path, previous_id) in selected {
            let mut ids = Vec::new();
            ids_of_path(&self.tree, &path, &mut ids);
            if let Some(id) = ids.into_iter().next().or(previous_id)
                && !self.selection.contains(&id)
            {
                self.selection.push(id);
            }
        }
        if let Some((path, previous_id)) = anchor {
            let mut ids = Vec::new();
            ids_of_path(&self.tree, &path, &mut ids);
            self.selection_anchor = ids.into_iter().next().or(previous_id);
        }
        cx.notify();
    }

    fn rebuild(&mut self, reset_tree_state: bool, cx: &mut Context<Self>) {
        let affected = affected_paths(&self.tab_properties.filters.paths);
        self.tree = match &self.state {
            ChangesState::Changes(data) => build_tree(
                data,
                affected.as_deref(),
                self.tab_properties.show_only_affected_changes,
                self.app_properties.show_changes_from_parents,
                self.app_properties.changes_group_by_directory,
                &self.repository_name(cx),
            ),
            _ => Vec::new(),
        };
        if reset_tree_state {
            self.expanded = default_expanded(&self.tree);
            self.selection.clear();
            self.selection_anchor = None;
        }
        self.rows = flatten(&self.tree, &self.expanded);
        cx.notify();
    }

    fn refresh_rows(&mut self, cx: &mut Context<Self>) {
        self.rows = flatten(&self.tree, &self.expanded);
        self.selection
            .retain(|id| self.rows.iter().any(|row| &row.id == id));
        cx.notify();
    }

    fn selected_changes(&self) -> Vec<Change> {
        let mut changes = Vec::new();
        for id in &self.selection {
            if let Some(node) = find_node(&self.tree, id) {
                node.changes(&mut changes);
            }
        }
        changes.dedup();
        changes
    }

    fn selected_or_all_changes(&self) -> Vec<Change> {
        let selected = self.selected_changes();
        if !selected.is_empty() {
            return selected;
        }
        let mut changes = Vec::new();
        for node in &self.tree {
            node.changes(&mut changes);
        }
        changes
    }

    fn show_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.selected_changes();
        let [change] = changes.as_slice() else {
            return;
        };
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        if self.loading.is_loading() {
            let path = change.path.clone();
            self.run_after_load(Some(path), Self::show_history, window);
            return;
        }
        let repository_id = repository.read(cx).id;
        let log_source = crate::git_graph::path_history_source(
            change.commit.to_string().into(),
            change.path.clone(),
        );
        self.workspace
            .update(cx, |workspace, cx| {
                let git_store = workspace.project().read(cx).git_store().clone();
                crate::git_graph::open_or_reuse_graph(
                    workspace,
                    repository_id,
                    git_store,
                    log_source,
                    None,
                    window,
                    cx,
                );
            })
            .ok();
    }

    fn update_tab_properties(
        &mut self,
        update: impl FnOnce(&mut LogTabProperties),
        cx: &mut Context<Self>,
    ) {
        let mut properties = self.tab_properties.clone();
        update(&mut properties);
        cx.emit(ChangesBrowserEvent::TabPropertiesChanged(
            properties.clone(),
        ));
        self.set_properties(self.app_properties.clone(), properties, cx);
    }

    fn set_show_changes_from_parents(&mut self, show: bool, cx: &mut Context<Self>) {
        let mut properties = self.app_properties.clone();
        properties.show_changes_from_parents = show;
        cx.emit(ChangesBrowserEvent::AppPropertiesChanged(
            properties.clone(),
        ));
        self.set_properties(properties, self.tab_properties.clone(), cx);
    }

    fn run_status_action(&mut self, action: StatusAction, cx: &mut Context<Self>) {
        match action {
            StatusAction::ShowChangesToParents => self.set_show_changes_from_parents(true, cx),
            StatusAction::ShowAllPaths => self.update_tab_properties(
                |properties| properties.show_only_affected_changes = false,
                cx,
            ),
            StatusAction::ShowAnyway => {
                self.show_anyway = true;
                self.state = changes_state(&self.loaded, &self.parent_labels, true);
                self.rebuild(true, cx);
            }
        }
    }

    fn toggle_group_by_directory(&mut self, cx: &mut Context<Self>) {
        let mut properties = self.app_properties.clone();
        properties.changes_group_by_directory = !properties.changes_group_by_directory;
        cx.emit(ChangesBrowserEvent::AppPropertiesChanged(
            properties.clone(),
        ));
        self.set_properties(properties, self.tab_properties.clone(), cx);
    }

    fn regroup(&mut self, selected: Vec<Change>, cx: &mut Context<Self>) {
        self.expanded.clear();
        self.rebuild(false, cx);
        let mut ids = Vec::new();
        ids_of_changes(&self.tree, &selected, &mut ids);
        for id in &ids {
            if let Some(ancestors) = ancestors_of(&self.tree, id) {
                self.expanded.extend(ancestors);
            }
        }
        self.selection_anchor = ids.last().cloned();
        self.selection = ids;
        self.rows = flatten(&self.tree, &self.expanded);
        cx.notify();
    }

    fn expand_all(&mut self, cx: &mut Context<Self>) {
        all_container_ids(&self.tree, &mut self.expanded);
        self.refresh_rows(cx);
    }

    fn collapse_all(&mut self, cx: &mut Context<Self>) {
        let lead_top_level = self
            .selection
            .last()
            .and_then(|lead| {
                ancestors_of(&self.tree, lead).map(|ancestors| (lead.clone(), ancestors))
            })
            .map(|(lead, ancestors)| ancestors.first().cloned().unwrap_or(lead));
        self.expanded.clear();
        if let Some(top_level) = lead_top_level {
            self.selection = vec![top_level.clone()];
            self.selection_anchor = Some(top_level);
        }
        self.refresh_rows(cx);
    }

    fn set_node_expanded(&mut self, id: &SharedString, expand: bool, cx: &mut Context<Self>) {
        if expand {
            self.expanded.insert(id.clone());
        } else {
            self.expanded.remove(id);
        }
        self.refresh_rows(cx);
    }

    fn lead_index(&self) -> Option<usize> {
        let lead = self.selection.last()?;
        self.rows.iter().position(|row| &row.id == lead)
    }

    fn select_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        self.selection = vec![row.id.clone()];
        self.selection_anchor = Some(row.id.clone());
        self.scroll_handle
            .scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn move_selection(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let index = match self.lead_index() {
            Some(index) if forward => (index + 1).min(self.rows.len() - 1),
            Some(index) => index.saturating_sub(1),
            None => 0,
        };
        self.select_row(index, cx);
    }

    fn select_parent(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.lead_index() else {
            return;
        };
        let Some(row) = self.rows.get(index).cloned() else {
            return;
        };
        if row.has_children && row.expanded {
            self.set_node_expanded(&row.id, false, cx);
            return;
        }
        if let Some(parent) = self.rows[..index]
            .iter()
            .rposition(|candidate| candidate.depth + 1 == row.depth)
        {
            self.select_row(parent, cx);
        }
    }

    fn select_child(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.lead_index() else {
            return;
        };
        let Some(row) = self.rows.get(index).cloned() else {
            return;
        };
        if row.has_children && !row.expanded {
            self.set_node_expanded(&row.id, true, cx);
        } else if row.has_children {
            self.select_row(index + 1, cx);
        }
    }

    fn row_mouse_down(
        &mut self,
        id: &SharedString,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        if event.click_count == 2 {
            let Some(row) = self.rows.iter().find(|row| &row.id == id).cloned() else {
                return;
            };
            if row.has_children {
                self.set_node_expanded(&row.id, !row.expanded, cx);
            } else {
                self.selection = vec![id.clone()];
                self.selection_anchor = Some(id.clone());
                cx.notify();
                self.show_diff(window, cx);
            }
            return;
        }
        if event.modifiers.secondary() {
            if let Some(position) = self.selection.iter().position(|selected| selected == id) {
                self.selection.remove(position);
            } else {
                self.selection.push(id.clone());
            }
            self.selection_anchor = Some(id.clone());
        } else if event.modifiers.shift
            && let Some(anchor) = self.selection_anchor.clone()
        {
            let anchor_index = self.rows.iter().position(|row| row.id == anchor);
            let target_index = self.rows.iter().position(|row| &row.id == id);
            if let (Some(anchor_index), Some(target_index)) = (anchor_index, target_index) {
                let range = anchor_index.min(target_index)..=anchor_index.max(target_index);
                self.selection = self.rows[range].iter().map(|row| row.id.clone()).collect();
                if target_index < anchor_index {
                    self.selection.reverse();
                }
            }
        } else {
            self.selection = vec![id.clone()];
            self.selection_anchor = Some(id.clone());
        }
        cx.notify();
    }

    fn row_secondary_mouse_down(
        &mut self,
        id: &SharedString,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selection.contains(id) {
            self.selection = vec![id.clone()];
            self.selection_anchor = Some(id.clone());
        }
        self.deploy_context_menu(event.position, window, cx);
    }

    fn deploy_context_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let browser = cx.weak_entity();
        let show_changes_from_parents = self.app_properties.show_changes_from_parents;
        let can_show_history = self.selected_changes().len() == 1;
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            let diff_browser = browser.clone();
            let history_browser = browser.clone();
            let parents_browser = browser;
            let mut menu = menu.entry("Show Diff", Some(Box::new(ShowDiff)), move |window, cx| {
                diff_browser
                    .update(cx, |browser, cx| browser.show_diff(window, cx))
                    .ok();
            });
            if can_show_history {
                menu = menu.entry(
                    "Show History for Revision",
                    Some(Box::new(ShowHistory)),
                    move |window, cx| {
                        history_browser
                            .update(cx, |browser, cx| browser.show_history(window, cx))
                            .ok();
                    },
                );
            }
            menu.separator().toggleable_entry(
                "Show Changes to Parents",
                show_changes_from_parents,
                IconPosition::Start,
                None,
                move |_, cx| {
                    parents_browser
                        .update(cx, |browser, cx| {
                            browser.set_show_changes_from_parents(!show_changes_from_parents, cx)
                        })
                        .ok();
                },
            )
        });
        window.focus(&menu.focus_handle(cx), cx);
        let subscription =
            cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
                this.context_menu.take();
                window.focus(&this.focus_handle, cx);
                cx.notify();
            });
        self.context_menu = Some((menu, position, subscription));
        cx.notify();
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let has_changes = !self.selected_or_all_changes().is_empty();
        let history_enabled = self.selected_changes().len() == 1;
        let has_affected_paths = !self.tab_properties.filters.paths.is_empty();
        let tree_actions_visible = self.app_properties.changes_group_by_directory;
        let has_rows = !self.rows.is_empty();
        h_flex()
            .flex_none()
            .w_full()
            .h(self.toolbar_height)
            .px(TOOLBAR_HORIZONTAL_INSET)
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .items_center()
                    .child(toolbar_button(
                        "git-log-changes-show-diff",
                        IconName::VcsDiff,
                        "Show Diff",
                        !has_changes,
                        false,
                        |this, window, cx| this.show_diff(window, cx),
                        cx,
                    ))
                    .child(toolbar_button(
                        "git-log-changes-revert",
                        IconName::VcsRevert,
                        "Revert Selected Changes",
                        true,
                        false,
                        |_, _, _| {},
                        cx,
                    ))
                    .child(toolbar_button(
                        "git-log-changes-history",
                        IconName::GeneralHistory,
                        "Show History for Revision",
                        !history_enabled,
                        false,
                        |this, window, cx| this.show_history(window, cx),
                        cx,
                    ))
                    .when(has_affected_paths, |this| {
                        this.child(toolbar_button(
                            "git-log-changes-only-affected",
                            IconName::NodesFolder,
                            "Show Only Affected Changes",
                            false,
                            self.tab_properties.show_only_affected_changes,
                            |this, _, cx| {
                                this.update_tab_properties(
                                    |properties| {
                                        properties.show_only_affected_changes =
                                            !properties.show_only_affected_changes
                                    },
                                    cx,
                                )
                            },
                            cx,
                        ))
                    })
                    .child(self.render_view_options(cx)),
            )
            .when(tree_actions_visible, |this| {
                this.child(
                    h_flex()
                        .items_center()
                        .child(toolbar_button(
                            "git-log-changes-expand-all",
                            IconName::ExpandAll,
                            "Expand All",
                            !has_rows,
                            false,
                            |this, _, cx| this.expand_all(cx),
                            cx,
                        ))
                        .child(toolbar_button(
                            "git-log-changes-collapse-all",
                            IconName::CollapseAll,
                            "Collapse All",
                            !has_rows,
                            false,
                            |this, _, cx| this.collapse_all(cx),
                            cx,
                        )),
                )
            })
    }

    fn render_view_options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let browser = cx.weak_entity();
        let group_by_directory = self.app_properties.changes_group_by_directory;
        let show_details = self.tab_properties.show_details;
        h_flex()
            .flex_none()
            .size(TOOLBAR_BUTTON_SIZE)
            .justify_center()
            .child(
                PopoverMenu::new("git-log-changes-view-options")
                    .trigger_with_tooltip(
                        IconButton::new(
                            "git-log-changes-view-options-button",
                            IconName::GeneralShow,
                        )
                        .shape(IconButtonShape::Square)
                        .icon_size(IconSize::Medium),
                        Tooltip::text("View Options"),
                    )
                    .menu(move |window, cx| {
                        let browser = browser.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, _| {
                            let group_browser = browser.clone();
                            let details_browser = browser;
                            menu.header("Group By")
                                .toggleable_entry(
                                    "Directory",
                                    group_by_directory,
                                    IconPosition::Start,
                                    Some(Box::new(ToggleGroupByDirectory)),
                                    move |_, cx| {
                                        group_browser
                                            .update(cx, |browser, cx| {
                                                browser.toggle_group_by_directory(cx)
                                            })
                                            .ok();
                                    },
                                )
                                .separator()
                                .header("Layout")
                                .toggleable_entry(
                                    "Show Details",
                                    show_details,
                                    IconPosition::Start,
                                    None,
                                    move |_, cx| {
                                        details_browser
                                            .update(cx, |browser, cx| {
                                                browser.update_tab_properties(
                                                    |properties| {
                                                        properties.show_details =
                                                            !properties.show_details
                                                    },
                                                    cx,
                                                )
                                            })
                                            .ok();
                                    },
                                )
                        }))
                    })
                    .anchor(Anchor::TopLeft)
                    .attach(Anchor::BottomLeft),
            )
    }

    fn render_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.rows.is_empty() || self.loading.is_loading() {
            return None;
        }
        let status = status_text(
            &self.state,
            self.tab_properties.show_only_affected_changes,
            !self.tab_properties.filters.paths.is_empty(),
        )?;
        let link = status.link.map(|(text, action)| {
            div()
                .id("git-log-changes-status-link")
                .cursor_pointer()
                .child(Label::new(text).color(Color::Accent))
                .on_click(cx.listener(move |this, _, _, cx| this.run_status_action(action, cx)))
        });
        Some(
            v_flex()
                .absolute()
                .size_full()
                .items_center()
                .child(div().flex_1())
                .child(
                    v_flex()
                        .items_center()
                        .gap(STATUS_LINE_GAP)
                        .child(Label::new(status.text).color(Color::Muted))
                        .children(link),
                )
                .child(div().flex_1())
                .child(div().flex_1())
                .into_any_element(),
        )
    }

    fn render_tree(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let scrolled = self.scroll_handle.0.borrow().base_handle.offset().y < px(0.);
        div()
            .id("git-log-changes-tree")
            .key_context(TREE_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .border_t_1()
            .border_color(if scrolled {
                colors.border
            } else {
                gpui::transparent_black()
            })
            .on_scroll_wheel(cx.listener(|_, _: &ScrollWheelEvent, _, cx| cx.notify()))
            .on_action(
                cx.listener(|this, _: &menu::SelectNext, _, cx| this.move_selection(true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &menu::SelectPrevious, _, cx| this.move_selection(false, cx)),
            )
            .on_action(cx.listener(|this, _: &menu::SelectFirst, _, cx| this.select_row(0, cx)))
            .on_action(cx.listener(|this, _: &menu::SelectLast, _, cx| {
                let last = this.rows.len().saturating_sub(1);
                this.select_row(last, cx)
            }))
            .on_action(cx.listener(|this, _: &menu::SelectParent, _, cx| this.select_parent(cx)))
            .on_action(cx.listener(|this, _: &menu::SelectChild, _, cx| this.select_child(cx)))
            .on_action(
                cx.listener(|this, _: &menu::Confirm, window, cx| this.show_diff(window, cx)),
            )
            .when(!self.rows.is_empty(), |this| {
                this.child(
                    uniform_list(
                        "git-log-changes-rows",
                        self.rows.len(),
                        cx.processor(Self::render_rows),
                    )
                    .size_full()
                    .track_scroll(&self.scroll_handle),
                )
            })
            .children(self.render_status(cx))
            .children(super::render_loading(&self.loading))
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let focused = self.focus_handle.contains_focused(window, cx);
        let colors = cx.theme().colors();
        let selection = if focused {
            colors.element_selected
        } else {
            colors
                .element_selected
                .grayscale()
                .opacity(INACTIVE_SELECTION_OPACITY)
        };
        let hover = colors.element_hover;
        range
            .filter_map(|index| {
                self.rows
                    .get(index)
                    .map(|row| self.render_row(index, row, selection, hover, cx))
            })
            .collect()
    }

    fn render_row(
        &self,
        index: usize,
        row: &TreeRow,
        selection: gpui::Hsla,
        hover: gpui::Hsla,
        cx: &Context<Self>,
    ) -> AnyElement {
        let selected = self.selection.contains(&row.id);
        let indent = TREE_LEFT_INSET + TREE_INDENT * row.depth as f32;
        let chevron = row.has_children.then(|| {
            let id = row.id.clone();
            let expand = !row.expanded;
            div()
                .id(("git-log-changes-chevron", index))
                .flex_none()
                .child(
                    Icon::new(if row.expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(IconSize::Medium)
                    .color(Color::Muted),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.set_node_expanded(&id, expand, cx);
                    }),
                )
        });
        let (icon, label, extra) = match &row.kind {
            NodeKind::Directory { label, .. } => (
                Some(Icon::new(IconName::NodesFolder).size(IconSize::Medium)),
                Label::new(label.clone()).single_line(),
                row.count_text.clone(),
            ),
            NodeKind::Change {
                change,
                name,
                parent_path,
            } => (
                Some(
                    FileIcons::get_icon(Path::new(change.path.as_unix_str()), cx)
                        .map(Icon::from_path)
                        .unwrap_or_else(|| Icon::new(IconName::File))
                        .size(IconSize::Medium),
                ),
                Label::new(name.clone())
                    .single_line()
                    .color(change_color(change.kind)),
                parent_path
                    .as_ref()
                    .map(|path| SharedString::from(format!(" \u{2009}{path}"))),
            ),
            NodeKind::Tag { label, .. } => (
                None,
                Label::new(label.clone()).single_line(),
                row.count_text.clone(),
            ),
        };
        let left_id = row.id.clone();
        let right_id = row.id.clone();
        div()
            .id(("git-log-changes-row", index))
            .debug_selector(|| match &row.kind {
                NodeKind::Change { change, .. } => {
                    format!("CHANGE_ROW-{}", change.path.as_unix_str())
                }
                NodeKind::Directory { .. } | NodeKind::Tag { .. } => {
                    format!("CHANGE_ROW-{}", row.id)
                }
            })
            .relative()
            .h(ROW_HEIGHT)
            .w_full()
            .cursor_pointer()
            .when(!selected, |this| this.hover(|style| style.bg(hover)))
            .when(selected, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(SELECTION_INSET)
                        .right(SELECTION_INSET)
                        .rounded(SELECTION_RADIUS)
                        .bg(selection),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.row_mouse_down(&left_id, event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.row_secondary_mouse_down(&right_id, event, window, cx)
                }),
            )
            .child(
                h_flex()
                    .relative()
                    .h_full()
                    .pl(indent)
                    .child(div().flex_none().w(TREE_INDENT).children(chevron))
                    .child(
                        h_flex()
                            .min_w_0()
                            .pl(RENDERER_INSET)
                            .gap(ICON_TEXT_GAP)
                            .children(icon)
                            .child(label)
                            .children(
                                extra
                                    .map(|text| Label::new(text).single_line().color(Color::Muted)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn change_color(kind: ChangeKind) -> Color {
    match kind {
        ChangeKind::Added => Color::VersionControlAdded,
        ChangeKind::Modified => Color::VersionControlModified,
        ChangeKind::Deleted => Color::VersionControlDeleted,
    }
}

fn toolbar_button(
    id: &'static str,
    icon: IconName,
    tooltip: &'static str,
    disabled: bool,
    toggled: bool,
    on_click: impl Fn(&mut ChangesBrowser, &mut Window, &mut Context<ChangesBrowser>) + 'static,
    cx: &Context<ChangesBrowser>,
) -> AnyElement {
    h_flex()
        .flex_none()
        .size(TOOLBAR_BUTTON_SIZE)
        .justify_center()
        .child(
            IconButton::new(id, icon)
                .shape(IconButtonShape::Square)
                .icon_size(IconSize::Medium)
                .toggle_state(toggled)
                .disabled(disabled)
                .tooltip(Tooltip::text(tooltip))
                .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx))),
        )
        .into_any_element()
}

pub(super) async fn commit_data(
    repository: &WeakEntity<Repository>,
    sha: Oid,
    cx: &mut AsyncApp,
) -> Result<Arc<CommitData>> {
    let state = repository.update(cx, |repository, cx| {
        repository.fetch_commit_data(sha, true, cx).clone()
    })?;
    match state {
        CommitDataState::Loaded(data) => Ok(data),
        CommitDataState::Loading(Some(receiver)) => receiver
            .await
            .map_err(|_| anyhow!("commit data for {sha} was not loaded")),
        CommitDataState::Loading(None) => Err(anyhow!("commit data for {sha} was not requested")),
    }
}

fn tree_diff_changes(diff: TreeDiff, commit: Oid) -> Vec<Change> {
    let mut changes: Vec<Change> = diff
        .entries
        .into_iter()
        .map(|(path, status)| Change {
            path,
            kind: match status {
                TreeDiffStatus::Added => ChangeKind::Added,
                TreeDiffStatus::Modified { .. } => ChangeKind::Modified,
                TreeDiffStatus::Deleted { .. } => ChangeKind::Deleted,
            },
            commit,
        })
        .collect();
    changes.sort_by(|left, right| left.path.as_unix_str().cmp(right.path.as_unix_str()));
    changes
}

async fn tree_diff(
    repository: &WeakEntity<Repository>,
    base: String,
    commit: Oid,
    cx: &mut AsyncApp,
) -> Result<Vec<Change>> {
    let diff = repository.update(cx, |repository, cx| {
        repository.diff_commits(base, commit, cx)
    })?;
    Ok(tree_diff_changes(diff.await?, commit))
}

fn contiguous_range_base(history: &[(Oid, Option<Oid>)]) -> Option<String> {
    let (oldest, newer) = history.split_last()?;
    let chained = !newer.is_empty()
        && history
            .windows(2)
            .all(|pair| matches!(pair, [child, parent] if child.1 == Some(parent.0)));
    chained.then(|| {
        oldest
            .1
            .map_or_else(|| EMPTY_TREE_SHA.to_string(), |parent| parent.to_string())
    })
}

async fn changes_from_contents(
    repository: &WeakEntity<Repository>,
    commit: Oid,
    cx: &mut AsyncApp,
) -> Result<Vec<Change>> {
    let diff = repository
        .update(cx, |repository, cx| {
            repository.load_commit_diff(commit.to_string(), false, cx)
        })?
        .await?;
    if diff.is_shallow_boundary {
        return tree_diff(repository, EMPTY_TREE_SHA.to_string(), commit, cx).await;
    }
    Ok(diff
        .files
        .into_iter()
        .map(|file| Change {
            kind: match (&file.old_text, &file.new_text) {
                (None, Some(_)) => ChangeKind::Added,
                (Some(_), None) => ChangeKind::Deleted,
                _ => ChangeKind::Modified,
            },
            path: file.path,
            commit,
        })
        .collect())
}

async fn load_commit_changes(
    repository: WeakEntity<Repository>,
    commits: Vec<Oid>,
    cx: &mut AsyncApp,
) -> Result<(
    Vec<CommitChanges>,
    HashMap<Oid, SharedString>,
    Option<String>,
)> {
    let mut loaded = Vec::with_capacity(commits.len());
    let mut parent_labels = HashMap::default();
    let mut history = Vec::with_capacity(commits.len());
    for commit in commits {
        let parents = commit_data(&repository, commit, cx).await?.parents.to_vec();
        history.push((commit, parents.first().copied()));
        if parents.len() > 1 {
            let mut changes_to_parents = Vec::with_capacity(parents.len());
            for parent in parents {
                let changes = tree_diff(&repository, parent.to_string(), commit, cx).await?;
                let subject = commit_data(&repository, parent, cx)
                    .await
                    .ok()
                    .map(|data| data.subject.clone());
                parent_labels.insert(parent, parent_label(parent, subject.as_deref()));
                changes_to_parents.push((parent, changes));
            }
            let lists: Vec<Vec<Change>> = changes_to_parents
                .iter()
                .map(|(_, changes)| changes.clone())
                .collect();
            loaded.push(CommitChanges {
                changes: merge_parent_changes(&lists),
                changes_to_parents,
            });
            continue;
        }
        let base = parents
            .first()
            .map_or_else(|| EMPTY_TREE_SHA.to_string(), |parent| parent.to_string());
        let changes = match tree_diff(&repository, base, commit, cx).await {
            Ok(changes) => changes,
            // A shallow clone doesn't have the parent, and a repository with SHA-256 names has
            // another empty tree. Loading the whole commit, contents included, handles both.
            Err(error) => {
                log::debug!("listing the files of {commit} from its contents: {error:#}");
                changes_from_contents(&repository, commit, cx).await?
            }
        };
        loaded.push(CommitChanges {
            changes,
            changes_to_parents: Vec::new(),
        });
    }
    Ok((loaded, parent_labels, contiguous_range_base(&history)))
}

impl EventEmitter<ChangesBrowserEvent> for ChangesBrowser {}

impl Focusable for ChangesBrowser {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ChangesBrowser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        v_flex()
            .key_context(KEY_CONTEXT)
            .size_full()
            .bg(colors.panel_background)
            .on_action(cx.listener(|this, _: &ShowDiff, window, cx| this.show_diff(window, cx)))
            .on_action(
                cx.listener(|this, _: &ShowHistory, window, cx| this.show_history(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ExpandAll, _, cx| this.expand_all(cx)))
            .on_action(cx.listener(|this, _: &CollapseAll, _, cx| this.collapse_all(cx)))
            .on_action(cx.listener(|this, _: &ToggleGroupByDirectory, _, cx| {
                this.toggle_group_by_directory(cx)
            }))
            .child(self.render_toolbar(cx))
            .child(self.render_tree(cx))
            .children(self.context_menu.as_ref().map(|(menu, position, _)| {
                deferred(
                    anchored()
                        .position(*position)
                        .anchor(Anchor::TopLeft)
                        .child(menu.clone()),
                )
                .with_priority(1)
            }))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{TestAppContext, VisualTestContext};
    use settings::SettingsStore;

    use super::*;

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
    }

    fn oid(byte: u8) -> Oid {
        Oid::from_bytes(&[byte; 20]).expect("a valid oid")
    }

    fn history_commit(own: u8, parents: &[u8]) -> (CommitData, bool) {
        let data = CommitData {
            sha: oid(own),
            parents: parents.iter().map(|parent| oid(*parent)).collect(),
            author_name: "Author".into(),
            author_email: "author@example.com".into(),
            commit_timestamp: i64::from(own),
            author_timestamp: i64::from(own),
            committer_name: "Author".into(),
            committer_email: "author@example.com".into(),
            committer_timestamp: i64::from(own),
            subject: "Change".into(),
            message: "Change".into(),
        };
        (data, false)
    }

    async fn base_text_of_shown_diff(
        cx: &mut TestAppContext,
        commit_data: Vec<(CommitData, bool)>,
        base: u8,
        selected_commits: &[u8],
        parent_group: Option<&'static str>,
    ) -> Option<String> {
        init_test(cx);
        cx.update(|cx| {
            cx.set_global(db::AppDatabase::test_new());
            editor::init(cx);
        });
        let fs = project::FakeFs::new(cx.executor());
        fs.insert_tree(
            Path::new("/project"),
            serde_json::json!({ ".git": {}, "file.txt": "newest\n" }),
        )
        .await;
        let dot_git = Path::new("/project/.git");
        fs.set_head_and_index_for_repo(dot_git, &[("file.txt", "base\n".to_string())]);
        fs.set_merge_base_content_for_repo(dot_git, &[("file.txt", "unrelated\n".to_string())]);
        fs.set_commit_data(dot_git, commit_data);
        let project = project::Project::test(fs.clone(), [Path::new("/project")], cx).await;
        cx.run_until_parked();
        let repository = project.read_with(cx, |project, cx| {
            project.active_repository(cx).expect("a repository")
        });
        let askpass = askpass::AskPassDelegate::new(&mut cx.to_async(), |_, _, _| {});
        let committed = repository.update(cx, |repository, cx| {
            repository.commit(
                "Base".into(),
                None,
                git::repository::CommitOptions {
                    allow_empty: true,
                    ..Default::default()
                },
                askpass,
                cx,
            )
        });
        cx.run_until_parked();
        committed
            .await
            .expect("the commit job should finish")
            .expect("the commit should succeed");
        fs.with_git_state(dot_git, true, |state| {
            if let Some(snapshot) = state.commit_history.last_mut() {
                snapshot.sha = oid(base).to_string();
            }
        })
        .expect("name the base commit");
        fs.set_head_for_repo(
            dot_git,
            &[("file.txt", "newest\n".to_string())],
            oid(1).to_string(),
        );

        let (multi_workspace, cx) = cx.add_window_view(|window, cx| {
            workspace::MultiWorkspace::test_new(project.clone(), window, cx)
        });
        let workspace = multi_workspace.read_with(&*cx, |multi, _| multi.workspace().clone());
        let browser = cx
            .new_window_entity(|window, cx| ChangesBrowser::new(workspace.downgrade(), window, cx));
        let commits = selected_commits.iter().map(|byte| oid(*byte)).collect();
        browser.update(cx, |browser, cx| {
            browser.set_commits(Some(repository), commits, cx)
        });
        cx.run_until_parked();
        browser.update_in(cx, |browser, window, cx| {
            if let Some(parent_group) = parent_group {
                browser.set_show_changes_from_parents(true, cx);
                browser.selection = vec![parent_group.into()];
            }
            browser.show_diff(window, cx);
        });
        cx.run_until_parked();

        workspace.read_with(&*cx, |workspace, cx| {
            let editor = workspace.active_item(cx)?.act_as::<editor::Editor>(cx)?;
            let multibuffer = editor.read(cx).buffer().read(cx);
            let buffer = multibuffer.all_buffers().into_iter().next()?;
            let diff = multibuffer.diff_for(buffer.read(cx).remote_id())?;
            diff.read(cx).base_text_string(cx)
        })
    }

    #[gpui::test]
    async fn history_for_a_revision_starts_at_that_revision(cx: &mut TestAppContext) {
        init_test(cx);
        cx.update(|cx| {
            cx.set_global(db::AppDatabase::test_new());
            editor::init(cx);
        });
        let fs = project::FakeFs::new(cx.executor());
        fs.insert_tree(
            Path::new("/project"),
            serde_json::json!({ ".git": {}, "file.txt": "content" }),
        )
        .await;
        let project = project::Project::test(fs.clone(), [Path::new("/project")], cx).await;
        cx.run_until_parked();
        let repository = project.read_with(cx, |project, cx| {
            project.active_repository(cx).expect("a repository")
        });
        let (multi_workspace, cx) = cx.add_window_view(|window, cx| {
            workspace::MultiWorkspace::test_new(project.clone(), window, cx)
        });
        let workspace = multi_workspace.read_with(&*cx, |multi, _| multi.workspace().clone());
        let browser = cx
            .new_window_entity(|window, cx| ChangesBrowser::new(workspace.downgrade(), window, cx));
        let path = git::repository::repo_path("file.txt");

        browser.update_in(cx, |browser, window, cx| {
            browser.repository = Some(repository);
            browser.tree = vec![TreeNode {
                id: "change".into(),
                kind: NodeKind::Change {
                    change: Change {
                        path: path.clone(),
                        kind: ChangeKind::Modified,
                        commit: oid(7),
                    },
                    name: "file.txt".into(),
                    parent_path: None,
                },
                children: Vec::new(),
            }];
            browser.selection = vec!["change".into()];
            browser.show_history(window, cx);
        });
        cx.run_until_parked();

        let log_source = workspace.read_with(&*cx, |workspace, cx| {
            workspace
                .items_of_type::<crate::git_graph::GitGraph>(cx)
                .next()
                .map(|graph| graph.read(cx).log_source_for_test().clone())
        });
        assert_eq!(
            log_source,
            Some(crate::git_graph::path_history_source(
                oid(7).to_string().into(),
                path
            ))
        );
    }

    #[gpui::test]
    async fn the_changes_stay_until_those_of_the_next_commit_are_loaded(cx: &mut TestAppContext) {
        init_test(cx);
        cx.update(|cx| {
            cx.set_global(db::AppDatabase::test_new());
            editor::init(cx);
        });
        let fs = project::FakeFs::new(cx.executor());
        for root in ["/first", "/second"] {
            fs.insert_tree(
                Path::new(root),
                serde_json::json!({ ".git": {}, "file.txt": "content" }),
            )
            .await;
            fs.set_commit_data(&Path::new(root).join(".git"), [history_commit(8, &[])]);
        }
        let roots = [Path::new("/first"), Path::new("/second")];
        let project = project::Project::test(fs.clone(), roots, cx).await;
        cx.run_until_parked();
        let repositories: Vec<_> = project.read_with(cx, |project, cx| {
            project.repositories(cx).values().cloned().collect()
        });
        let (multi_workspace, cx) = cx.add_window_view(|window, cx| {
            workspace::MultiWorkspace::test_new(project.clone(), window, cx)
        });
        let workspace = multi_workspace.read_with(&*cx, |multi, _| multi.workspace().clone());
        let browser = cx
            .new_window_entity(|window, cx| ChangesBrowser::new(workspace.downgrade(), window, cx));
        let show_change = |browser: &mut ChangesBrowser| {
            browser.tree = vec![TreeNode {
                id: "change".into(),
                kind: NodeKind::Change {
                    change: Change {
                        path: git::repository::repo_path("file.txt"),
                        kind: ChangeKind::Modified,
                        commit: oid(7),
                    },
                    name: "file.txt".into(),
                    parent_path: None,
                },
                children: Vec::new(),
            }];
            browser.rows = flatten(&browser.tree, &browser.expanded);
            assert_eq!(browser.rows.len(), 1);
        };

        browser.update(cx, |browser, cx| {
            browser.repository = Some(repositories[0].clone());
            show_change(browser);
            browser.set_commits(Some(repositories[0].clone()), vec![oid(8)], cx);
            assert_eq!(
                browser.rows.len(),
                1,
                "the tree does not go blank for a moment"
            );
            assert!(browser.loading.is_loading());
        });
        cx.run_until_parked();
        browser.update(cx, |browser, cx| {
            assert!(!browser.loading.is_loading());
            assert!(browser.rows.is_empty(), "the commit has no changes");

            show_change(browser);
            browser.set_commits(Some(repositories[1].clone()), vec![oid(8)], cx);
            assert!(
                browser.rows.is_empty(),
                "files of another repository are not kept"
            );
        });
    }

    #[gpui::test]
    async fn show_diff_under_the_second_parent_compares_with_that_parent(cx: &mut TestAppContext) {
        let base_text = base_text_of_shown_diff(
            cx,
            vec![
                history_commit(1, &[2, 3]),
                history_commit(2, &[]),
                history_commit(3, &[]),
            ],
            3,
            &[1],
            Some("tag:parent1:"),
        )
        .await;

        assert_eq!(base_text.as_deref(), Some("base\n"));
    }

    #[gpui::test]
    async fn show_diff_of_a_contiguous_selection_starts_before_its_oldest_commit(
        cx: &mut TestAppContext,
    ) {
        let base_text = base_text_of_shown_diff(
            cx,
            vec![
                history_commit(1, &[2, 4]),
                history_commit(2, &[3, 5]),
                history_commit(3, &[]),
                history_commit(4, &[]),
                history_commit(5, &[]),
            ],
            3,
            &[1, 2],
            None,
        )
        .await;

        assert_eq!(base_text.as_deref(), Some("base\n"));
    }

    #[gpui::test]
    async fn empty_selection_and_property_toggles_follow_intellij(cx: &mut TestAppContext) {
        init_test(cx);
        let window =
            cx.add_window(|window, cx| ChangesBrowser::new(WeakEntity::new_invalid(), window, cx));
        let browser = window.root(cx).expect("the window has a changes browser");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        let events: Rc<RefCell<Vec<ChangesBrowserEvent>>> = Rc::default();
        cx.update(|_, cx| {
            let events = events.clone();
            cx.subscribe(&browser, move |_, event: &ChangesBrowserEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
        });

        browser.update(&mut cx, |browser, cx| {
            browser.set_commits(None, Vec::new(), cx)
        });
        let status = browser.read_with(&cx, |browser, _| {
            status_text(&browser.state, false, false).map(|status| status.text)
        });
        assert_eq!(status, Some(model::SELECT_COMMIT_TEXT.into()));

        browser.update(&mut cx, |browser, cx| {
            browser.run_status_action(StatusAction::ShowChangesToParents, cx);
            browser.run_status_action(StatusAction::ShowAllPaths, cx);
        });
        let recorded = events.borrow().clone();
        assert!(matches!(
            recorded.as_slice(),
            [
                ChangesBrowserEvent::AppPropertiesChanged(app),
                ChangesBrowserEvent::TabPropertiesChanged(tab),
            ] if app.show_changes_from_parents && !tab.show_only_affected_changes
        ));
    }
}
