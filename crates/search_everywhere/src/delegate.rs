#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1524 lines")
)]
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use editor::Editor;
use file_finder::{FileSearchQuery, FoundPath};
use futures::future::join_all;
use fuzzy_nucleo::{PathMatch, StringMatchCandidate};
use gpui::{
    Action, App, Context, DismissEvent, Div, Entity, FocusHandle, Role, Stateful, Task, WeakEntity,
    Window,
};
use language::Point;
use picker::{Direction, ErasedEditor, Picker, PickerDelegate, PreviewUpdate};
use project::{Project, ProjectPath, Symbol};
use search::text_finder::{SearchMatch, TextFinder};
use settings::Settings;
use ui::{
    Divider, GLASS_RADIUS_MEDIUM, KeyBinding, LoadingGate, PRESSED_FILL_OPACITY, light_fill,
    prelude::*, window_fills,
};
use util::{ResultExt, paths::PathMatcher, post_inc};
use workspace::{Workspace, item::PreviewTabsSettings};
use zed_actions::search_everywhere::Tab;

use crate::{
    SearchEverywhere, actions, files,
    symbols::{self, SymbolScope},
    text,
};
use query_field::query_row;

pub(crate) const SEARCH_DEBOUNCE: Duration = Duration::from_millis(100);
mod labels;
mod query_field;
mod rows;
mod toggles;

const ALL_TAB_CLASS_LIMIT: usize = 4;
const ALL_TAB_FILE_LIMIT: usize = 6;
const ALL_TAB_SYMBOL_LIMIT: usize = 6;
const ALL_TAB_ACTION_LIMIT: usize = 6;
const ALL_TAB_TEXT_LIMIT: usize = 6;
const TEXT_INSET: Pixels = px(16.);
const TABS_HEIGHT: Pixels = px(36.);
const TABS_PADDING_BOTTOM: Pixels = px(8.);
const TABS_FREE_MIN_WIDTH: Pixels = px(16.);
const ROW_HEIGHT: Pixels = px(30.);
const ROW_INSET: Pixels = px(6.);
const ROW_PADDING: Pixels = px(10.);
const ROW_GAP: Pixels = px(8.);
const CHECKBOX_ROW_HEIGHT: Pixels = px(28.);

pub(crate) const TABS: [Tab; 6] = [
    Tab::All,
    Tab::Classes,
    Tab::Files,
    Tab::Symbols,
    Tab::Actions,
    Tab::Text,
];

pub(crate) fn tab_label(tab: Tab) -> &'static str {
    match tab {
        Tab::All => "All",
        Tab::Classes => "Classes",
        Tab::Files => "Files",
        Tab::Symbols => "Symbols",
        Tab::Actions => "Actions",
        Tab::Text => "Text",
    }
}

pub(crate) fn adjacent_tab(tab: Tab, forward: bool) -> Tab {
    let current = TABS
        .iter()
        .position(|candidate| *candidate == tab)
        .unwrap_or_default();
    let next = if forward {
        (current + 1) % TABS.len()
    } else {
        (current + TABS.len() - 1) % TABS.len()
    };
    TABS.get(next).copied().unwrap_or_default()
}

pub(crate) fn activate_tab(
    picker: &mut Picker<SearchEverywhereDelegate>,
    tab: Tab,
    window: &mut Window,
    cx: &mut Context<Picker<SearchEverywhereDelegate>>,
) {
    picker.delegate.set_tab(tab);
    picker.refresh_placeholder(window, cx);
    picker.refresh(window, cx);
}

fn searches_files(tab: Tab) -> bool {
    matches!(tab, Tab::All | Tab::Files)
}

fn searches_actions(tab: Tab) -> bool {
    matches!(tab, Tab::All | Tab::Actions)
}

fn searches_text(tab: Tab) -> bool {
    matches!(tab, Tab::All | Tab::Text)
}

fn symbol_scope(tab: Tab) -> Option<SymbolScope> {
    match tab {
        Tab::All => Some(SymbolScope::ClassesAndOthers),
        Tab::Classes => Some(SymbolScope::ClassesOnly),
        Tab::Symbols => Some(SymbolScope::Everything),
        Tab::Files | Tab::Actions | Tab::Text => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    RecentFiles,
    Classes,
    Files,
    Symbols,
    Actions,
    Text,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::RecentFiles => "Recent Files",
            Section::Classes => "Classes",
            Section::Files => "Files",
            Section::Symbols => "Symbols",
            Section::Actions => "Actions",
            Section::Text => "Text",
        }
    }

    pub(crate) fn tab(self) -> Tab {
        match self {
            Section::RecentFiles | Section::Files => Tab::Files,
            Section::Classes => Tab::Classes,
            Section::Symbols => Tab::Symbols,
            Section::Actions => Tab::Actions,
            Section::Text => Tab::Text,
        }
    }

    fn all_tab_limit(self) -> usize {
        match self {
            Section::RecentFiles => usize::MAX,
            Section::Classes => ALL_TAB_CLASS_LIMIT,
            Section::Files => ALL_TAB_FILE_LIMIT,
            Section::Symbols => ALL_TAB_SYMBOL_LIMIT,
            Section::Actions => ALL_TAB_ACTION_LIMIT,
            Section::Text => ALL_TAB_TEXT_LIMIT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Header(Section),
    Item(Section, usize),
    More(Section),
    OpenInTextFinder,
}

impl Entry {
    fn section(self) -> Section {
        match self {
            Entry::Header(section) | Entry::Item(section, _) | Entry::More(section) => section,
            Entry::OpenInTextFinder => Section::Text,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Files,
    Symbols,
    Actions,
    Text,
}

type ResultsUpdate = Box<dyn FnOnce(&mut Results)>;

impl Source {
    fn has_section(self, section: Section) -> bool {
        match section {
            Section::RecentFiles => false,
            Section::Files => self == Source::Files,
            Section::Classes | Section::Symbols => self == Source::Symbols,
            Section::Actions => self == Source::Actions,
            Section::Text => self == Source::Text,
        }
    }

    fn is_fast(self) -> bool {
        matches!(self, Source::Files | Source::Actions)
    }
}

pub(crate) struct Command {
    pub(crate) name: SharedString,
    pub(crate) action: Box<dyn Action>,
}

pub(crate) struct FileRow {
    pub(crate) file_name: SharedString,
    pub(crate) file_name_positions: Vec<usize>,
    pub(crate) directory: SharedString,
    pub(crate) directory_positions: Vec<usize>,
    pub(crate) icon: Option<SharedString>,
}

#[derive(Default)]
pub(crate) struct Results {
    pub(crate) files: Vec<PathMatch>,
    pub(crate) file_rows: Vec<FileRow>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) classes: Vec<fuzzy::StringMatch>,
    pub(crate) other_symbols: Vec<fuzzy::StringMatch>,
    pub(crate) actions: Vec<fuzzy_nucleo::StringMatch>,
    pub(crate) text: Vec<SearchMatch>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presentation {
    Modal,
    Panel,
}

#[derive(Clone)]
pub(crate) struct TextScope {
    pub(crate) directory: SharedString,
    pub(crate) matcher: PathMatcher,
}

pub(crate) struct SearchEverywhereDelegate {
    pub(crate) search_everywhere: WeakEntity<SearchEverywhere>,
    pub(crate) workspace: WeakEntity<Workspace>,
    pub(crate) project: Entity<Project>,
    pub(crate) previous_focus_handle: FocusHandle,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) tab: Tab,
    pub(crate) include_non_project_items: bool,
    pub(crate) text_scope: Option<TextScope>,
    pub(crate) query: String,
    pub(crate) file_query: Option<FileSearchQuery>,
    pub(crate) recent_files: Vec<FoundPath>,
    pub(crate) commands: Vec<Command>,
    pub(crate) action_candidates: Arc<[StringMatchCandidate]>,
    pub(crate) results: Results,
    pub(crate) entries: Vec<Entry>,
    /// The tab `entries` were built for.
    entries_tab: Tab,
    pub(crate) selected_index: usize,
    pub(crate) selection_moved: bool,
    pub(crate) search_count: usize,
    pub(crate) latest_search_id: usize,
    pub(crate) latest_search_has_results: bool,
    pub(crate) pending_fast_sources: usize,
    pub(crate) cancel_flag: Arc<AtomicBool>,
    pub(crate) search_in_flight: Arc<AtomicBool>,
    /// Whether a source of the latest search has not answered yet.
    searching: bool,
    /// Empty answers that would blank the list while other sources are still searching.
    held_updates: Vec<(Source, ResultsUpdate)>,
    pub(crate) panel_side: bool,
    header_measurement: Rc<Cell<Option<(Pixels, Pixels, Pixels)>>>,
    text_row_measurement: Rc<rows::TextRowWidths>,
    presentation: Presentation,
    loading: LoadingGate,
    scan_watching: bool,
    _scan_watch: Task<()>,
}

impl SearchEverywhereDelegate {
    pub(crate) fn new(
        search_everywhere: WeakEntity<SearchEverywhere>,
        workspace: WeakEntity<Workspace>,
        project: Entity<Project>,
        previous_focus_handle: FocusHandle,
        recent_files: Vec<FoundPath>,
        actions: Vec<(SharedString, Box<dyn Action>)>,
        tab: Tab,
        presentation: Presentation,
        focus_handle: FocusHandle,
    ) -> Self {
        let (commands, action_candidates) = Self::build_commands(actions);
        Self {
            search_everywhere,
            workspace,
            project,
            previous_focus_handle,
            focus_handle,
            tab,
            include_non_project_items: false,
            text_scope: None,
            query: String::new(),
            file_query: None,
            recent_files,
            commands,
            action_candidates,
            results: Results::default(),
            entries: Vec::new(),
            entries_tab: tab,
            selected_index: 0,
            selection_moved: false,
            search_count: 0,
            latest_search_id: 0,
            latest_search_has_results: false,
            pending_fast_sources: 0,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            search_in_flight: Arc::new(AtomicBool::new(false)),
            searching: false,
            held_updates: Vec::new(),
            panel_side: false,
            header_measurement: Rc::new(Cell::new(None)),
            text_row_measurement: Rc::new(rows::TextRowWidths::default()),
            presentation,
            loading: LoadingGate::new(),
            scan_watching: false,
            _scan_watch: Task::ready(()),
        }
    }

    fn build_commands(
        actions: Vec<(SharedString, Box<dyn Action>)>,
    ) -> (Vec<Command>, Arc<[StringMatchCandidate]>) {
        let mut commands = actions
            .into_iter()
            .map(|(name, action)| Command { name, action })
            .collect::<Vec<_>>();
        commands.sort_by(|left, right| left.name.cmp(&right.name));
        let action_candidates = commands
            .iter()
            .enumerate()
            .map(|(index, command)| StringMatchCandidate::new(index, command.name.clone()))
            .collect();
        (commands, action_candidates)
    }

    pub(crate) fn set_focus_handle(&mut self, focus_handle: FocusHandle) {
        self.focus_handle = focus_handle;
    }

    pub(crate) fn set_panel_side(&mut self, side: bool) -> bool {
        let changed = self.panel_side != side;
        self.panel_side = side;
        changed
    }

    fn text_inset(&self) -> Pixels {
        match self.presentation {
            Presentation::Modal => TEXT_INSET - px(1.),
            Presentation::Panel => TEXT_INSET,
        }
    }

    fn row_inset(&self) -> Pixels {
        match self.presentation {
            Presentation::Modal => ROW_INSET - px(1.),
            Presentation::Panel => ROW_INSET,
        }
    }

    fn scan_running(&self, cx: &App) -> bool {
        !self.query.is_empty()
            && !self
                .project
                .read(cx)
                .worktree_store()
                .read(cx)
                .initial_scan_completed()
    }

    fn sync_loading(&mut self, cx: &mut Context<Picker<Self>>) {
        let loading = self.searching || self.scan_running(cx);
        self.loading.set_loading(loading, cx);
    }

    fn watch_project_scan(&mut self, cx: &mut Context<Picker<Self>>) {
        if self.scan_watching || !self.scan_running(cx) {
            return;
        }
        self.scan_watching = true;
        let scan_complete = self.project.read(cx).wait_for_initial_scan(cx);
        self._scan_watch = cx.spawn(async move |picker, cx| {
            scan_complete.await;
            picker
                .update(cx, |picker, cx| {
                    picker.delegate.scan_watching = false;
                    picker.delegate.sync_loading(cx);
                })
                .ok();
        });
    }

    pub(crate) fn set_previous_focus_handle(&mut self, previous_focus_handle: FocusHandle) {
        self.previous_focus_handle = previous_focus_handle;
    }

    pub(crate) fn set_actions(&mut self, actions: Vec<(SharedString, Box<dyn Action>)>) -> bool {
        let (commands, action_candidates) = Self::build_commands(actions);
        let unchanged = commands.len() == self.commands.len()
            && commands
                .iter()
                .zip(&self.commands)
                .all(|(new, old)| new.name == old.name);
        if unchanged {
            return false;
        }
        self.commands = commands;
        self.action_candidates = action_candidates;
        true
    }

    pub(crate) fn set_recent_files(&mut self, recent_files: Vec<FoundPath>) -> bool {
        if self.recent_files == recent_files {
            return false;
        }
        self.recent_files = recent_files;
        true
    }

    pub(crate) fn set_text_scope(&mut self, text_scope: Option<TextScope>) {
        self.text_scope = text_scope;
    }

    pub(crate) fn tab(&self) -> Tab {
        self.tab
    }

    pub(crate) fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.selection_moved = false;
    }

    pub(crate) fn toggle_non_project_items(&mut self) {
        self.include_non_project_items = !self.include_non_project_items;
        self.selection_moved = false;
    }

    pub(crate) fn apply_results(
        &mut self,
        search_id: usize,
        source: Source,
        found_nothing: bool,
        cx: &mut Context<Picker<Self>>,
        update: impl FnOnce(&mut Results) + 'static,
    ) {
        if search_id != self.latest_search_id {
            return;
        }
        // A held source has answered with nothing, so its old rows are not results any more.
        let others_have_results = self.visible_sections().iter().any(|&section| {
            !source.has_section(section)
                && !self
                    .held_updates
                    .iter()
                    .any(|(held, _)| held.has_section(section))
                && self.section_len(section) > 0
        });
        if found_nothing && self.searching && !others_have_results && !self.entries.is_empty() {
            self.held_updates.push((source, Box::new(update)));
            return;
        }
        self.apply_held_updates(cx);
        self.apply_update(source, Box::new(update));
        if source == Source::Files {
            self.rebuild_file_rows(cx);
        }
        self.rebuild_entries();
        cx.notify();
    }

    fn apply_update(&mut self, source: Source, update: ResultsUpdate) {
        update(&mut self.results);
        if source.is_fast() {
            self.pending_fast_sources = self.pending_fast_sources.saturating_sub(1);
        }
        self.latest_search_has_results = true;
    }

    fn apply_held_updates(&mut self, cx: &App) {
        let mut files_updated = false;
        for (source, update) in std::mem::take(&mut self.held_updates) {
            self.apply_update(source, update);
            files_updated |= source == Source::Files;
        }
        if files_updated {
            self.rebuild_file_rows(cx);
        }
    }

    fn finish_search(&mut self, search_id: usize, cx: &mut Context<Picker<Self>>) {
        if search_id != self.latest_search_id {
            return;
        }
        self.searching = false;
        self.sync_loading(cx);
        self.watch_project_scan(cx);
        self.apply_held_updates(cx);
        self.latest_search_has_results = true;
        self.rebuild_entries();
        cx.notify();
    }

    pub(crate) fn section_len(&self, section: Section) -> usize {
        match section {
            Section::RecentFiles => self.recent_files.len(),
            Section::Classes => self.results.classes.len(),
            Section::Files => self.results.files.len(),
            Section::Symbols => self.results.other_symbols.len(),
            Section::Actions => self.results.actions.len(),
            Section::Text => self.results.text.len(),
        }
    }

    fn visible_sections(&self) -> &'static [Section] {
        const ALL_TAB_SECTIONS: [Section; 5] = [
            Section::Classes,
            Section::Files,
            Section::Symbols,
            Section::Actions,
            Section::Text,
        ];
        match self.tab {
            Tab::All | Tab::Files if self.query.is_empty() => &[Section::RecentFiles],
            Tab::All => &ALL_TAB_SECTIONS,
            Tab::Classes => &[Section::Classes],
            Tab::Files => &[Section::Files],
            Tab::Symbols => &[Section::Symbols],
            Tab::Actions => &[Section::Actions],
            Tab::Text => &[Section::Text],
        }
    }

    pub(crate) fn rebuild_entries(&mut self) {
        let previously_selected = if self.selection_moved {
            self.entries.get(self.selected_index).copied()
        } else {
            None
        };
        let grouped = self.tab == Tab::All;
        // A header only separates: a query that matched one section needs none.
        let headers = grouped
            && (self.query.is_empty()
                || self
                    .visible_sections()
                    .iter()
                    .filter(|&&section| self.section_len(section) > 0)
                    .count()
                    > 1);

        let mut entries = Vec::new();
        for &section in self.visible_sections() {
            let len = self.section_len(section);
            if len == 0 {
                continue;
            }
            if headers {
                entries.push(Entry::Header(section));
            }
            let shown = if grouped {
                len.min(section.all_tab_limit())
            } else {
                len
            };
            entries.extend((0..shown).map(|index| Entry::Item(section, index)));
            if shown < len {
                entries.push(Entry::More(section));
            }
        }
        if matches!(self.tab, Tab::All | Tab::Text) && !self.query.is_empty() && !entries.is_empty()
        {
            entries.push(Entry::OpenInTextFinder);
        }
        self.entries = entries;
        self.entries_tab = self.tab;

        self.selected_index = previously_selected
            .and_then(|selected| self.entries.iter().position(|entry| *entry == selected))
            .or_else(|| self.first_selectable_index())
            .unwrap_or_default();
    }

    fn first_selectable_index(&self) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| !matches!(entry, Entry::Header(_)))
    }

    pub(crate) fn section_start(&self, direction: Direction) -> Option<usize> {
        let mut section_starts: Vec<(Section, usize)> = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if matches!(entry, Entry::Header(_)) {
                continue;
            }
            if section_starts
                .last()
                .is_none_or(|(section, _)| *section != entry.section())
            {
                section_starts.push((entry.section(), index));
            }
        }
        let current_section = self.entries.get(self.selected_index)?.section();
        let current = section_starts
            .iter()
            .position(|(section, _)| *section == current_section)?;

        if section_starts.len() == 1 {
            return match direction {
                Direction::Down => self
                    .entries
                    .iter()
                    .rposition(|entry| !matches!(entry, Entry::Header(_))),
                Direction::Up => self.first_selectable_index(),
            };
        }

        let target = match direction {
            Direction::Down => (current + 1) % section_starts.len(),
            Direction::Up => (current + section_starts.len() - 1) % section_starts.len(),
        };
        section_starts.get(target).map(|(_, index)| *index)
    }

    fn clear_inactive_results(&mut self) {
        if !searches_files(self.tab) {
            self.results.files.clear();
            self.results.file_rows.clear();
        }
        if symbol_scope(self.tab).is_none() {
            self.results.symbols.clear();
            self.results.classes.clear();
            self.results.other_symbols.clear();
        }
        if !searches_actions(self.tab) {
            self.results.actions.clear();
        }
        if !searches_text(self.tab) {
            self.results.text.clear();
        }
    }

    fn all_actions(&self) -> Vec<fuzzy_nucleo::StringMatch> {
        self.commands
            .iter()
            .enumerate()
            .map(|(index, command)| fuzzy_nucleo::StringMatch {
                candidate_id: index,
                score: 0.,
                positions: Vec::new(),
                string: command.name.clone(),
            })
            .collect()
    }

    fn spawn_sources(
        &mut self,
        search_id: usize,
        cancel_flag: Arc<AtomicBool>,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Vec<Task<()>> {
        let mut tasks = Vec::new();
        let include_non_project_items = self.include_non_project_items;
        if searches_files(self.tab)
            && let Some(file_query) = &self.file_query
        {
            tasks.push(files::search(
                self.project.clone(),
                file_query.path_query().to_string(),
                include_non_project_items,
                search_id,
                cancel_flag.clone(),
                window,
                cx,
            ));
        }
        if let Some(scope) = symbol_scope(self.tab) {
            tasks.push(symbols::search(
                self.project.clone(),
                self.query.clone(),
                scope,
                include_non_project_items,
                search_id,
                window,
                cx,
            ));
        }
        if searches_actions(self.tab) {
            tasks.push(actions::search(
                self.query.clone(),
                self.action_candidates.clone(),
                search_id,
                cancel_flag.clone(),
                window,
                cx,
            ));
        }
        if searches_text(self.tab) {
            tasks.push(text::search(
                self.project.clone(),
                &self.query,
                self.text_scope.as_ref().map(|scope| scope.matcher.clone()),
                include_non_project_items,
                search_id,
                cancel_flag,
                window,
                cx,
            ));
        }
        tasks
    }

    fn dismiss(&self, cx: &mut App) {
        self.search_everywhere
            .update(cx, |_, cx| cx.emit(DismissEvent))
            .ok();
    }

    fn selected_entry(&self) -> Option<Entry> {
        self.entries.get(self.selected_index).copied()
    }

    fn selected_symbol(&self, section: Section, index: usize) -> Option<&Symbol> {
        let string_match = match section {
            Section::Classes => self.results.classes.get(index),
            Section::Symbols => self.results.other_symbols.get(index),
            Section::RecentFiles | Section::Files | Section::Actions | Section::Text => None,
        }?;
        self.results.symbols.get(string_match.candidate_id)
    }

    fn selected_command(&self, index: usize) -> Option<&Command> {
        let action_match = self.results.actions.get(index)?;
        self.commands.get(action_match.candidate_id)
    }

    pub(crate) fn abs_path_for_file_match(
        &self,
        path_match: &PathMatch,
        cx: &App,
    ) -> Option<std::path::PathBuf> {
        let project_path =
            file_finder::project_path_for_search_match(&self.project, path_match, cx);
        Some(
            self.project
                .read(cx)
                .worktree_for_id(project_path.worktree_id, cx)?
                .read(cx)
                .absolutize(&project_path.path),
        )
    }

    fn open_path(
        &self,
        project_path: ProjectPath,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let allow_preview = PreviewTabsSettings::get_global(cx).enable_preview_from_file_finder;
        let open_task = workspace.update(cx, |workspace, cx| {
            if secondary {
                workspace.split_path_preview(project_path, allow_preview, None, window, cx)
            } else {
                workspace.open_path_preview(
                    project_path,
                    None,
                    true,
                    allow_preview,
                    true,
                    window,
                    cx,
                )
            }
        });
        let file_query = self.file_query.clone();
        cx.spawn_in(window, async move |_, cx| {
            let item = open_task.await.log_err()?;
            let editor = item.downcast::<Editor>()?;
            let file_query = file_query?;
            editor
                .downgrade()
                .update_in(cx, |editor, window, cx| {
                    let buffer = editor.buffer().read(cx).as_singleton()?;
                    let snapshot = buffer.read(cx).snapshot();
                    let range = file_query.selection_range(&snapshot)?;
                    editor.go_to_singleton_buffer_range(range, window, cx);
                    Some(())
                })
                .log_err();
            Some(())
        })
        .detach();
        self.dismiss(cx);
    }

    fn open_recent_file(
        &self,
        found_path: &FoundPath,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let worktree_exists = self
            .project
            .read(cx)
            .worktree_for_id(found_path.project.worktree_id, cx)
            .is_some();
        if worktree_exists {
            self.open_path(found_path.project.clone(), secondary, window, cx);
            return;
        }
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let absolute = found_path.absolute.clone();
        workspace.update(cx, |workspace, cx| {
            workspace
                .open_abs_path(
                    absolute,
                    workspace::OpenOptions {
                        visible: Some(workspace::OpenVisible::None),
                        ..Default::default()
                    },
                    window,
                    cx,
                )
                .detach_and_log_err(cx);
        });
        self.dismiss(cx);
    }

    fn reveal_folder(&self, project_path: &ProjectPath, cx: &mut Context<Picker<Self>>) {
        let entry_id = self
            .project
            .read(cx)
            .entry_for_path(project_path, cx)
            .map(|entry| entry.id);
        self.dismiss(cx);
        if let Some(entry_id) = entry_id {
            self.project.update(cx, |_, cx| {
                cx.emit(project::Event::RevealInProjectPanel(entry_id));
            });
        }
    }

    fn open_text_match(
        &self,
        search_match: &SearchMatch,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let current = search_match.current_position(cx).1;
        let point = Point::new(current.row, current.column);
        let path = search_match.path.clone();
        let open_task = workspace.update(cx, |workspace, cx| {
            if secondary {
                workspace.split_path_preview(path, false, None, window, cx)
            } else {
                workspace.open_path_preview(path, None, true, false, true, window, cx)
            }
        });
        cx.spawn_in(window, async move |_, cx| {
            let item = open_task.await.log_err()?;
            let editor = item.downcast::<Editor>()?;
            editor
                .downgrade()
                .update_in(cx, |editor, window, cx| {
                    editor.go_to_singleton_buffer_point(point, window, cx);
                })
                .log_err();
            Some(())
        })
        .detach();
        self.dismiss(cx);
    }

    fn run_action(
        &self,
        index: usize,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        let Some(command) = self.selected_command(index) else {
            return;
        };
        if secondary {
            let change_keybinding = Box::new(zed_actions::ChangeKeybinding {
                action: command.action.name().to_string(),
            });
            window.dispatch_action(change_keybinding, cx);
            self.dismiss(cx);
            return;
        }
        let action = command.action.boxed_clone();
        window.focus(&self.previous_focus_handle, cx);
        self.dismiss(cx);
        window.dispatch_action(action, cx);
    }

    fn open_in_text_finder(&self, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        self.dismiss(cx);
        let query = self.query.clone();
        workspace.update(cx, |workspace, cx| {
            TextFinder::open_with_query(workspace, query, window, cx).detach();
        });
    }
}

impl PickerDelegate for SearchEverywhereDelegate {
    type ListItem = Stateful<Div>;

    fn name() -> &'static str {
        "search everywhere"
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        match self.tab {
            Tab::All => "Search everywhere…",
            Tab::Classes => "Search classes…",
            Tab::Files => "Search files and folders…",
            Tab::Symbols => "Search symbols…",
            Tab::Actions => "Search actions…",
            Tab::Text => "Search text…",
        }
        .into()
    }

    fn no_matches_text(&self, _window: &mut Window, _cx: &mut App) -> Option<SharedString> {
        if self.searching {
            Some("Searching…".into())
        } else {
            (!self.query.is_empty()).then(|| "Nothing found".into())
        }
    }

    fn match_count(&self) -> usize {
        self.entries.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        index: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = index;
        self.selection_moved = true;
    }

    fn can_select(
        &self,
        index: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> bool {
        self.entries
            .get(index)
            .is_some_and(|entry| !matches!(entry, Entry::Header(_)))
    }

    fn update_matches(
        &mut self,
        raw_query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let query = raw_query.trim().to_string();
        if query != self.query {
            self.selection_moved = false;
        }
        self.query = query;
        let search_id = post_inc(&mut self.search_count);
        self.latest_search_id = search_id;
        self.latest_search_has_results = false;
        self.pending_fast_sources = 0;
        self.cancel_flag.store(true, Ordering::Release);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        self.held_updates.clear();
        self.searching = !self.query.is_empty();
        self.sync_loading(cx);
        self.clear_inactive_results();

        if self.query.is_empty() {
            self.results = Results::default();
            if self.tab == Tab::Actions {
                self.results.actions = self.all_actions();
            }
            self.file_query = None;
            self.latest_search_has_results = true;
            self.search_in_flight.store(false, Ordering::Release);
            self.rebuild_entries();
            cx.notify();
            return Task::ready(());
        }

        self.file_query = Some(file_finder::parse_file_search_query(&self.query));
        self.pending_fast_sources =
            usize::from(searches_files(self.tab)) + usize::from(searches_actions(self.tab));
        // Until a source answers, what is shown stays instead of a blank list.
        let has_something_to_show = self
            .visible_sections()
            .iter()
            .any(|&section| self.section_len(section) > 0);
        if has_something_to_show || self.entries_tab != self.tab || self.entries.is_empty() {
            self.rebuild_entries();
        }
        cx.notify();
        let cancel_flag = self.cancel_flag.clone();
        let search_in_flight = self.search_in_flight.clone();
        let was_in_flight = search_in_flight.swap(true, Ordering::AcqRel);
        cx.spawn_in(window, async move |picker, cx| {
            if was_in_flight {
                cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            }
            if cancel_flag.load(Ordering::Acquire) {
                return;
            }
            let Ok(sources) = picker.update_in(cx, |picker, window, cx| {
                picker
                    .delegate
                    .spawn_sources(search_id, cancel_flag, window, cx)
            }) else {
                return;
            };
            join_all(sources).await;
            search_in_flight.store(false, Ordering::Release);
            picker
                .update(cx, |picker, cx| {
                    picker.delegate.finish_search(search_id, cx)
                })
                .log_err();
        })
    }

    fn finalize_update_matches(
        &mut self,
        _query: String,
        _duration: Duration,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> bool {
        self.latest_search_has_results && self.pending_fast_sources == 0
    }

    fn confirm(&mut self, secondary: bool, window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        match entry {
            Entry::Header(_) => {}
            Entry::More(section) => {
                let tab = section.tab();
                cx.defer_in(window, move |picker, window, cx| {
                    activate_tab(picker, tab, window, cx);
                });
            }
            Entry::OpenInTextFinder => self.open_in_text_finder(window, cx),
            Entry::Item(section, index) => match section {
                Section::RecentFiles => {
                    if let Some(found_path) = self.recent_files.get(index).cloned() {
                        self.open_recent_file(&found_path, secondary, window, cx);
                    }
                }
                Section::Files => {
                    let Some(path_match) = self.results.files.get(index) else {
                        return;
                    };
                    let is_dir = path_match.is_dir;
                    let project_path =
                        file_finder::project_path_for_search_match(&self.project, path_match, cx);
                    if is_dir {
                        self.reveal_folder(&project_path, cx);
                    } else {
                        self.open_path(project_path, secondary, window, cx);
                    }
                }
                Section::Classes | Section::Symbols => {
                    let Some(symbol) = self.selected_symbol(section, index).cloned() else {
                        return;
                    };
                    project_symbols::open_symbol(
                        symbol,
                        secondary,
                        self.workspace.clone(),
                        &self.project,
                        window,
                        cx,
                    )
                    .detach_and_log_err(cx);
                    self.dismiss(cx);
                }
                Section::Actions => {
                    let Some(command) = self.selected_command(index) else {
                        return;
                    };
                    let action = command.action.boxed_clone();
                    let is_toggle = toggles::toggle_state(self, &*action, cx).is_some();
                    if !secondary && is_toggle {
                        toggles::dispatch_toggle(
                            &*action,
                            &self.previous_focus_handle,
                            &self.focus_handle,
                            window,
                            cx,
                        );
                        cx.notify();
                        return;
                    }
                    self.run_action(index, secondary, window, cx);
                }
                Section::Text => {
                    if let Some(search_match) = self.results.text.get(index).cloned() {
                        self.open_text_match(&search_match, secondary, window, cx);
                    }
                }
            },
        }
    }

    // Alt-Enter on an action row is IntelliJ's "assign a shortcut"; it reaches the
    // delegate as `picker::ConfirmInput`.
    fn confirm_input(
        &mut self,
        _secondary: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) {
        if let Some(Entry::Item(Section::Actions, index)) = self.selected_entry() {
            self.run_action(index, true, window, cx);
        }
    }

    fn dismissed(&mut self, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        self.dismiss(cx);
    }

    fn try_get_preview_data_for_match(&self, cx: &App) -> Option<PreviewUpdate> {
        let message = |text: String| {
            let mut builder = picker::HighlightedTextBuilder::default();
            builder.push_plain(text);
            PreviewUpdate::message(builder.build())
        };
        match self.selected_entry()? {
            Entry::Header(_) => None,
            Entry::More(section) => Some(message(format!("Show all {}", section.title()))),
            Entry::OpenInTextFinder => {
                Some(message(format!("Search \"{}\" in Text Finder", self.query)))
            }
            Entry::Item(section, index) => match section {
                Section::RecentFiles => Some(PreviewUpdate::from_path(
                    self.recent_files.get(index)?.absolute.clone(),
                )),
                Section::Files => {
                    let path_match = self.results.files.get(index)?;
                    let abs_path = self.abs_path_for_file_match(path_match, cx)?;
                    if path_match.is_dir {
                        Some(message(format!("Folder {}", abs_path.display())))
                    } else {
                        Some(PreviewUpdate::from_path(abs_path))
                    }
                }
                Section::Classes | Section::Symbols => Some(PreviewUpdate::from_symbol(
                    self.selected_symbol(section, index)?.clone(),
                )),
                Section::Actions => Some(message(self.selected_command(index)?.name.to_string())),
                Section::Text => {
                    let search_match = self.results.text.get(index)?;
                    Some(PreviewUpdate::from_buffer(
                        search_match.buffer.clone(),
                        picker::MatchLocation {
                            anchor_range: search_match.anchor_range.clone(),
                            range: search_match.range.clone(),
                        },
                    ))
                }
            },
        }
    }

    fn render_editor(
        &self,
        editor: &Arc<dyn ErasedEditor>,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Div> {
        Some(
            v_flex()
                .child(query_row(
                    editor,
                    self.loading.indicator_visible(),
                    self.text_inset(),
                    window,
                    cx,
                ))
                .child(self.render_header(window, cx))
                .child(Divider::horizontal()),
        )
    }

    fn render_match(
        &self,
        index: usize,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let entry = self.entries.get(index).copied()?;
        let is_header = matches!(entry, Entry::Header(_));
        let selected = selected && !is_header;
        let content = match entry {
            Entry::Header(section) => Label::new(section.title())
                .size(LabelSize::Small)
                .color(Color::Placeholder)
                .into_any_element(),
            Entry::More(_) => Label::new("more…")
                .size(LabelSize::Small)
                .color(Color::Placeholder)
                .into_any_element(),
            Entry::OpenInTextFinder => h_flex()
                .w_full()
                .justify_between()
                .gap(ROW_GAP)
                .child(
                    Label::new("Open in Text Finder")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
                .child(KeyBinding::for_action_in(
                    &zed_actions::text_finder::Toggle,
                    &self.previous_focus_handle,
                    cx,
                ))
                .into_any_element(),
            Entry::Item(section, item_index) => {
                self.render_item(section, item_index, selected, window, cx)?
            }
        };
        let fills = window_fills(cx);
        let pressed = light_fill(PRESSED_FILL_OPACITY, cx);
        Some(
            div()
                .id(("search-everywhere-row", index))
                .w_full()
                .h(ROW_HEIGHT)
                .px(self.row_inset())
                .role(Role::ListBoxOption)
                .aria_selected(selected)
                .debug_selector(move || format!("search_everywhere_row-{index}"))
                .child(
                    h_flex()
                        .id(("search-everywhere-row-fill", index))
                        .debug_selector(move || {
                            if selected {
                                "search_everywhere_selected_row".into()
                            } else {
                                format!("search_everywhere_row_fill-{index}")
                            }
                        })
                        .size_full()
                        .min_w_0()
                        .px(ROW_PADDING)
                        .rounded(GLASS_RADIUS_MEDIUM)
                        .when(selected, |this| this.bg(fills.open))
                        .when(!selected && !is_header, |this| {
                            this.hover(move |style| style.bg(fills.hover))
                                .active(move |style| style.bg(pressed))
                        })
                        .child(ui::row_content(selected, content)),
                ),
        )
    }
}

#[cfg(test)]
mod command_order_tests;
