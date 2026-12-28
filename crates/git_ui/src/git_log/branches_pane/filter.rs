use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use collections::{HashMap, HashSet};
use gpui::{Context, SharedString, Task, Window};
use ui::prelude::*;

use super::model::{self, Node, RowMatch, TreeRow};
use super::{BranchesPane, FILTER_DEBOUNCE};
use crate::ref_matcher::{BranchesTreeMatcher, Matching};

pub(super) const BACKGROUND_FILTER_THRESHOLD: usize = 1_000;

#[derive(Clone)]
pub(super) struct TreeSnapshot {
    nodes: Arc<[Node]>,
    node_count: usize,
}

impl Default for TreeSnapshot {
    fn default() -> Self {
        Self {
            nodes: Arc::from(Vec::<Node>::new()),
            node_count: 0,
        }
    }
}

impl TreeSnapshot {
    pub(super) fn new(nodes: Vec<Node>) -> Self {
        let node_count = model::count_nodes(&nodes);
        Self {
            nodes: nodes.into(),
            node_count,
        }
    }

    pub(super) fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub(super) fn node_count(&self) -> usize {
        self.node_count
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FilterGeneration {
    pub query: u64,
    pub tree: u64,
    pub repository: u64,
}

impl FilterGeneration {
    pub(super) fn is_current(self, current: Self) -> bool {
        self.query == current.query
            && self.tree == current.tree
            && self.repository == current.repository
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FilterSelectionMode {
    Preserve,
    Refilter,
}

pub(super) struct FilterResult {
    pub query: String,
    pub visible: Vec<Node>,
    pub expanded_nodes: HashSet<SharedString>,
    pub rows: Vec<TreeRow>,
    pub row_index: HashMap<SharedString, usize>,
    pub match_cache: HashMap<SharedString, RowMatch>,
    pub best_match: Option<(i32, SharedString)>,
    pub generation: FilterGeneration,
    pub expansion_generation: u64,
}

pub(super) fn compute_filter(
    tree: TreeSnapshot,
    query: String,
    mut expanded_nodes: HashSet<SharedString>,
    tree_state_touched: bool,
    preserve_expanded: bool,
    generation: FilterGeneration,
    expansion_generation: u64,
    cancelled: &AtomicBool,
) -> Option<FilterResult> {
    if cancelled.load(Ordering::Relaxed) {
        return None;
    }
    let filtering = !query.is_empty();
    let (visible, best_match, match_cache) = if filtering {
        let outcome = model::filter_nodes_cancellable(
            tree.nodes(),
            &BranchesTreeMatcher::new(&query),
            Some(cancelled),
        )?;
        (outcome.nodes, outcome.best_match, outcome.cache)
    } else {
        (tree.nodes().to_vec(), None, HashMap::default())
    };
    if cancelled.load(Ordering::Relaxed) {
        return None;
    }
    if !preserve_expanded && (filtering || !tree_state_touched) {
        let expand_everything =
            filtering || model::count_nodes(&visible) <= model::MANY_NODES_THRESHOLD;
        if expand_everything {
            let mut ids = Vec::new();
            model::container_ids(&visible, &mut ids);
            expanded_nodes.extend(ids);
        } else {
            expanded_nodes.clear();
        }
    }
    if cancelled.load(Ordering::Relaxed) {
        return None;
    }
    let flat = model::flatten_layout_cancellable(
        &visible,
        &expanded_nodes,
        Some(&match_cache),
        Some(cancelled),
    )?;
    Some(FilterResult {
        query,
        visible,
        expanded_nodes,
        rows: flat.rows,
        row_index: flat.index,
        match_cache,
        best_match,
        generation,
        expansion_generation,
    })
}

pub(super) struct FilterState {
    tree: TreeSnapshot,
    generation: FilterGeneration,
    expansion_generation: u64,
    cancel: Arc<AtomicBool>,
    row_index: HashMap<SharedString, usize>,
    match_cache: HashMap<SharedString, RowMatch>,
    pending_query: Option<String>,
    _job_task: Task<()>,
}

impl Default for FilterState {
    fn default() -> Self {
        Self {
            tree: TreeSnapshot::default(),
            generation: FilterGeneration::default(),
            expansion_generation: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            row_index: HashMap::default(),
            match_cache: HashMap::default(),
            pending_query: None,
            _job_task: Task::ready(()),
        }
    }
}

impl FilterState {
    fn cancel_job(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        self._job_task = Task::ready(());
    }

    pub(super) fn set_tree(&mut self, nodes: Vec<Node>) {
        self.cancel_job();
        self.tree = TreeSnapshot::new(nodes);
        self.generation.tree = self.generation.tree.wrapping_add(1);
    }

    pub(super) fn bump_query(&mut self) {
        self.cancel_job();
        self.generation.query = self.generation.query.wrapping_add(1);
    }

    pub(super) fn bump_expansion(&mut self) {
        self.expansion_generation = self.expansion_generation.wrapping_add(1);
    }

    pub(super) fn reset_repository(&mut self) {
        self.cancel_job();
        self.generation.repository = self.generation.repository.wrapping_add(1);
        self.generation.tree = self.generation.tree.wrapping_add(1);
        self.expansion_generation = self.expansion_generation.wrapping_add(1);
        self.tree = TreeSnapshot::default();
        self.row_index.clear();
        self.match_cache.clear();
    }

    pub(super) fn row_index(&self, id: &SharedString) -> Option<usize> {
        self.row_index.get(id).copied()
    }
}

impl BranchesPane {
    pub(super) fn reset_filter_repository(&mut self) {
        self.filter.reset_repository();
        self.visible.clear();
        self.rows.clear();
    }

    pub(super) fn set_tree_and_filter(&mut self, nodes: Vec<Node>, cx: &mut Context<Self>) {
        let pending_query = self.filter.pending_query.take();
        self.filter.set_tree(nodes);
        let (query, mode) = match pending_query {
            Some(query) => (query, FilterSelectionMode::Refilter),
            None => (self.applied_query.clone(), FilterSelectionMode::Preserve),
        };
        self.launch_filter(query, mode, false, cx);
    }

    pub(super) fn refresh_rows(&mut self) {
        let flat = model::flatten_layout(
            &self.visible,
            &self.expanded_nodes,
            Some(&self.filter.match_cache),
        );
        self.rows = flat.rows;
        self.filter.row_index = flat.index;
    }

    pub(super) fn schedule_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query = self.search_input.read(cx).text(cx);
        self.filter.pending_query = None;
        self.filter.bump_query();
        self._filter_task = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(FILTER_DEBOUNCE).await;
            this.update_in(cx, |this, _, cx| this.refilter(cx)).ok();
        });
    }

    pub(super) fn refilter(&mut self, cx: &mut Context<Self>) {
        self.filter.bump_query();
        let query = self.query.clone();
        self.launch_filter(query, FilterSelectionMode::Refilter, false, cx);
    }

    fn launch_filter(
        &mut self,
        query: String,
        mode: FilterSelectionMode,
        preserve_expanded: bool,
        cx: &mut Context<Self>,
    ) {
        self.filter.cancel_job();
        if mode == FilterSelectionMode::Refilter {
            self.filter.pending_query = Some(query.clone());
        }
        let tree = self.filter.tree.clone();
        if tree.node_count() < BACKGROUND_FILTER_THRESHOLD {
            let cancel = AtomicBool::new(false);
            let Some(result) = compute_filter(
                tree,
                query,
                self.expanded_nodes.clone(),
                self.tree_state_touched,
                preserve_expanded,
                self.filter.generation,
                self.filter.expansion_generation,
                &cancel,
            ) else {
                cx.notify();
                return;
            };
            self.apply_filter_result(result, mode, cx);
            return;
        }
        let expanded_nodes = self.expanded_nodes.clone();
        let tree_state_touched = self.tree_state_touched;
        let generation = self.filter.generation;
        let expansion_generation = self.filter.expansion_generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.filter.cancel = Arc::clone(&cancel);
        let computation = cx.background_spawn(async move {
            compute_filter(
                tree,
                query,
                expanded_nodes,
                tree_state_touched,
                preserve_expanded,
                generation,
                expansion_generation,
                &cancel,
            )
        });
        self.filter._job_task = cx.spawn(async move |this, cx| {
            let Some(result) = computation.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.filter._job_task = Task::ready(());
                if !result.generation.is_current(this.filter.generation) {
                    return;
                }
                if result.expansion_generation != this.filter.expansion_generation {
                    let query = result.query;
                    this.launch_filter(query, mode, true, cx);
                    return;
                }
                this.apply_filter_result(result, mode, cx);
            })
            .ok();
        });
    }

    fn apply_filter_result(
        &mut self,
        result: FilterResult,
        mode: FilterSelectionMode,
        cx: &mut Context<Self>,
    ) {
        let previous_selection =
            (mode == FilterSelectionMode::Refilter).then(|| self.selection.clone());
        let pattern_changed = self.applied_query != result.query;
        self.filter.pending_query = None;
        self.applied_query = result.query;
        self.visible = result.visible;
        self.filter.match_cache = result.match_cache;
        self.expanded_nodes = result.expanded_nodes;
        self.filter.row_index = result.row_index;
        self.rows = result.rows;
        let row_index = &self.filter.row_index;
        self.selection.retain(|id| row_index.contains_key(id));

        if mode == FilterSelectionMode::Refilter {
            let matcher = BranchesTreeMatcher::new(&self.applied_query);
            match result.best_match {
                Some((degree, id)) => {
                    if pattern_changed {
                        let selection_degree = self
                            .selection
                            .first()
                            .and_then(|id| self.row(id))
                            .and_then(|row| row.match_text.clone())
                            .map_or(i32::MIN, |text| matcher.degree_of(&text));
                        if selection_degree < degree {
                            self.select_only(id);
                        }
                    }
                }
                None => self.select_default_match(&matcher),
            }
            if !self.applied_query.trim().is_empty() {
                self.scroll_to_lead();
            }
            if previous_selection
                .as_ref()
                .is_some_and(|previous| previous != &self.selection)
            {
                self.selection_changed(cx);
            }
        }
        cx.notify();
    }

    fn select_default_match(&mut self, matcher: &BranchesTreeMatcher) {
        let current = self.selection.first().cloned();
        let current_matching = current
            .as_ref()
            .map_or(Matching::None, |id| self.row_matching(id, matcher));
        if current_matching == Matching::Full {
            return;
        }
        if let Some(id) = self.next_matching_node(current.as_ref(), matcher, true) {
            self.select_only(id);
        } else if current_matching == Matching::None
            && let Some(id) = self.next_matching_node(current.as_ref(), matcher, false)
        {
            self.select_only(id);
        }
    }

    pub(super) fn row(&self, id: &SharedString) -> Option<&TreeRow> {
        self.filter
            .row_index(id)
            .and_then(|index| self.rows.get(index))
    }

    fn row_matching(&self, id: &SharedString, matcher: &BranchesTreeMatcher) -> Matching {
        if !self.applied_query.is_empty() {
            return self
                .filter
                .match_cache
                .get(id)
                .map_or(Matching::None, |matched| matched.matching);
        }
        model::find_node(&self.visible, id).map_or(Matching::None, |node| {
            model::node_matching(&node.kind, node.match_text().as_deref(), matcher)
        })
    }

    fn next_matching_node(
        &self,
        start: Option<&SharedString>,
        matcher: &BranchesTreeMatcher,
        full: bool,
    ) -> Option<SharedString> {
        let mut ordered = Vec::new();
        model::preorder_nodes(&self.visible, &mut ordered);
        let start_index = start.and_then(|id| ordered.iter().position(|node| &node.id == id));
        let count = ordered.len();
        let offset = start_index.map_or(0, |index| index + 1);
        (0..count)
            .map(|step| (offset + step) % count)
            .filter(|index| Some(*index) != start_index)
            .filter_map(|index| ordered.get(index))
            .find(|node| {
                let matching = if !self.applied_query.is_empty() {
                    self.filter
                        .match_cache
                        .get(&node.id)
                        .map_or(Matching::None, |matched| matched.matching)
                } else {
                    model::node_matching(&node.kind, node.match_text().as_deref(), matcher)
                };
                if full {
                    matching == Matching::Full
                } else {
                    matching != Matching::None
                }
            })
            .map(|node| node.id.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use collections::HashSet;
    use gpui::{Entity, TestAppContext, VisualTestContext, WeakEntity, WindowHandle};
    use project::FakeFs;
    use project::Project;
    use project::git_store::Repository;
    use settings::SettingsStore;

    use super::super::BranchesPane;
    use super::super::model::{ModelInput, NodeKind, RefInfo};
    use super::*;
    use crate::branch_refs::RefTarget;
    use crate::git_log::properties::BranchesSingleClickAction;

    fn init_test(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            cx.set_global(db::AppDatabase::test_new());
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
        });
    }

    async fn repository_with_branches(
        cx: &mut TestAppContext,
        dir: &str,
        branches: &[&str],
        tags: &[(&str, &str)],
    ) -> (Entity<Project>, Entity<Repository>) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            dir,
            serde_json::json!({ ".git": {}, "file.txt": "content" }),
        )
        .await;
        let dot_git = Path::new(dir).join(".git");
        fs.set_head_for_repo(&dot_git, &[("file.txt", "content".to_string())], "deadbeef");
        fs.insert_branches(&dot_git, branches);
        if !tags.is_empty() {
            fs.insert_tags(&dot_git, tags);
        }
        let project = Project::test(fs.clone(), [Path::new(dir)], cx).await;
        cx.run_until_parked();
        let repository = project
            .read_with(cx, |project, cx| project.active_repository(cx))
            .expect("the project has a repository");
        (project, repository)
    }

    fn pane_with_repository(
        cx: &mut TestAppContext,
        repository: Entity<Repository>,
    ) -> (WindowHandle<BranchesPane>, Entity<BranchesPane>) {
        let window = cx.add_window(|window, cx| {
            BranchesPane::new(
                WeakEntity::new_invalid(),
                Some(repository),
                true,
                BranchesSingleClickAction::None,
                window,
                cx,
            )
        });
        let pane = window.root(cx).expect("the window has a branches pane");
        (window, pane)
    }

    #[gpui::test]
    async fn query_filter_uses_cached_matching_and_highlights(cx: &mut TestAppContext) {
        init_test(cx);
        let (_project, repository) =
            repository_with_branches(cx, "/project", &["main", "feature/login"], &[]).await;
        let (window, pane) = pane_with_repository(cx, repository);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert!(pane.rows.iter().all(|row| row.highlights.is_empty()));
            assert!(pane.rows.iter().all(|row| row.matching == Matching::None));
        });

        pane.update(&mut cx, |pane, cx| {
            pane.query = "login".to_string();
            pane.refilter(cx);
        });

        pane.read_with(&cx, |pane, _| {
            assert_eq!(pane.applied_query, "login");
            assert!(pane.rows.iter().all(|row| row.display_name != "main"));
            let login = pane
                .rows
                .iter()
                .find(|row| row.display_name == "login")
                .expect("the matching branch row is shown");
            assert_eq!(login.matching, Matching::Partial);
            assert_eq!(login.highlights, vec![0, 1, 2, 3, 4]);
            let feature = pane
                .rows
                .iter()
                .find(|row| row.display_name == "feature")
                .expect("the ancestor group is shown");
            assert_eq!(feature.matching, Matching::None);
            let selected = pane.selection.first().expect("the best match is selected");
            assert_eq!(
                pane.row(selected)
                    .expect("selected row exists")
                    .display_name,
                "login"
            );
        });

        pane.update(&mut cx, |pane, cx| {
            pane.select_only(SharedString::from("LOCAL"));
            pane.move_selection(true, cx);
        });
        pane.read_with(&cx, |pane, _| {
            let selected = pane.selection.first().expect("keyboard moved to a match");
            assert_eq!(
                pane.row(selected)
                    .expect("selected row exists")
                    .display_name,
                "login"
            );
        });
    }

    #[gpui::test]
    async fn stale_query_cannot_publish_over_latest_query(cx: &mut TestAppContext) {
        init_test(cx);
        let branch_names: Vec<String> = (0..1_100)
            .map(|index| format!("branch{index:04}"))
            .collect();
        let branches: Vec<&str> = branch_names.iter().map(String::as_str).collect();
        let (_project, repository) = repository_with_branches(cx, "/project", &branches, &[]).await;
        let (window, pane) = pane_with_repository(cx, repository);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        pane.update(&mut cx, |pane, cx| {
            pane.query = "branch0001".to_string();
            pane.refilter(cx);
            pane.query = "branch0999".to_string();
            pane.refilter(cx);
        });
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert_eq!(pane.applied_query, "branch0999");
            assert!(pane.rows.iter().any(|row| row.display_name == "branch0999"));
            assert!(pane.rows.iter().all(|row| row.display_name != "branch0001"));
        });
    }

    #[gpui::test]
    async fn stale_repository_rows_cannot_publish_or_remain(cx: &mut TestAppContext) {
        init_test(cx);
        let branch_names: Vec<String> = (0..1_100)
            .map(|index| format!("branch{index:04}"))
            .collect();
        let branches: Vec<&str> = branch_names.iter().map(String::as_str).collect();
        let (_project_a, repository_a) =
            repository_with_branches(cx, "/project-a", &branches, &[]).await;
        let (_project_b, repository_b) =
            repository_with_branches(cx, "/project-b", &["bbb-main"], &[]).await;
        let (window, pane) = pane_with_repository(cx, repository_a);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        pane.update_in(&mut cx, |pane, window, cx| {
            pane.query = "branch0042".to_string();
            pane.refilter(cx);
            pane.set_repository(Some(repository_b.clone()), window, cx);
        });
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert_eq!(pane.query, "branch0042");
            assert_eq!(pane.applied_query, "branch0042");
            assert!(pane.rows.iter().all(|row| row.display_name != "bbb-main"));
            assert!(
                pane.rows
                    .iter()
                    .all(|row| !row.display_name.starts_with("branch"))
            );
            assert!(pane.selection.is_empty());
            assert!(
                pane.row(&SharedString::from("LOCAL/REF:refs/heads/branch0042"))
                    .is_none()
            );
        });
    }

    #[gpui::test]
    async fn rebuild_during_refilter_keeps_new_query_and_best_match(cx: &mut TestAppContext) {
        init_test(cx);
        let branch_names: Vec<String> = (0..1_100)
            .map(|index| format!("branch{index:04}"))
            .collect();
        let branches: Vec<&str> = branch_names.iter().map(String::as_str).collect();
        let (_project, repository) = repository_with_branches(cx, "/project", &branches, &[]).await;
        let (window, pane) = pane_with_repository(cx, repository);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        pane.update(&mut cx, |pane, cx| {
            pane.query = "branch0001".to_string();
            pane.refilter(cx);
            pane.rebuild(cx);
        });
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert_eq!(pane.query, "branch0001");
            assert_eq!(pane.applied_query, "branch0001");
            assert!(pane.rows.iter().any(|row| row.display_name == "branch0001"));
            assert!(
                pane.rows
                    .iter()
                    .all(|row| row.display_name != "branch0000" && row.display_name != "branch0999")
            );
            let selected = pane.selection.first().expect("the best match is selected");
            assert_eq!(
                pane.row(selected)
                    .expect("selected row exists")
                    .display_name,
                "branch0001"
            );
        });
    }

    #[gpui::test]
    async fn rebuild_during_refilter_keeps_cleared_query(cx: &mut TestAppContext) {
        init_test(cx);
        let branch_names: Vec<String> = (0..1_100)
            .map(|index| format!("branch{index:04}"))
            .collect();
        let branches: Vec<&str> = branch_names.iter().map(String::as_str).collect();
        let (_project, repository) = repository_with_branches(cx, "/project", &branches, &[]).await;
        let (window, pane) = pane_with_repository(cx, repository);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        pane.update(&mut cx, |pane, cx| {
            pane.query = "branch0001".to_string();
            pane.refilter(cx);
        });
        cx.run_until_parked();
        pane.read_with(&cx, |pane, _| {
            assert_eq!(pane.applied_query, "branch0001");
        });

        pane.update(&mut cx, |pane, cx| {
            pane.query = String::new();
            pane.refilter(cx);
            pane.rebuild(cx);
        });
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert_eq!(pane.applied_query, "");
            assert!(pane.rows.iter().any(|row| row.display_name == "branch0000"));
            assert!(pane.rows.iter().any(|row| row.display_name == "branch0999"));
            assert!(pane.rows.len() > 1_000);
        });
    }

    #[gpui::test]
    async fn folding_during_filtered_rebuild_keeps_the_fold(cx: &mut TestAppContext) {
        init_test(cx);
        let branch_names: Vec<String> = (0..1_100)
            .map(|index| format!("branch{index:04}"))
            .collect();
        let branches: Vec<&str> = branch_names.iter().map(String::as_str).collect();
        let (_project, repository) = repository_with_branches(cx, "/project", &branches, &[]).await;
        let (window, pane) = pane_with_repository(cx, repository);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        pane.update(&mut cx, |pane, cx| {
            pane.query = "branch".to_string();
            pane.refilter(cx);
        });
        cx.run_until_parked();
        pane.read_with(&cx, |pane, _| {
            assert_eq!(pane.applied_query, "branch");
        });

        pane.update(&mut cx, |pane, cx| {
            pane.rebuild(cx);
            let local = SharedString::from("LOCAL");
            assert!(pane.expanded_nodes.contains(&local));
            pane.set_node_expanded(&local, false, cx);
        });
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert_eq!(pane.applied_query, "branch");
            let local = SharedString::from("LOCAL");
            assert!(!pane.expanded_nodes.contains(&local));
            assert!(pane.rows.iter().any(|row| row.display_name == "Local"));
            assert!(
                pane.rows
                    .iter()
                    .all(|row| !row.display_name.starts_with("branch"))
            );
            assert!(pane.selection.contains(&local));
        });
    }

    #[gpui::test]
    async fn pending_expansion_is_preserved_across_background_filter(cx: &mut TestAppContext) {
        init_test(cx);
        let branch_names: Vec<String> = (0..1_100)
            .map(|index| format!("branch{index:04}"))
            .collect();
        let branches: Vec<&str> = branch_names.iter().map(String::as_str).collect();
        let (_project, repository) = repository_with_branches(cx, "/project", &branches, &[]).await;
        let (window, pane) = pane_with_repository(cx, repository);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        pane.update(&mut cx, |pane, cx| {
            pane.rebuild(cx);
            let local = SharedString::from("LOCAL");
            assert!(pane.expanded_nodes.contains(&local));
            pane.set_node_expanded(&local, false, cx);
        });
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            let local = SharedString::from("LOCAL");
            assert!(!pane.expanded_nodes.contains(&local));
            assert!(pane.rows.iter().any(|row| row.display_name == "Local"));
            assert!(
                pane.rows
                    .iter()
                    .all(|row| !row.display_name.starts_with("branch"))
            );
        });
    }

    #[gpui::test]
    async fn empty_query_and_favorite_tag_state_are_preserved(cx: &mut TestAppContext) {
        init_test(cx);
        let (_project, repository) = repository_with_branches(
            cx,
            "/project",
            &["main", "feature/login"],
            &[("v1.0", "deadbeef")],
        )
        .await;
        let (window, pane) = pane_with_repository(cx, repository);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert!(
                pane.rows
                    .iter()
                    .any(|row| matches!(&row.kind, NodeKind::Head))
            );
            assert!(pane.rows.iter().any(|row| row.display_name == "v1.0"));
            assert!(pane.rows.iter().all(|row| row.highlights.is_empty()));
        });

        pane.update(&mut cx, |pane, cx| {
            let login_id = pane
                .rows
                .iter()
                .find(|row| row.display_name == "login")
                .expect("the login row is shown")
                .id
                .clone();
            pane.select_only(login_id);
            pane.toggle_favorite_of_selected(cx);
            pane.toggle_show_tags(cx);
        });
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert!(!pane.rows.iter().any(|row| row.display_name == "v1.0"));
            let login = pane
                .rows
                .iter()
                .find(|row| row.display_name == "login")
                .expect("the login row is shown");
            assert!(matches!(
                &login.kind,
                NodeKind::Ref(info) if info.is_favorite
            ));
        });

        pane.update(&mut cx, |pane, cx| pane.toggle_show_tags(cx));
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert!(pane.rows.iter().any(|row| row.display_name == "v1.0"));
            assert!(matches!(
                pane.rows
                    .iter()
                    .find(|row| row.display_name == "login")
                    .map(|row| &row.kind),
                Some(NodeKind::Ref(info)) if info.is_favorite
            ));
        });

        pane.update(&mut cx, |pane, cx| {
            pane.query = "login".to_string();
            pane.refilter(cx);
        });
        cx.run_until_parked();

        pane.read_with(&cx, |pane, _| {
            assert!(pane.rows.iter().all(|row| row.display_name != "main"));
            assert!(matches!(
                pane.rows
                    .iter()
                    .find(|row| row.display_name == "login")
                    .map(|row| &row.kind),
                Some(NodeKind::Ref(info)) if info.is_favorite
            ));
        });
    }

    #[test]
    fn generation_guard_requires_latest_query_tree_and_repository() {
        let current = FilterGeneration {
            query: 1,
            tree: 2,
            repository: 3,
        };
        assert!(current.is_current(current));
        assert!(!current.is_current(FilterGeneration {
            query: 2,
            ..current
        }));
        assert!(!current.is_current(FilterGeneration { tree: 3, ..current }));
        assert!(!current.is_current(FilterGeneration {
            repository: 4,
            ..current
        }));
    }

    #[test]
    fn cancelled_filter_work_does_not_publish() {
        let nodes = super::super::model::build_nodes(&ModelInput {
            local: &[RefInfo::new(RefTarget::local("main"))],
            remote: &[],
            tags: &[],
            group_by_directory: true,
        });
        let tree = TreeSnapshot::new(nodes);
        let cancelled = AtomicBool::new(true);
        let result = compute_filter(
            tree,
            "main".to_string(),
            HashSet::default(),
            false,
            false,
            FilterGeneration::default(),
            0,
            &cancelled,
        );
        assert!(result.is_none());
    }
}
