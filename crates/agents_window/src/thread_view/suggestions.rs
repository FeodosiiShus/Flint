//! What the composer completes at the cursor: commands, files and models.

use std::{
    ops::Range,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use command_options::{command_argument_suggestions, command_suggestion};
use editor::{Editor, MultiBufferOffset};
use gpui::{
    AnyElement, AnyWindowHandle, App, Context, Entity, Focusable as _, Pixels, ScrollStrategy,
    SharedString, Task, TextRun, UniformListScrollHandle, Window, px, uniform_list,
};
use ui::{
    LIST_ROW_HEIGHT, LoadingGate, ScrollAxes, Scrollbars, Spinner, WithScrollbar as _, prelude::*,
};
use workspace::AppState;

use super::composer::ComposerArea;
use crate::{
    design::COLUMN_WIDTH,
    harness::Harness,
    text_style::AgentText,
    thread::{
        OptionCategory, SlashCommand, ThreadOption,
        mentions::{self, FileIndex},
    },
    typing::code_blocks::{self, FenceLanguage},
};

mod command_options;
mod row;

/// Typing faster than this searches once, for the last query.
pub(crate) const MENTION_SEARCH_DELAY: Duration = Duration::from_millis(40);
/// Files the agent adds show up once the index is this old.
const MENTION_INDEX_LIFETIME: Duration = Duration::from_secs(20);
const MAX_FILE_SUGGESTIONS: usize = 50;
const MAX_MODEL_SUGGESTIONS: usize = 50;
const MAX_VISIBLE_SUGGESTIONS: usize = 8;
const SUGGESTION_LIST_PADDING: Pixels = px(5.);

fn suggestion_rows_height(count: usize) -> Pixels {
    LIST_ROW_HEIGHT * count.min(MAX_VISIBLE_SUGGESTIONS) as f32
}

fn suggestion_surface_height(count: usize, hint_height: Pixels) -> Pixels {
    suggestion_rows_height(count) + hint_height + SUGGESTION_LIST_PADDING * 2.
}

fn selected_hint(items: &[Suggestion], selected: usize) -> Option<SharedString> {
    match items.get(selected) {
        Some(Suggestion::Command(command) | Suggestion::CommandHint(command)) => {
            command.hint.clone().filter(|hint| !hint.trim().is_empty())
        }
        _ => None,
    }
}

fn hint_texts(items: &[Suggestion]) -> Vec<SharedString> {
    items
        .iter()
        .filter_map(|item| match item {
            Suggestion::Command(command) | Suggestion::CommandHint(command) => {
                command.hint.clone().filter(|hint| !hint.trim().is_empty())
            }
            _ => None,
        })
        .collect()
}

fn hint_measure_width(window: &Window) -> Pixels {
    let width = COLUMN_WIDTH.min(window.viewport_size().width);
    (width - px(32.)).max(px(96.))
}

fn tallest_hint_height(hints: &[SharedString], window: &Window, cx: &App) -> Pixels {
    let width = hint_measure_width(window);
    let font_size = AgentText::Caption.size(cx);
    let line_height = AgentText::Caption.row_height(cx);
    let font = AgentText::Caption.font(cx);
    let mut tallest = px(0.);
    for hint in hints {
        let run = TextRun {
            len: hint.len(),
            font: font.clone(),
            ..TextRun::default()
        };
        let lines = window
            .text_system()
            .shape_text(hint.clone(), font_size, &[run], Some(width), None)
            .map(|lines| lines.len())
            .unwrap_or(1)
            .max(1);
        let height = line_height * lines as f32;
        if height > tallest {
            tallest = height;
        }
    }
    tallest
}

fn hint_area_height(hints: &[SharedString], window: &Window, cx: &App) -> Pixels {
    let tallest = tallest_hint_height(hints, window, cx);
    if tallest > px(0.) {
        tallest + px(8.)
    } else {
        tallest
    }
}

/// What the composer can complete at the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SuggestionKind {
    /// `/name` at the start, or Codex's `$skill`.
    Commands,
    /// `@path` anywhere.
    Files,
    /// omp's `^provider/id` model tags, which pick the model of subagents.
    Models,
    /// The language after a code block's opening fence.
    Languages,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Suggestion {
    Command(SlashCommand),
    CommandOption(SharedString),
    CommandHint(SlashCommand),
    File {
        path: SharedString,
        positions: Vec<usize>,
    },
    Model {
        value: SharedString,
        name: SharedString,
    },
    Language(FenceLanguage),
}

/// A key that takes a suggestion, pressed while the files are still searched for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EarlyKey {
    Enter,
    Tab,
}

pub(crate) struct Suggestions {
    pub(crate) kind: SuggestionKind,
    /// The composer's text these were found for; once it changes they are
    /// stale.
    text: String,
    /// What a chosen suggestion replaces.
    range: Range<usize>,
    pub(crate) query: String,
    pub(crate) items: Vec<Suggestion>,
    pub(crate) selected: usize,
    moved: bool,
    pub(crate) searching: bool,
    /// Does what it is for once the files are there.
    early_key: Option<(EarlyKey, AnyWindowHandle)>,
}

/// The state of the list, for every field that completes.
pub(crate) struct Completion {
    pub(crate) suggestions: Option<Suggestions>,
    suggestion_scroll: UniformListScrollHandle,
    pub(crate) suggestions_loading: LoadingGate,
    /// The folder's files for `@`, built when first needed.
    pub(crate) mention_index: Option<Arc<FileIndex>>,
    mention_index_built: Option<Instant>,
    mention_index_building: bool,
    mention_cancel: Arc<AtomicBool>,
    _mention_index_task: Task<()>,
    _mention_search: Task<()>,
}

impl Completion {
    pub(crate) fn set_mention_index(&mut self, index: Arc<FileIndex>, built: Instant) {
        self.mention_index = Some(index);
        self.mention_index_built = Some(built);
    }

    pub(crate) fn clear_mention_index(&mut self) {
        self.mention_index = None;
        self.mention_index_built = None;
    }

    pub(crate) fn reset_mentions(&mut self) {
        self.mention_index = None;
        self.mention_index_built = None;
        self.mention_index_building = false;
        self.mention_cancel.store(true, Ordering::Relaxed);
        self._mention_index_task = Task::ready(());
        self._mention_search = Task::ready(());
    }

    pub(crate) fn new() -> Self {
        Self {
            suggestions: None,
            suggestion_scroll: UniformListScrollHandle::new(),
            suggestions_loading: LoadingGate::new(),
            mention_index: None,
            mention_index_built: None,
            mention_index_building: false,
            mention_cancel: Arc::new(AtomicBool::new(false)),
            _mention_index_task: Task::ready(()),
            _mention_search: Task::ready(()),
        }
    }
}

impl Completes for ComposerArea {
    fn completion(&self) -> &Completion {
        &self.completion
    }

    fn completion_mut(&mut self) -> &mut Completion {
        &mut self.completion
    }

    fn completion_editor(&self) -> &Entity<Editor> {
        &self.composer
    }

    fn suggestion_spinner(&self, cx: &App) -> AnyElement {
        self.pulses
            .spinner(IconSize::Small, Color::Muted, cx)
            .into_any_element()
    }

    fn completion_harness(&self, cx: &App) -> Harness {
        self.thread.read(cx).harness
    }

    fn completion_commands<'a>(&'a self, cx: &'a App) -> &'a [SlashCommand] {
        &self.thread.read(cx).commands
    }

    fn completion_root(&self, cx: &App) -> Option<PathBuf> {
        let working = self.working_folder().map(|working| working.folder.clone());
        Some(working.unwrap_or_else(|| self.thread.read(cx).directory.clone()))
    }

    fn completion_models<'a>(&'a self, cx: &'a App) -> Option<&'a ThreadOption> {
        self.thread.read(cx).option(OptionCategory::Model)
    }

    fn shows_recalled_text(&self, cx: &App) -> bool {
        self.shows_recalled_prompt(cx)
    }

    fn take_early_key(&mut self, key: EarlyKey, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            EarlyKey::Enter => self.send_or_accept_suggestion(window, cx),
            EarlyKey::Tab => self.accept_open_suggestion(window, cx),
        }
    }

    fn after_choosing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text(cx);
        if self.can_send(cx) && self.run_chooser_command(&text, window, cx) {
            self.clear_composer(window, cx);
        }
    }
}

impl ComposerArea {
    /// The commands matching what is typed, while the composer holds only a
    /// command name.
    #[cfg(test)]
    pub fn matching_commands(&self, cx: &App) -> Vec<SlashCommand> {
        commands_matching(
            &self.composer.read(cx).text(cx),
            &self.thread.read(cx).commands,
        )
    }
}

/// What a text field completes at its cursor, the same way for the composer of a session and the
/// start page.
pub(crate) trait Completes: Sized + 'static {
    fn completion(&self) -> &Completion;
    fn completion_mut(&mut self) -> &mut Completion;
    fn completion_editor(&self) -> &Entity<Editor>;
    fn suggestion_spinner(&self, _: &App) -> AnyElement {
        Spinner::new("composer-suggestions-spinner")
            .size(IconSize::Small)
            .color(Color::Muted)
            .into_any_element()
    }
    fn completion_harness(&self, cx: &App) -> Harness;
    fn completion_commands<'a>(&'a self, cx: &'a App) -> &'a [SlashCommand];
    /// The folder whose files `@` lists.
    fn completion_root(&self, cx: &App) -> Option<PathBuf>;
    fn suggestion_list_height(&self, window: &Window, cx: &App) -> Pixels {
        let suggestions = self.completion().suggestions.as_ref();
        let count = suggestions.map_or(1, |suggestions| suggestions.items.len().max(1));
        let hint_height = suggestions.map_or(px(0.), |suggestions| {
            hint_area_height(&hint_texts(&suggestions.items), window, cx)
        });
        suggestion_surface_height(count, hint_height)
    }
    fn suggestion_list_max_height(&self, _: &Window, _: &App) -> Option<Pixels> {
        None
    }
    fn suggestion_hint_below(&self, _: &Window, _: &App) -> bool {
        false
    }
    /// The models omp's `^` lists.
    fn completion_models<'a>(&'a self, _: &'a App) -> Option<&'a ThreadOption> {
        None
    }
    fn shows_recalled_text(&self, _: &App) -> bool {
        false
    }
    /// A key pressed while the files were searched for, now that they are there.
    fn take_early_key(&mut self, key: EarlyKey, window: &mut Window, cx: &mut Context<Self>);
    fn after_choosing(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn composer_text_and_cursor(&self, cx: &mut App) -> (String, usize) {
        self.completion_editor().update(cx, |editor, cx| {
            let snapshot = editor.display_snapshot(cx);
            let cursor = editor
                .selections
                .newest::<MultiBufferOffset>(&snapshot)
                .head()
                .0;
            (editor.text(cx), cursor)
        })
    }

    /// Finds what the composer can complete at the cursor: commands while it
    /// holds only a command name, files after `@`, Codex's skills after `$`,
    /// and for omp models after `^`.
    fn update_suggestions(&mut self, cx: &mut Context<Self>) {
        let (text, cursor) = self.composer_text_and_cursor(cx);
        let previous = self.completion_mut().suggestions.take();
        let harness = self.completion_harness(cx);
        let commands = self.completion_commands(cx).to_vec();
        let found = |kind, range: Range<usize>, query: String, items: Vec<Suggestion>| {
            let (selected, moved) = previous
                .as_ref()
                .filter(|previous| previous.kind == kind && previous.query == query)
                .map(|previous| {
                    let last = items.len().saturating_sub(1);
                    (previous.selected.min(last), previous.moved)
                })
                .unwrap_or_default();
            Suggestions {
                kind,
                text: text.clone(),
                range,
                query,
                items,
                selected,
                moved,
                searching: false,
                early_key: None,
            }
        };
        // `None` stops a running search, as nothing to search is typed.
        let mut file_search: Option<Option<String>> = None;
        let in_code = code_blocks::at_cursor(&text, cursor);
        self.completion_mut().suggestions = if self.shows_recalled_text(cx) {
            None
        } else if let Some(written) = in_code {
            // Code completes nothing but the language of its block.
            written.and_then(|(range, query)| {
                let languages: Vec<_> = code_blocks::matching_languages(query, cx)
                    .into_iter()
                    .map(Suggestion::Language)
                    .collect();
                (!languages.is_empty()).then(|| {
                    found(
                        SuggestionKind::Languages,
                        range,
                        query.to_string(),
                        languages,
                    )
                })
            })
        } else if text.starts_with(['/', '$']) && !text.contains(char::is_whitespace) {
            let commands = commands_matching(&text, &commands);
            (!commands.is_empty()).then(|| {
                found(
                    SuggestionKind::Commands,
                    0..text.len(),
                    text.clone(),
                    commands
                        .into_iter()
                        .map(|command| command_suggestion(harness, command))
                        .collect(),
                )
            })
        } else if let Some((range, typed)) = command_before_text(&text, cursor, &commands) {
            let commands = commands_matching(typed, &commands);
            (!commands.is_empty()).then(|| {
                found(
                    SuggestionKind::Commands,
                    range,
                    typed.to_string(),
                    commands
                        .into_iter()
                        .map(|command| command_suggestion(harness, command))
                        .collect(),
                )
            })
        } else if let Some((range, query)) = mentions::query_at(&text, cursor, '@') {
            match previous
                .as_ref()
                .filter(|previous| previous.kind == SuggestionKind::Files)
            {
                // The cursor moved within the same query: the results, or the
                // search still running for them, stay.
                Some(previous) if previous.query == query => {
                    file_search = Some(None);
                    Some(Suggestions {
                        kind: SuggestionKind::Files,
                        text: text.clone(),
                        range,
                        query,
                        items: previous.items.clone(),
                        selected: previous.selected,
                        moved: previous.moved,
                        searching: previous.searching,
                        early_key: previous.early_key.filter(|_| previous.text == text),
                    })
                }
                // The last results stay until the new ones come, so the list
                // does not flicker while typing.
                previous => {
                    let items = previous
                        .map(|previous| previous.items.clone())
                        .unwrap_or_default();
                    file_search = Some(Some(query.clone()));
                    let mut suggestions = found(SuggestionKind::Files, range, query, items);
                    suggestions.searching = true;
                    Some(suggestions)
                }
            }
        } else if harness == Harness::Codex
            && let Some((range, query)) = mentions::query_at(&text, cursor, '$')
        {
            let token = format!("${query}");
            let skills = commands_matching(&token, &commands);
            (!skills.is_empty()).then(|| {
                found(
                    SuggestionKind::Commands,
                    range,
                    token,
                    skills.into_iter().map(Suggestion::Command).collect(),
                )
            })
        } else if harness == Harness::Omp
            && let Some((range, query)) = mentions::query_at(&text, cursor, '^')
        {
            let models = model_tags(self.completion_models(cx), &query);
            (!models.is_empty()).then(|| found(SuggestionKind::Models, range, query, models))
        } else if let Some((range, query, items)) =
            command_argument_suggestions(&text, cursor, &commands, harness)
        {
            Some(found(SuggestionKind::Commands, range, query, items))
        } else {
            None
        };
        match file_search {
            Some(Some(query)) => self.search_files(query, cx),
            Some(None) => {}
            None => {
                self.completion_mut()
                    .mention_cancel
                    .store(true, Ordering::Relaxed);
                self.completion_mut()._mention_search = Task::ready(());
            }
        }
        let completion = self.completion();
        if let Some(suggestions) = &completion.suggestions {
            completion
                .suggestion_scroll
                .scroll_to_item(suggestions.selected, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// Searches the folder's files off the main thread. A newer query
    /// cancels the one still running, and the search waits a moment so fast
    /// typing searches once.
    fn search_files(&mut self, query: String, cx: &mut Context<Self>) {
        self.completion_mut()
            .mention_cancel
            .store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.completion_mut().mention_cancel = cancel.clone();
        self.ensure_mention_index(cx);
        let Some(index) = self.completion_mut().mention_index.clone() else {
            // The search runs once the index is built.
            self.completion_mut()._mention_search = Task::ready(());
            let completion = self.completion_mut();
            if let Some(suggestions) = &mut completion.suggestions {
                suggestions.searching = completion.mention_index_building;
            }
            return;
        };
        let cancelled = cancel.clone();
        self.completion_mut()._mention_search = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MENTION_SEARCH_DELAY).await;
            let executor = cx.background_executor().clone();
            let matches = cx
                .background_spawn({
                    let query = query.clone();
                    async move {
                        index
                            .search(&query, MAX_FILE_SUGGESTIONS, &cancel, executor)
                            .await
                    }
                })
                .await;
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            let early_key = this.update(cx, |this, cx| {
                let suggestions =
                    this.completion_mut()
                        .suggestions
                        .as_mut()
                        .filter(|suggestions| {
                            suggestions.kind == SuggestionKind::Files && suggestions.query == query
                        })?;
                suggestions.items = matches
                    .into_iter()
                    .map(|found| Suggestion::File {
                        path: found.string.into(),
                        positions: found.positions,
                    })
                    .collect();
                suggestions.selected = 0;
                suggestions.moved = false;
                suggestions.searching = false;
                let early_key = suggestions.early_key.take();
                this.completion_mut()
                    .suggestion_scroll
                    .scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
                early_key
            });
            // The view or its window may be closed by now.
            if let Ok(Some((key, window))) = early_key {
                window
                    .update(cx, |_, window, cx| {
                        this.update(cx, |this, cx| this.take_early_key(key, window, cx))
                    })
                    .ok();
            }
        });
    }

    /// Lists the session folder's files in the background, again once the
    /// list is old enough to miss files the agent made.
    fn ensure_mention_index(&mut self, cx: &mut Context<Self>) {
        let fresh = mention_index_is_fresh(
            self.completion_mut().mention_index_built,
            cx.background_executor().now(),
        );
        if fresh || self.completion_mut().mention_index_building {
            return;
        }
        let Some(fs) = AppState::try_global(cx).map(|app_state| app_state.fs.clone()) else {
            return;
        };
        let Some(root) = self.completion_root(cx) else {
            return;
        };
        let expected_root = root.clone();
        self.completion_mut().mention_index_building = true;
        self.completion_mut()._mention_index_task = cx.spawn(async move |this, cx| {
            let index = cx
                .background_spawn(FileIndex::build(fs, root, mentions::MAX_INDEXED_FILES))
                .await;
            this.update(cx, |this, cx| {
                if this.completion_root(cx).as_deref() != Some(expected_root.as_path()) {
                    return;
                }
                this.completion_mut().mention_index = Some(Arc::new(index));
                this.completion_mut().mention_index_built = Some(cx.background_executor().now());
                this.completion_mut().mention_index_building = false;
                if let Some(query) = this
                    .completion_mut()
                    .suggestions
                    .as_ref()
                    .filter(|suggestions| suggestions.kind == SuggestionKind::Files)
                    .map(|suggestions| suggestions.query.clone())
                {
                    this.search_files(query, cx);
                }
            })
            .ok();
        });
    }

    fn has_open_suggestions(&self, cx: &App) -> bool {
        self.completion()
            .suggestions
            .as_ref()
            .is_some_and(|suggestions| {
                !suggestions.items.is_empty()
                    && suggestions.text == self.completion_editor().read(cx).text(cx)
            })
    }

    /// Whether the files for what is typed now are not found yet.
    fn is_searching_files(&self, cx: &App) -> bool {
        self.completion()
            .suggestions
            .as_ref()
            .is_some_and(|suggestions| {
                suggestions.searching
                    && suggestions.text == self.completion_editor().read(cx).text(cx)
            })
    }

    /// Has a key wait for the files that are searched for; false when there is no search. Until
    /// then the list holds what was found for an older query, or nothing.
    fn wait_for_files(&mut self, key: EarlyKey, window: &Window, cx: &App) -> bool {
        if !self.is_searching_files(cx) {
            return false;
        }
        if let Some(suggestions) = &mut self.completion_mut().suggestions {
            suggestions.early_key = Some((key, window.window_handle()));
        }
        true
    }

    /// Takes the suggestions away; false when the user had nothing to close.
    fn close_suggestions(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(suggestions) = self.completion_mut().suggestions.take() else {
            return false;
        };
        cx.notify();
        suggestions.early_key.is_some() || self.shows(&suggestions)
    }

    /// Whether `suggestions` are drawn: an `@word` that no file matches has no list.
    fn shows(&self, suggestions: &Suggestions) -> bool {
        !suggestions.items.is_empty() || self.completion().suggestions_loading.placeholder_visible()
    }

    /// Moves the highlighted suggestion; false when no list is open, so the
    /// key moves the cursor instead.
    fn move_suggestion(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        if !self.has_open_suggestions(cx) {
            return false;
        }
        let completion = self.completion_mut();
        let Some(suggestions) = completion.suggestions.as_mut() else {
            return false;
        };
        if matches!(suggestions.items.as_slice(), [Suggestion::CommandHint(_)]) {
            return false;
        }
        suggestions.selected =
            stepped_selection(suggestions.selected, step, suggestions.items.len());
        suggestions.moved = true;
        completion
            .suggestion_scroll
            .scroll_to_item(suggestions.selected, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    fn enter_takes_suggestion(&self) -> bool {
        let Some(suggestions) = &self.completion().suggestions else {
            return false;
        };
        match suggestions.items.get(suggestions.selected) {
            Some(Suggestion::Command(command)) => {
                let invocation = command.invocation();
                invocation != suggestions.query
                    && (suggestions.moved
                        || invocation
                            .to_lowercase()
                            .starts_with(&suggestions.query.to_lowercase()))
            }
            Some(Suggestion::CommandOption(value)) => {
                let option = value.to_lowercase();
                let typed =
                    !suggestions.query.is_empty() && option.contains(suggestions.query.as_str());
                option != suggestions.query && (suggestions.moved || typed)
            }
            Some(Suggestion::CommandHint(_)) => false,
            Some(Suggestion::File { .. } | Suggestion::Model { .. }) => true,
            // Enter sends; Tab or a click takes a language.
            Some(Suggestion::Language(_)) => false,
            None => false,
        }
    }

    /// Puts the selected suggestion in the composer if a list is open.
    fn accept_open_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_open_suggestions(cx)
            && let Some(selected) = self
                .completion()
                .suggestions
                .as_ref()
                .map(|suggestions| suggestions.selected)
        {
            self.accept_suggestion(selected, window, cx);
        }
    }

    fn choose_selected_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(selected) = self
            .completion()
            .suggestions
            .as_ref()
            .map(|suggestions| suggestions.selected)
        {
            self.choose_suggestion(selected, window, cx);
        }
    }

    fn choose_suggestion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Suggestion::CommandHint(_)) = self
            .completion()
            .suggestions
            .as_ref()
            .and_then(|suggestions| suggestions.items.get(index))
        {
            return;
        }
        self.accept_suggestion(index, window, cx);
        self.after_choosing(window, cx);
    }

    fn accept_suggestion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(suggestions) = self.completion_mut().suggestions.take() else {
            return;
        };
        let Some(item) = suggestions.items.get(index) else {
            self.completion_mut().suggestions = Some(suggestions);
            return;
        };
        if matches!(item, Suggestion::CommandHint(_)) {
            self.completion_mut().suggestions = Some(suggestions);
            return;
        }
        let accepted_command = matches!(item, Suggestion::Command(_));
        let replacement = suggestion_text(item);
        let language = match item {
            Suggestion::Language(language) => Some(language.word.clone()),
            Suggestion::Command(_)
            | Suggestion::CommandOption(_)
            | Suggestion::CommandHint(_)
            | Suggestion::File { .. }
            | Suggestion::Model { .. } => None,
        };
        let range = suggestions.range;
        let cursor = MultiBufferOffset(range.start + replacement.len());
        self.completion_editor().update(cx, |editor, cx| {
            editor.transact(window, cx, |editor, window, cx| {
                editor.edit(
                    [(
                        MultiBufferOffset(range.start)..MultiBufferOffset(range.end),
                        replacement,
                    )],
                    cx,
                );
                editor.change_selections(Default::default(), window, cx, |selections| {
                    selections.select_ranges([cursor..cursor])
                });
                if language.is_some() {
                    code_blocks::new_line(editor, window, cx);
                }
            });
        });
        if let Some(word) = language {
            code_blocks::remember_language(word, cx);
        }
        // The edit opened no new list, and the one just used stays closed.
        self.completion_mut().suggestions = None;
        if accepted_command {
            self.update_suggestions(cx);
        }
        window.focus(&self.completion_editor().focus_handle(cx), cx);
        cx.notify();
    }

    /// The list of what the composer can complete, above it: commands with
    /// their arguments, files, or models.
    fn render_suggestions(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let suggestions = self
            .completion()
            .suggestions
            .as_ref()
            .filter(|suggestions| self.shows(suggestions))?;
        if suggestions.items.is_empty() {
            return Some(
                v_flex()
                    .id("composer-suggestions")
                    .popup_surface(cx)
                    .px(SUGGESTION_LIST_PADDING)
                    .py(SUGGESTION_LIST_PADDING)
                    .child(
                        h_flex()
                            .h(LIST_ROW_HEIGHT)
                            .px(px(8.))
                            .gap(px(8.))
                            .child(
                                h_flex()
                                    .w(px(16.))
                                    .h(px(16.))
                                    .flex_none()
                                    .justify_center()
                                    .child(self.suggestion_spinner(cx)),
                            )
                            .child(
                                Label::new("Searching files…")
                                    .size(LabelSize::Small)
                                    .color(Color::Placeholder),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let items = suggestions.items.clone();
        let selected = suggestions.selected;
        let count = items.len();
        let max_height = self.suggestion_list_max_height(window, cx);
        if count == 1 {
            if let Some(item) = items.first().cloned() {
                return Some(
                    v_flex()
                        .id("composer-suggestions")
                        .popup_surface(cx)
                        .px(SUGGESTION_LIST_PADDING)
                        .py(SUGGESTION_LIST_PADDING)
                        .min_h_0()
                        .when_some(max_height, |this, max_height| this.max_h(max_height))
                        .child(
                            div()
                                .debug_selector(|| "composer-suggestion-list".into())
                                .w_full()
                                .min_w_0()
                                .child(row::render_suggestion(0, &item, true, true, cx)),
                        )
                        .into_any_element(),
                );
            }
        }
        let hints = hint_texts(&items);
        let selected_hint_text = selected_hint(&items, selected);
        let hint_height = hint_area_height(&hints, window, cx);
        let hint_below_rows = self.suggestion_hint_below(window, cx);
        let desired_rows = suggestion_rows_height(count);
        let rows_height = max_height.map_or(desired_rows, |max_height| {
            desired_rows.min((max_height - SUGGESTION_LIST_PADDING * 2.).max(px(0.)))
        });
        let list = uniform_list(
            "composer-suggestion-list",
            count,
            cx.processor(move |_: &mut Self, range: Range<usize>, _, cx| {
                range
                    .filter_map(|index| {
                        let item = items.get(index)?;
                        Some(row::render_suggestion(
                            index,
                            item,
                            index == selected,
                            false,
                            cx,
                        ))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .debug_selector(|| "composer-suggestion-list".into())
        .track_scroll(&self.completion().suggestion_scroll)
        .h(rows_height)
        .min_h_0();
        let rows = div()
            .w_full()
            .min_h_0()
            .custom_scrollbars(
                Scrollbars::new(ScrollAxes::Vertical)
                    .tracked_scroll_handle(&self.completion().suggestion_scroll),
                window,
                cx,
            )
            .child(list)
            .into_any_element();
        let hint_area = (!hints.is_empty()).then(|| {
            div()
                .debug_selector(|| "suggestion-hint".into())
                .flex_none()
                .h(hint_height)
                .px(px(8.))
                .pb(px(8.))
                .when_some(selected_hint_text, |this, hint| {
                    this.child(
                        Label::new(hint)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                })
                .into_any_element()
        });
        let mut children: Vec<AnyElement> = Vec::new();
        if hint_below_rows {
            children.push(rows);
            children.extend(hint_area);
        } else {
            children.extend(hint_area);
            children.push(rows);
        }
        Some(
            v_flex()
                .id("composer-suggestions")
                .popup_surface(cx)
                .px(SUGGESTION_LIST_PADDING)
                .py(SUGGESTION_LIST_PADDING)
                .min_h_0()
                .when_some(max_height, |this, max_height| this.max_h(max_height))
                .children(children)
                .into_any_element(),
        )
    }
}

/// The start of a command that is typed in front of other text, and what a chosen command
/// replaces. A command that is complete, with the text as its arguments, is not one.
fn command_before_text<'a>(
    text: &'a str,
    cursor: usize,
    commands: &[SlashCommand],
) -> Option<(Range<usize>, &'a str)> {
    let word = text.split(char::is_whitespace).next()?;
    let name = word.strip_prefix('/')?;
    if cursor > word.len() || commands.iter().any(|command| command.name == name) {
        return None;
    }
    let typed = text.get(..cursor).filter(|typed| !typed.is_empty())?;
    let end = if is_inside_a_command(&typed[1..], &word[cursor..], commands) {
        word.len()
    } else {
        cursor
    };
    // A chosen command brings a space of its own.
    let end = end + usize::from(text[end..].starts_with(' '));
    Some((0..end, typed))
}

/// Whether `rest`, which stands directly behind the `typed` part of a command, belongs to its name,
/// as the `w` of `/revi|w` does, or is the text the command was typed in front of.
fn is_inside_a_command(typed: &str, rest: &str, commands: &[SlashCommand]) -> bool {
    !typed.is_empty()
        && commands.iter().any(|command| {
            command.name.strip_prefix(typed).is_some_and(|missing| {
                let mut missing = missing.chars();
                rest.chars()
                    .all(|character| missing.any(|other| other == character))
            })
        })
}

/// The commands for a composer holding only a command name: `/name`, or
/// `$name` for Codex's skills. Names starting with what is typed come first,
/// then names containing it.
pub(crate) fn commands_matching(text: &str, commands: &[SlashCommand]) -> Vec<SlashCommand> {
    if text.contains(char::is_whitespace) {
        return Vec::new();
    }
    let (skills, query) = match text.strip_prefix('/') {
        Some(query) => (false, query),
        None if text.starts_with('$') => (true, text),
        None => return Vec::new(),
    };
    let query = query.to_lowercase();
    let (mut starting, containing): (Vec<_>, Vec<_>) = commands
        .iter()
        .filter(|command| command.name.starts_with('$') == skills)
        .filter(|command| command.name.to_lowercase().contains(&query))
        .cloned()
        .partition(|command| command.name.to_lowercase().starts_with(&query));
    starting.extend(containing);
    starting
}

/// omp's `^provider/id` tags for the models the session offers.
fn model_tags(option: Option<&ThreadOption>, query: &str) -> Vec<Suggestion> {
    let Some(option) = option else {
        return Vec::new();
    };
    let query = query.to_lowercase();
    option
        .choices
        .iter()
        .filter(|choice| choice.value.contains('/'))
        .filter(|choice| {
            choice.value.to_lowercase().contains(&query)
                || choice.name.to_lowercase().contains(&query)
        })
        .take(MAX_MODEL_SUGGESTIONS)
        .map(|choice| Suggestion::Model {
            value: choice.value.clone(),
            name: choice.name.clone(),
        })
        .collect()
}

pub(crate) fn mention_index_is_fresh(built: Option<Instant>, now: Instant) -> bool {
    built.is_some_and(|built| now.saturating_duration_since(built) < MENTION_INDEX_LIFETIME)
}

/// The selection `step` rows away in a list of `count`, wrapping around at
/// either end.
pub(crate) fn stepped_selection(selected: usize, step: isize, count: usize) -> usize {
    let Ok(count) = isize::try_from(count) else {
        return 0;
    };
    if count == 0 {
        return 0;
    }
    let selected = isize::try_from(selected).unwrap_or(0);
    usize::try_from(selected.saturating_add(step).rem_euclid(count)).unwrap_or(0)
}

/// What accepting `item` puts in the composer in place of what was typed.
pub(crate) fn suggestion_text(item: &Suggestion) -> String {
    match item {
        Suggestion::Command(command) => format!("{} ", command.invocation()),
        Suggestion::CommandOption(value) => format!("{value} "),
        Suggestion::CommandHint(command) => command.invocation(),
        Suggestion::File { path, .. } => mentions::mention_text(path),
        Suggestion::Model { value, .. } => format!("^{value} "),
        Suggestion::Language(language) => language.word.to_string(),
    }
}

#[cfg(test)]
mod tests;
