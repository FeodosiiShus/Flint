//! Uses the whole app at random, next to a simple model of what the user typed, and checks that no
//! edit is ever lost.
//!
//! Every edit, by the user or by another program, is a mark that occurs nowhere else. A mark is
//! alive until the user or that program removes it on purpose. As long as it is alive, it has to be
//! in a file on disk or in an open tab.
//!
//! A failure prints the seed and the shortest list of steps that was found. To repeat it, set
//! `SEED`, or pass the steps to [`replay`].

use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet},
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use editor::Editor;
use fs::{Fs as _, RemoveOptions, RenameOptions};
use gpui::{
    Action, AnyWindowHandle, BorrowAppContext as _, EntityId, Keystroke, Modifiers, MouseButton,
    Task, TestAppContext, TestDispatcher, VisualTestContext, WindowHandle,
};
use serde_json::json;
use settings::{AutosaveSetting, SettingsStore};
use util::path;
use workspace::{
    AppState, CloseProject, CloseWindow, MultiWorkspace, NewFile, OpenMode, OpenOptions,
    SERIALIZATION_THROTTLE_TIME, Save, SaveAll, SaveAs, SaveWithoutFormat, WorkspaceMatching,
    open_paths,
    pane::{
        ActivateNextItem, CloseActiveItem, CloseAllItems, CloseOtherItems, JoinAll,
        ReopenClosedItem, SplitDown, SplitRight,
    },
};

use super::tests::init_test;

const PROJECTS: [&str; 2] = [path!("/projects/first"), path!("/projects/second")];
const FILES: [&str; 4] = ["a.txt", "b.txt", "src/c.txt", "src/d.txt"];
const NEW_NAMES: [&str; 3] = ["new_a.txt", "new_b.txt", "src/new_c.txt"];
const STEPS_PER_RUN: usize = 50;
const RESTARTS_WITHOUT_LOSS: usize = 2;
/// Text is stored for a restart at most this long after it was typed: a first throttle can already
/// be running, and the text then waits for the next one.
const STORED_AFTER: Duration = SERIALIZATION_THROTTLE_TIME.saturating_mul(2);
const _: () = assert!(
    SERIALIZATION_THROTTLE_TIME.as_millis() <= 200,
    "a crash would lose more of what was just typed"
);
const TIME_TO_SHORTEN: Duration = Duration::from_secs(30);
const TIME_TO_LOOK_FOR_MORE_FAILURES: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    OpenFile(usize),
    NewFile,
    ReopenClosedTab,
    NextTab,
    TypeAtStart,
    TypeAtEnd,
    TypeOnNewLine,
    DeleteLine,
    Undo,
    Redo,
    Save,
    SaveWithoutFormat,
    SaveAs,
    SaveAll,
    ReloadFromDisk,
    CloseTab,
    CloseOtherTabs,
    CloseAllTabs,
    SplitRight,
    SplitDown,
    JoinPanes,
    DragTab(usize, usize),
    OpenProject(usize),
    NextProject,
    CloseProject,
    OpenWindow(usize),
    NextWindow,
    CloseWindow,
    SwitchToAnotherApp,
    Quit,
    Crash,
    Wait(u64),
    AgentAppends(usize),
    AgentReplaces(usize),
    AgentDeletes(usize),
    AgentRenames(usize, usize),
    AgentDeletesFolder,
    AgentSwitchesBranch,
    DelayFileEvents,
    DeliverFileEvents,
}

/// `ticks` is how much of the work the step started gets done before the next one. `None` finishes
/// everything that doesn't wait for time to pass.
#[derive(Clone, Copy, Debug)]
struct Move {
    step: Step,
    /// The answer to a question that is open, the file to open when no tab is, or the open file
    /// that another program changes.
    choice: usize,
    ticks: Option<usize>,
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((value ^ (value >> 31)) % limit as u64) as usize
    }
}

#[derive(Clone, Copy, PartialEq)]
enum OtherPrograms {
    None,
    ChangeFiles,
}

fn random_moves(seed: u64, count: usize, other_programs: OtherPrograms) -> Vec<Move> {
    let mut random = Random(seed);
    let files = PROJECTS.len() * FILES.len();
    (0..count)
        .map(|_| {
            // The steps of other programs come last.
            let kinds = match other_programs {
                OtherPrograms::None => 86,
                OtherPrograms::ChangeFiles => 100,
            };
            let step = match random.below(kinds) {
                0..=9 => Step::OpenFile(random.below(files)),
                10..=12 => Step::NewFile,
                13..=14 => Step::ReopenClosedTab,
                15..=16 => Step::NextTab,
                17..=23 => Step::TypeAtStart,
                24..=30 => Step::TypeAtEnd,
                31..=34 => Step::TypeOnNewLine,
                35 => Step::DeleteLine,
                36..=38 => Step::Undo,
                39 => Step::Redo,
                40..=42 => Step::Save,
                43 => Step::SaveWithoutFormat,
                44 => Step::SaveAs,
                45 => Step::SaveAll,
                46 => Step::ReloadFromDisk,
                47..=49 => Step::CloseTab,
                50 => Step::CloseOtherTabs,
                51..=52 => Step::CloseAllTabs,
                53..=54 => Step::SplitRight,
                55 => Step::SplitDown,
                56 => Step::JoinPanes,
                57..=59 => Step::DragTab(random.below(8), random.below(8)),
                60..=61 => Step::OpenProject(random.below(PROJECTS.len())),
                62 => Step::NextProject,
                63 => Step::CloseProject,
                64 => Step::OpenWindow(random.below(PROJECTS.len())),
                65..=66 => Step::NextWindow,
                67 => Step::CloseWindow,
                68..=69 => Step::SwitchToAnotherApp,
                70..=71 => Step::Quit,
                72..=74 => Step::Crash,
                75..=85 => Step::Wait([50, 150, 300, 600, 20_000][random.below(5)]),
                86..=88 => Step::AgentAppends(random.below(files)),
                89..=91 => Step::AgentReplaces(random.below(files)),
                92 => Step::AgentDeletes(random.below(files)),
                93..=94 => Step::AgentRenames(random.below(files), random.below(files)),
                95 => Step::AgentDeletesFolder,
                96 => Step::AgentSwitchesBranch,
                97 => Step::DelayFileEvents,
                _ => Step::DeliverFileEvents,
            };
            let ticks = (random.below(4) == 0).then(|| random.below(30));
            Move {
                step,
                choice: random.below(24),
                ticks,
            }
        })
        .collect()
}

/// Why a mark doesn't have to exist any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    RemovedByUser,
    ReloadedByUser,
    Discarded,
    Overwritten,
    RemovedByAgent,
    TypedJustBeforeCrash,
}

/// Shows that the model doesn't excuse every loss.
#[derive(Clone, Debug, Default)]
struct Tally {
    typed: usize,
    written_by_agent: usize,
    given_up: BTreeMap<Reason, usize>,
    alive_at_the_end: usize,
    /// Marks that were only in a tab when the app ended, and had to come back from the database.
    restored: usize,
    restored_with_project: usize,
    answers: BTreeMap<&'static str, usize>,
}

impl Tally {
    fn add(&mut self, other: Tally) {
        self.typed += other.typed;
        self.written_by_agent += other.written_by_agent;
        self.alive_at_the_end += other.alive_at_the_end;
        self.restored += other.restored;
        self.restored_with_project += other.restored_with_project;
        for (reason, count) in other.given_up {
            *self.given_up.entry(reason).or_default() += count;
        }
        for (answer, count) in other.answers {
            *self.answers.entry(answer).or_default() += count;
        }
    }
}

struct Tab {
    window: WindowHandle<MultiWorkspace>,
    workspace: EntityId,
    roots: Vec<PathBuf>,
    pane: EntityId,
    item: EntityId,
    path: Option<PathBuf>,
    text: String,
    painted_text: Option<String>,
    is_dirty: bool,
    has_conflict: bool,
    is_active_in_pane: bool,
    is_shown: bool,
    is_active: bool,
}

/// Text of a window or a project that closed without a question.
#[derive(Clone, Debug)]
struct Stored {
    roots: Vec<PathBuf>,
    returns_at_launch: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ClosingKind {
    Tabs,
    Project,
    App,
}

/// The tabs that the user asked to close.
#[derive(Clone)]
struct Closing {
    items: BTreeSet<EntityId>,
    kind: ClosingKind,
}

struct Usage<'a> {
    cx: &'a mut TestAppContext,
    app_state: Arc<AppState>,
    alive: BTreeMap<String, Instant>,
    stored: BTreeMap<String, Stored>,
    next_mark: usize,
    last_tabs: Vec<Tab>,
    closing: Option<Closing>,
    quitting: Option<Task<bool>>,
    file_events_are_delayed: bool,
    /// Nothing is left to do until time passes or something happens.
    is_idle: bool,
    log: Vec<String>,
    tally: Tally,
}

fn marks(text: &str) -> BTreeSet<String> {
    let mut marks = BTreeSet::new();
    for piece in text.split_inclusive(';') {
        let Some(body) = piece.strip_suffix(';') else {
            continue;
        };
        let digits = body.chars().rev().take_while(char::is_ascii_digit).count();
        let Some(start) = body.len().checked_sub(digits + 1) else {
            continue;
        };
        if digits > 0 && matches!(body.as_bytes()[start], b'u' | b'a') {
            marks.insert(piece[start..].to_string());
        }
    }
    marks
}

fn workspace_windows(cx: &TestAppContext) -> Vec<WindowHandle<MultiWorkspace>> {
    cx.windows()
        .into_iter()
        .filter_map(|window| window.downcast::<MultiWorkspace>())
        .collect()
}

impl<'a> Usage<'a> {
    async fn start(seed: u64, cx: &'a mut TestAppContext) -> Self {
        let app_state = init_test(cx);
        let autosave = match seed % 4 {
            0 | 1 => None,
            2 => Some(AutosaveSetting::Off),
            _ => Some(AutosaveSetting::OnFocusChange),
        };
        cx.update(|cx| {
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.editor.cursor_blink = Some(false);
                    if let Some(autosave) = autosave {
                        settings.workspace.autosave = Some(autosave);
                    }
                });
            });
        });
        let mut this = Self {
            cx,
            app_state,
            alive: BTreeMap::new(),
            stored: BTreeMap::new(),
            next_mark: 0,
            last_tabs: Vec::new(),
            closing: None,
            quitting: None,
            file_events_are_delayed: false,
            is_idle: true,
            log: vec![format!("start with autosave {autosave:?}")],
            tally: Tally::default(),
        };
        let fs = this.app_state.fs.as_fake();
        for project in PROJECTS {
            fs.insert_tree(project, json!({ ".git": {}, "src": {} }))
                .await;
        }
        for file in 0..PROJECTS.len() * FILES.len() {
            let text = format!("{}\n", this.new_mark());
            fs.insert_file(file_path(file), text.into_bytes()).await;
        }
        this.cx.run_until_parked();
        this.open_in_new_window(PROJECTS[0]).await;
        this.cx.run_until_parked();
        this.cx.executor().advance_clock(STORED_AFTER);
        this.cx.run_until_parked();
        this.last_tabs = this.tabs();
        this
    }

    fn now(&self) -> Instant {
        self.cx.executor().now()
    }

    fn new_mark(&mut self) -> String {
        self.next_mark += 1;
        self.tally.written_by_agent += 1;
        let mark = format!("a{};", self.next_mark);
        self.alive.insert(mark.clone(), self.now());
        mark
    }

    fn files(&self) -> BTreeMap<PathBuf, String> {
        self.app_state
            .fs
            .as_fake()
            .files_with_contents(Path::new(path!("/projects")))
            .into_iter()
            .filter(|(path, _)| !path.components().any(|part| part.as_os_str() == ".git"))
            .map(|(path, content)| (path, String::from_utf8_lossy(&content).into_owned()))
            .collect()
    }

    fn marks_on_disk(&self) -> BTreeSet<String> {
        self.files().values().flat_map(|text| marks(text)).collect()
    }

    fn window(&mut self) -> Option<WindowHandle<MultiWorkspace>> {
        let windows = workspace_windows(self.cx);
        let active = self.cx.read(|cx| cx.active_window());
        if let Some(window) = windows
            .iter()
            .find(|window| Some(AnyWindowHandle::from(**window)) == active)
        {
            return Some(*window);
        }
        let window = *windows.last()?;
        window
            .update(self.cx, |_, window, _| window.activate_window())
            .ok()?;
        self.cx.run_until_parked();
        Some(window)
    }

    fn tabs(&self) -> Vec<Tab> {
        let mut tabs = Vec::new();
        let active_window = self.cx.read(|cx| cx.active_window());
        for window in workspace_windows(self.cx) {
            let read = window.read_with(self.cx, |multi_workspace, cx| {
                for workspace_entity in multi_workspace.workspaces() {
                    let workspace = workspace_entity.read(cx);
                    let is_shown = workspace_entity == multi_workspace.workspace();
                    for pane_entity in workspace.panes() {
                        let pane = pane_entity.read(cx);
                        let active_item = pane.active_item().map(|item| item.item_id());
                        for item in pane.items() {
                            let Some(editor) = item.downcast::<Editor>() else {
                                continue;
                            };
                            let Some(buffer) = editor.read(cx).buffer().read(cx).as_singleton()
                            else {
                                continue;
                            };
                            let is_active_in_pane = active_item == Some(item.item_id());
                            tabs.push(Tab {
                                window,
                                workspace: workspace_entity.entity_id(),
                                roots: workspace
                                    .root_paths(cx)
                                    .iter()
                                    .map(|root| root.to_path_buf())
                                    .collect(),
                                pane: pane_entity.entity_id(),
                                item: item.item_id(),
                                path: project::File::from_dyn(buffer.read(cx).file()).map(|file| {
                                    use language::LocalFile as _;
                                    file.abs_path(cx)
                                }),
                                text: buffer.read(cx).text(),
                                painted_text: editor.read(cx).painted_text(),
                                is_dirty: item.is_dirty(cx),
                                has_conflict: item.has_conflict(cx),
                                is_active_in_pane,
                                is_shown,
                                is_active: is_active_in_pane
                                    && is_shown
                                    && workspace.active_pane() == pane_entity
                                    && active_window == Some(window.into()),
                            });
                        }
                    }
                }
            });
            read.expect("the window is open");
        }
        tabs
    }

    fn active_text(&self) -> Option<String> {
        self.tabs()
            .into_iter()
            .find(|tab| tab.is_active)
            .map(|tab| tab.text)
    }

    async fn open_in_new_window(&mut self, project: &str) {
        let app_state = self.app_state.clone();
        let opened = self
            .cx
            .update(|cx| {
                open_paths(
                    &[PathBuf::from(project)],
                    app_state,
                    OpenOptions {
                        workspace_matching: WorkspaceMatching::None,
                        ..Default::default()
                    },
                    cx,
                )
            })
            .await;
        opened.expect("the project opens");
    }

    fn dispatch(&mut self, action: impl Action) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        window
            .update(self.cx, |_, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx)
            })
            .is_ok()
    }

    /// Runs what the last step started, and ends the app as soon as it is ready to quit.
    async fn settle(&mut self, ticks: Option<usize>) -> Result<(), String> {
        self.is_idle = ticks.is_none();
        let mut left = ticks.unwrap_or(usize::MAX);
        loop {
            if self.quitting.as_ref().is_some_and(|task| task.is_ready())
                && let Some(task) = self.quitting.take()
            {
                if task.await {
                    self.log.push("the app quits and starts again".into());
                    return self.end_and_launch(false).await;
                }
                self.log.push("the app stays open".into());
            }
            if left == 0 || !self.cx.executor().tick() {
                break;
            }
            left -= 1;
        }
        if workspace_windows(self.cx).is_empty() {
            self.log
                .push("the last window closed, the app starts again".into());
            return self.end_and_launch(false).await;
        }
        Ok(())
    }

    fn asks(&self) -> bool {
        self.cx.has_pending_prompt() || self.cx.did_prompt_for_new_path()
    }

    /// Files and the database stay as they are at this moment. Whatever the ended app would still
    /// do is thrown away.
    async fn end_and_launch(&mut self, crashed: bool) -> Result<(), String> {
        self.quitting = None;
        // A project that was about to close may already have left the session. Its text is stored
        // and comes back with the project.
        let closing_projects = self
            .closing
            .take()
            .filter(|closing| closing.kind != ClosingKind::Tabs)
            .map(|closing| {
                self.tabs()
                    .into_iter()
                    .filter(|tab| closing.items.contains(&tab.item) && !tab.roots.is_empty())
                    .map(|tab| (tab.roots, marks(&tab.text)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for tab in &mut self.last_tabs {
            tab.roots.clear();
        }
        let ended_at = self.now();
        let files = self.files();
        let database = db::AppDatabase::test_new();
        let source = self.cx.read(|cx| db::AppDatabase::global(cx).clone());
        database
            .0
            .write(move |destination| source.backup_main(destination))
            .await
            .map_err(|error| format!("copying the database: {error:#}"))?;

        let fs = self.app_state.fs.as_fake();
        fs.clear_buffered_events();
        while self.asks() {
            if self.cx.did_prompt_for_new_path() {
                self.cx.simulate_new_path_selection(|_| None);
            } else {
                self.answer_prompt(answers_that_change_nothing);
            }
        }
        for window in workspace_windows(self.cx) {
            window
                .update(self.cx, |_, window, _| window.remove_window())
                .ok();
        }
        self.cx.run_until_parked();
        while self.asks() {
            if self.cx.did_prompt_for_new_path() {
                self.cx.simulate_new_path_selection(|_| None);
            } else {
                self.answer_prompt(answers_that_change_nothing);
            }
            self.cx.run_until_parked();
        }
        let files_after = self.files();
        for path in files_after.keys() {
            if !files.contains_key(path) {
                fs.remove_file(path, RemoveOptions::default())
                    .await
                    .map_err(|error| error.to_string())?;
            }
        }
        for (path, text) in &files {
            if files_after.get(path) != Some(text) {
                if let Some(folder) = path.parent() {
                    self.app_state
                        .fs
                        .create_dir(folder)
                        .await
                        .map_err(|error| error.to_string())?;
                }
                fs.insert_file(path, text.clone().into_bytes()).await;
            }
        }
        fs.unpause_events_and_flush();
        self.file_events_are_delayed = false;

        self.cx.update(|cx| {
            cx.set_global(database);
            self.app_state.session.update(cx, |app_session, _| {
                let last_session = app_session.id().to_string();
                app_session.replace_session_for_test(session::Session::test_with_old_session(
                    last_session,
                ));
            });
        });
        crate::restore_or_create_workspace(self.app_state.clone(), &mut self.cx.to_async())
            .await
            .map_err(|error| format!("restoring the windows: {error:#}"))?;
        self.cx.run_until_parked();

        let seen = self.seen_marks();
        let on_disk = self.marks_on_disk();
        self.tally.restored += self
            .alive
            .keys()
            .filter(|mark| seen.contains(*mark) && !on_disk.contains(*mark))
            .count();
        for stored in self.stored.values_mut() {
            stored.returns_at_launch = false;
        }
        if crashed {
            let not_stored_yet = self
                .alive
                .iter()
                .filter(|(mark, typed_at)| {
                    !seen.contains(*mark)
                        && !self.stored.contains_key(*mark)
                        && ended_at.duration_since(**typed_at) < STORED_AFTER
                })
                .map(|(mark, _)| mark.clone())
                .collect::<Vec<_>>();
            self.give_up(Reason::TypedJustBeforeCrash, not_stored_yet);
        }
        for (roots, marks) in closing_projects {
            for mark in marks.difference(&seen) {
                self.stored.entry(mark.clone()).or_insert_with(|| Stored {
                    roots: roots.clone(),
                    returns_at_launch: false,
                });
            }
        }
        for mark in &seen {
            self.stored.remove(mark);
        }
        self.stored.retain(|_, stored| !stored.roots.is_empty());
        Ok(())
    }

    fn seen_marks(&self) -> BTreeSet<String> {
        let mut seen = self.marks_on_disk();
        for tab in self.tabs() {
            seen.extend(marks(&tab.text));
        }
        seen
    }

    fn give_up(&mut self, reason: Reason, marks: impl IntoIterator<Item = String>) {
        for mark in marks {
            self.stored.remove(&mark);
            if self.alive.remove(&mark).is_some() {
                *self.tally.given_up.entry(reason).or_default() += 1;
            }
        }
    }

    /// Marks that another program took off the disk, unless they are in a tab with unsaved edits:
    /// there the user decides which side stays.
    fn removed_by_agent(&mut self, before: &BTreeMap<PathBuf, String>) {
        let after = self.marks_on_disk();
        let mut kept = after;
        for tab in self.tabs() {
            let is_unsaved = tab.is_dirty || tab.has_conflict;
            let was_written = tab
                .path
                .as_ref()
                .is_some_and(|path| before.get(path) == Some(&tab.text));
            if is_unsaved && !was_written {
                kept.extend(marks(&tab.text));
            }
        }
        let removed = before
            .values()
            .flat_map(|text| marks(text))
            .filter(|mark| !kept.contains(mark))
            .collect::<Vec<_>>();
        self.give_up(Reason::RemovedByAgent, removed);
    }

    /// Lets the user change the text of the active tab on purpose.
    fn edit(&mut self, edit: impl FnOnce(&mut Self)) {
        let before = self.active_text().map(|text| marks(&text));
        edit(self);
        let after = self.active_text().map(|text| marks(&text));
        let (Some(before), Some(after)) = (before, after) else {
            return;
        };
        self.give_up(
            Reason::RemovedByUser,
            before.difference(&after).cloned().collect::<Vec<_>>(),
        );
        let now = self.now();
        for mark in after.difference(&before) {
            self.alive.insert(mark.clone(), now);
        }
    }

    fn type_text(&mut self, move_cursor: Option<Box<dyn Action>>) -> Result<(), String> {
        let Some(window) = self.window() else {
            return Ok(());
        };
        if self.active_text().is_none() {
            return Ok(());
        }
        self.next_mark += 1;
        self.tally.typed += 1;
        let mark = format!("u{};", self.next_mark);
        self.log.push(format!("  types {mark}"));
        self.edit(|this| {
            window
                .update(this.cx, |_, window, cx| {
                    if let Some(action) = move_cursor {
                        window.dispatch_action(action, cx);
                    }
                })
                .ok();
            // As an input method enters a word. Every key would draw a frame of its own.
            let keystroke = Keystroke {
                key: "u".into(),
                key_char: Some(mark.clone()),
                ..Default::default()
            };
            this.cx.dispatch_keystroke(window.into(), keystroke);
        });
        if self.alive.contains_key(&mark) {
            Ok(())
        } else {
            Err(format!("{mark} was typed, but is not in the active tab"))
        }
    }

    fn start_closing(&mut self, choose: impl Fn(&Tab, &Tab) -> bool) {
        let tabs = self.tabs();
        let Some(active) = tabs.iter().find(|tab| tab.is_active) else {
            return;
        };
        self.closing = Some(Closing {
            items: tabs
                .iter()
                .filter(|tab| choose(tab, active))
                .map(|tab| tab.item)
                .collect(),
            kind: ClosingKind::Tabs,
        });
    }

    fn start_closing_projects(&mut self, choose: impl Fn(&Tab) -> bool) {
        self.closing = Some(Closing {
            items: self
                .tabs()
                .iter()
                .filter(|tab| choose(tab))
                .map(|tab| tab.item)
                .collect(),
            kind: ClosingKind::Project,
        });
    }

    fn answer_prompt(&mut self, choose: fn(&'static [&'static str]) -> &'static str) {
        let Some((message, _)) = self.cx.pending_prompt() else {
            return;
        };
        let answer = choose(answers_to(&message));
        self.cx.simulate_prompt_answer(answer);
    }

    fn answer(&mut self, choice: usize) {
        if self.cx.did_prompt_for_new_path() {
            self.choose_new_path(choice);
            return;
        }
        let Some((message, detail)) = self.cx.pending_prompt() else {
            return;
        };
        let answers = answers_to(&message);
        let answer = answers[choice % answers.len()];
        self.log.push(format!("  {message:?}: {answer}"));
        *self.tally.answers.entry(answer).or_default() += 1;

        let tabs = self.tabs();
        let closing = self
            .closing
            .as_ref()
            .map(|closing| closing.items.clone())
            .unwrap_or_default();
        let is_asked = |tab: &Tab| {
            let name = tab
                .path
                .as_ref()
                .and_then(|path| path.file_name())
                .map_or("untitled", |name| name.to_str().unwrap_or_default());
            let is_named = if message.contains("contains unsaved edits") {
                match &tab.path {
                    Some(_) => message.contains(name),
                    None => message.starts_with("This buffer"),
                }
            } else {
                detail.is_empty() || detail.lines().any(|line| line == name)
            };
            tab.is_active_in_pane && (tab.is_dirty || tab.has_conflict) && is_named
        };
        let mut asked = tabs.iter().filter(|tab| is_asked(tab)).collect::<Vec<_>>();
        if asked.iter().any(|tab| tab.is_active) {
            asked.retain(|tab| tab.is_active);
        }
        let on_disk = self.files();
        match answer {
            "Discard all" => {
                let discarded = tabs
                    .iter()
                    .filter(|tab| closing.contains(&tab.item) && tab.is_dirty)
                    .collect::<Vec<_>>();
                self.give_up_tabs(&tabs, &discarded);
            }
            "Don't Save" | "Close" | "Close Without Saving" => {
                self.give_up_tabs(&tabs, &asked);
            }
            "Discard Edits" => {
                let on_disk = self.marks_on_disk();
                for tab in asked {
                    let gone = marks(&tab.text)
                        .difference(&on_disk)
                        .cloned()
                        .collect::<Vec<_>>();
                    self.give_up(Reason::Discarded, gone);
                }
            }
            "Overwrite" | "Save" if !message.contains("contains unsaved edits") => {
                for tab in asked {
                    if let Some(text) = tab.path.as_ref().and_then(|path| on_disk.get(path)) {
                        let kept = marks(&tab.text);
                        self.give_up(
                            Reason::Overwritten,
                            marks(text).difference(&kept).cloned().collect::<Vec<_>>(),
                        );
                    }
                }
            }
            _ => {}
        }
        self.cx.simulate_prompt_answer(answer);
    }

    /// What is only in the closed tabs is gone. A file that another tab shows keeps its text.
    fn give_up_tabs(&mut self, tabs: &[Tab], discarded: &[&Tab]) {
        let mut kept = self.marks_on_disk();
        for tab in tabs {
            if !discarded.iter().any(|discarded| discarded.item == tab.item) {
                kept.extend(marks(&tab.text));
            }
        }
        for tab in discarded {
            let gone = marks(&tab.text)
                .difference(&kept)
                .cloned()
                .collect::<Vec<_>>();
            self.give_up(Reason::Discarded, gone);
        }
    }

    fn choose_new_path(&mut self, choice: usize) {
        if choice.is_multiple_of(4) {
            self.log.push("  no name chosen".into());
            self.cx.simulate_new_path_selection(|_| None);
            return;
        }
        let project = PROJECTS[choice % PROJECTS.len()];
        let path = Path::new(project).join(NEW_NAMES[choice % NEW_NAMES.len()]);
        self.log.push(format!("  name: {}", path.display()));
        // The system asks before it returns the name of an existing file, so its text is replaced
        // on purpose, together with the tab that shows it.
        let saved = self
            .tabs()
            .into_iter()
            .filter(|tab| tab.is_active)
            .flat_map(|tab| marks(&tab.text))
            .collect::<BTreeSet<_>>();
        let mut replaced = self
            .files()
            .get(&path)
            .map(|text| marks(text))
            .unwrap_or_default();
        for tab in self.tabs() {
            if tab.path.as_ref() == Some(&path) {
                replaced.extend(marks(&tab.text));
            }
        }
        self.give_up(
            Reason::Overwritten,
            replaced.difference(&saved).cloned().collect::<Vec<_>>(),
        );
        self.cx.simulate_new_path_selection(|_| Some(path));
    }

    fn drag_tab(&mut self, from: usize, to: usize) {
        let Some(window) = self.window() else {
            return;
        };
        let mut cx = VisualTestContext::from_window(window.into(), self.cx);
        let mut tabs = cx.debug_bounds_with_prefix("TAB-");
        tabs.retain(|(name, _)| name["TAB-".len()..].parse::<usize>().is_ok());
        if tabs.len() < 2 {
            return;
        }
        let from = tabs[from % tabs.len()].1.center();
        let to = tabs[to % tabs.len()].1.center();
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            from + gpui::point(gpui::px(8.), gpui::px(0.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    }

    /// Runs a change of another program. Marks that its last moment took off the disk were removed
    /// by it, and not by the app.
    async fn agent(&mut self, change: Task<anyhow::Result<()>>) {
        let mut before = self.files();
        while !change.is_ready() {
            before = self.files();
            if !self.cx.executor().tick() {
                break;
            }
        }
        self.removed_by_agent(&before);
    }

    async fn agent_writes(&mut self, path: PathBuf, text: String) {
        if let Some(folder) = path.parent() {
            self.app_state
                .fs
                .create_dir(folder)
                .await
                .expect("the folder can be created");
        }
        let before = self.files();
        self.app_state
            .fs
            .as_fake()
            .insert_file(path, text.into_bytes())
            .await;
        self.removed_by_agent(&before);
    }

    fn open_project(&mut self, window: WindowHandle<MultiWorkspace>, project: usize) {
        self.log.push(format!("  opens {}", PROJECTS[project]));
        self.start_closing_projects(|tab| tab.window == window && tab.is_shown);
        window
            .update(self.cx, |multi_workspace, window, cx| {
                multi_workspace.retain_active_workspace(cx);
                multi_workspace
                    .open_project(
                        vec![PathBuf::from(PROJECTS[project])],
                        OpenMode::Activate,
                        window,
                        cx,
                    )
                    .detach();
            })
            .ok();
    }

    async fn perform(&mut self, step: Step, choice: usize) -> Result<(), String> {
        let is_other_program = matches!(
            step,
            Step::Crash
                | Step::Wait(_)
                | Step::AgentAppends(_)
                | Step::AgentReplaces(_)
                | Step::AgentDeletes(_)
                | Step::AgentRenames(..)
                | Step::AgentDeletesFolder
                | Step::AgentSwitchesBranch
                | Step::DelayFileEvents
                | Step::DeliverFileEvents
        );
        if !is_other_program && self.asks() {
            self.answer(choice);
            return Ok(());
        }
        if !is_other_program && self.quitting.is_some() {
            return Ok(());
        }
        if self.closing.is_some() && !self.asks() && self.quitting.is_none() {
            self.settle(None).await?;
            if !is_other_program && self.asks() {
                return Ok(());
            }
        }
        let mut step = step;
        if let Step::AgentAppends(file)
        | Step::AgentReplaces(file)
        | Step::AgentDeletes(file)
        | Step::AgentRenames(file, _) = &mut step
            && !choice.is_multiple_of(4)
        {
            // Changes to a file that nobody looks at are hardly ever interesting.
            let open_files = self
                .tabs()
                .iter()
                .filter_map(|tab| {
                    let path = tab.path.as_ref()?;
                    (0..PROJECTS.len() * FILES.len()).find(|file| file_path(*file) == *path)
                })
                .collect::<Vec<_>>();
            if !open_files.is_empty() {
                *file = open_files[choice % open_files.len()];
            }
        }
        if !is_other_program {
            self.window();
            let needs_tab = !matches!(
                step,
                Step::OpenFile(_)
                    | Step::NewFile
                    | Step::ReopenClosedTab
                    | Step::OpenProject(_)
                    | Step::NextProject
                    | Step::CloseProject
                    | Step::OpenWindow(_)
                    | Step::NextWindow
                    | Step::CloseWindow
                    | Step::SwitchToAnotherApp
                    | Step::Quit
            );
            if needs_tab && !self.tabs().iter().any(|tab| tab.is_active) {
                step = Step::OpenFile(choice % (PROJECTS.len() * FILES.len()));
            }
        }
        self.log.push(format!("{step:?}"));
        let fs = self.app_state.fs.clone();
        match step {
            Step::OpenFile(file) => {
                let Some(window) = self.window() else {
                    return Ok(());
                };
                let roots = self.cx.read(|cx| {
                    let multi_workspace = window.read(cx).expect("the window is open");
                    multi_workspace.workspace().read(cx).root_paths(cx)
                });
                let shown_project = PROJECTS
                    .iter()
                    .position(|project| roots.iter().any(|root| **root == *Path::new(project)));
                let Some(project) = shown_project else {
                    self.open_project(window, file / FILES.len());
                    return Ok(());
                };
                let path = file_path(project * FILES.len() + file % FILES.len());
                self.log.push(format!("  opens {}", path.display()));
                window
                    .update(self.cx, |multi_workspace, window, cx| {
                        multi_workspace.workspace().update(cx, |workspace, cx| {
                            workspace
                                .open_abs_path(path, OpenOptions::default(), window, cx)
                                .detach();
                        })
                    })
                    .ok();
            }
            Step::NewFile => {
                self.dispatch(NewFile);
            }
            Step::ReopenClosedTab => {
                self.dispatch(ReopenClosedItem);
            }
            Step::NextTab => {
                self.dispatch(ActivateNextItem::default());
            }
            Step::TypeAtStart => {
                self.type_text(Some(Box::new(editor::actions::MoveToBeginning)))?
            }
            Step::TypeAtEnd => self.type_text(Some(Box::new(editor::actions::MoveToEnd)))?,
            Step::TypeOnNewLine => {
                self.dispatch(editor::actions::MoveToEnd);
                self.type_text(Some(Box::new(editor::actions::Newline)))?
            }
            Step::DeleteLine => self.edit(|this| {
                this.dispatch(editor::actions::DeleteLine);
            }),
            Step::Undo => self.edit(|this| {
                this.dispatch(editor::actions::Undo);
            }),
            Step::Redo => self.edit(|this| {
                this.dispatch(editor::actions::Redo);
            }),
            Step::Save => {
                self.dispatch(Save { save_intent: None });
            }
            Step::SaveWithoutFormat => {
                self.dispatch(SaveWithoutFormat);
            }
            Step::SaveAs => {
                self.dispatch(SaveAs);
            }
            Step::SaveAll => {
                self.dispatch(SaveAll { save_intent: None });
            }
            Step::ReloadFromDisk => {
                let tabs = self.tabs();
                if let Some(tab) = tabs.iter().find(|tab| tab.is_active && tab.path.is_some()) {
                    let on_disk = self.marks_on_disk();
                    let gone = marks(&tab.text)
                        .difference(&on_disk)
                        .cloned()
                        .collect::<Vec<_>>();
                    self.give_up(Reason::ReloadedByUser, gone);
                    self.dispatch(editor::actions::ReloadFile);
                }
            }
            Step::CloseTab => {
                self.start_closing(|tab, active| tab.item == active.item);
                self.dispatch(CloseActiveItem::default());
            }
            Step::CloseOtherTabs => {
                self.start_closing(|tab, active| {
                    tab.pane == active.pane && tab.item != active.item
                });
                self.dispatch(CloseOtherItems::default());
            }
            Step::CloseAllTabs => {
                self.start_closing(|tab, active| tab.pane == active.pane);
                self.dispatch(CloseAllItems::default());
            }
            Step::SplitRight => {
                self.dispatch(SplitRight::default());
            }
            Step::SplitDown => {
                self.dispatch(SplitDown::default());
            }
            Step::JoinPanes => {
                self.dispatch(JoinAll);
            }
            Step::DragTab(from, to) => self.drag_tab(from, to),
            Step::OpenProject(project) => {
                if let Some(window) = self.window() {
                    self.open_project(window, project);
                }
            }
            Step::NextProject => {
                if let Some(window) = self.window() {
                    window
                        .update(self.cx, |multi_workspace, window, cx| {
                            multi_workspace.cycle_workspace(true, window, cx)
                        })
                        .ok();
                }
            }
            Step::CloseProject => {
                if let Some(window) = self.window() {
                    self.start_closing_projects(|tab| tab.window == window && tab.is_shown);
                    self.dispatch(CloseProject);
                }
            }
            Step::OpenWindow(project) => {
                if workspace_windows(self.cx).len() < 2 {
                    self.open_in_new_window(PROJECTS[project]).await;
                }
            }
            Step::NextWindow => {
                let windows = workspace_windows(self.cx);
                if let Some(active) = self.window()
                    && let Some(position) = windows.iter().position(|window| *window == active)
                    && let Some(window) = windows.get((position + 1) % windows.len())
                {
                    window
                        .update(self.cx, |_, window, _| window.activate_window())
                        .ok();
                }
            }
            Step::CloseWindow => {
                if let Some(window) = self.window() {
                    self.start_closing_projects(|tab| tab.window == window);
                    self.dispatch(CloseWindow);
                }
            }
            Step::SwitchToAnotherApp => {
                if let Some(window) = self.window() {
                    VisualTestContext::from_window(window.into(), self.cx).deactivate_window();
                }
            }
            Step::Quit => {
                self.closing = Some(Closing {
                    items: self.tabs().iter().map(|tab| tab.item).collect(),
                    kind: ClosingKind::App,
                });
                let windows = workspace_windows(self.cx);
                self.quitting = Some(self.cx.spawn(async move |mut cx| {
                    workspace::prepare_windows_to_quit(&windows, &mut cx).await
                }));
            }
            Step::Crash => self.end_and_launch(true).await?,
            Step::Wait(milliseconds) => {
                self.cx
                    .executor()
                    .advance_clock(Duration::from_millis(milliseconds));
            }
            Step::AgentAppends(file) => {
                let path = file_path(file);
                let mark = self.new_mark();
                let mut text = self.files().remove(&path).unwrap_or_default();
                text.push_str(&format!("{mark}\n"));
                self.agent_writes(path, text).await;
            }
            Step::AgentReplaces(file) => {
                let mark = self.new_mark();
                self.agent_writes(file_path(file), format!("{mark}\n"))
                    .await;
            }
            Step::AgentDeletes(file) => {
                let path = file_path(file);
                let change = self.cx.executor().spawn(async move {
                    fs.remove_file(
                        &path,
                        RemoveOptions {
                            ignore_if_not_exists: true,
                            ..Default::default()
                        },
                    )
                    .await
                });
                self.agent(change).await;
            }
            Step::AgentRenames(from, to) => {
                let (from, to) = (file_path(from), file_path(to));
                if from != to && self.files().contains_key(&from) {
                    let change = self.cx.executor().spawn(async move {
                        fs.rename(
                            &from,
                            &to,
                            RenameOptions {
                                overwrite: true,
                                create_parents: true,
                                ..Default::default()
                            },
                        )
                        .await
                    });
                    self.agent(change).await;
                }
            }
            Step::AgentDeletesFolder => {
                let change = self.cx.executor().spawn(async move {
                    fs.remove_dir(
                        &Path::new(PROJECTS[0]).join("src"),
                        RemoveOptions {
                            recursive: true,
                            ignore_if_not_exists: true,
                        },
                    )
                    .await
                });
                self.agent(change).await;
            }
            Step::AgentSwitchesBranch => {
                let mut head = Vec::new();
                for (file, name) in FILES.iter().enumerate() {
                    let text = format!("{}\n", self.new_mark());
                    self.agent_writes(file_path(file), text.clone()).await;
                    head.push((*name, text));
                }
                let fake_fs = self.app_state.fs.as_fake();
                let dot_git = Path::new(PROJECTS[0]).join(".git");
                fake_fs.set_branch_name(&dot_git, Some(format!("branch-{}", self.next_mark)));
                fake_fs.set_head_and_index_for_repo(&dot_git, &head);
            }
            Step::DelayFileEvents => {
                self.app_state.fs.as_fake().pause_events();
                self.file_events_are_delayed = true;
            }
            Step::DeliverFileEvents => {
                self.app_state.fs.as_fake().unpause_events_and_flush();
                self.file_events_are_delayed = false;
            }
        }
        Ok(())
    }

    fn check(&mut self, is_settled: bool) -> Result<(), String> {
        let tabs = self.tabs();
        let mut seen = self.marks_on_disk();
        for tab in &tabs {
            seen.extend(marks(&tab.text));
        }
        let open_projects = self.open_projects();
        // Quitting that is called off in a later window leaves the earlier ones closed. They come
        // back at the next launch.
        let returns_at_launch = self
            .closing
            .as_ref()
            .is_some_and(|closing| closing.kind == ClosingKind::App);
        for mark in self.alive.keys() {
            if seen.contains(mark) {
                if self.stored.remove(mark).is_some() {
                    self.tally.restored_with_project += 1;
                }
                continue;
            }
            if let Some(stored) = self.stored.get(mark) {
                if is_settled && open_projects.contains(&stored.roots) && !stored.returns_at_launch
                {
                    return Err(format!(
                        "{mark} did not come back with its project {:?}",
                        stored.roots
                    ));
                }
                continue;
            }
            let closed_with_project = self.last_tabs.iter().find(|tab| {
                marks(&tab.text).contains(mark) && !self.workspace_is_open(tab.workspace)
            });
            if let Some(tab) = closed_with_project
                && (!tab.roots.is_empty() || returns_at_launch)
            {
                self.stored.insert(
                    mark.clone(),
                    Stored {
                        roots: tab.roots.clone(),
                        returns_at_launch,
                    },
                );
                continue;
            }
            let last_seen = self
                .last_tabs
                .iter()
                .find(|tab| marks(&tab.text).contains(mark))
                .map(|tab| (tab.path.clone(), tab.is_dirty, tab.has_conflict));
            let author = if mark.starts_with('a') {
                "written by another program"
            } else {
                "typed by the user"
            };
            return Err(format!(
                "{mark}, {author}, is lost: it is in no file and in no tab. Last in the tab {last_seen:?}"
            ));
        }

        if self.is_idle {
            for tab in &tabs {
                if tab.is_active
                    && let Some(painted) = &tab.painted_text
                    && *painted != tab.text
                {
                    return Err(format!(
                        "the screen shows {painted:?}, but the tab has {:?}",
                        tab.text
                    ));
                }
            }
        }

        if is_settled && !self.file_events_are_delayed && !self.asks() {
            let files = self.files();
            for tab in &tabs {
                if tab.is_dirty || tab.has_conflict {
                    continue;
                }
                if let Some(path) = &tab.path
                    && let Some(text) = files.get(path)
                    && *text != tab.text
                {
                    return Err(format!(
                        "{} looks saved, but the tab shows {:?} and the file has {text:?}",
                        path.display(),
                        tab.text
                    ));
                }
            }
        }
        self.last_tabs = tabs;
        if !self.asks() && self.quitting.is_none() && self.is_idle {
            self.closing = None;
        }
        Ok(())
    }

    fn workspace_is_open(&self, workspace: EntityId) -> bool {
        workspace_windows(self.cx).into_iter().any(|window| {
            window
                .read_with(self.cx, |multi_workspace, _| {
                    multi_workspace
                        .workspaces()
                        .any(|open| open.entity_id() == workspace)
                })
                .unwrap_or(false)
        })
    }

    fn open_projects(&self) -> BTreeSet<Vec<PathBuf>> {
        let mut projects = BTreeSet::new();
        for window in workspace_windows(self.cx) {
            window
                .read_with(self.cx, |multi_workspace, cx| {
                    for workspace in multi_workspace.workspaces() {
                        let roots = workspace.read(cx).root_paths(cx);
                        projects.insert(roots.iter().map(|root| root.to_path_buf()).collect());
                    }
                })
                .expect("the window is open");
        }
        projects
    }

    /// Everything that is alive has to outlive some restarts, and what was stored with a closed
    /// project has to come back with it.
    async fn finish(&mut self) -> Result<(), String> {
        self.log.push("the end".into());
        while self.asks() {
            if self.cx.did_prompt_for_new_path() {
                self.cx.simulate_new_path_selection(|_| None);
            } else {
                self.answer_prompt(answers_that_change_nothing);
            }
            self.settle(None).await?;
        }
        self.app_state.fs.as_fake().unpause_events_and_flush();
        self.file_events_are_delayed = false;
        for _ in 0..RESTARTS_WITHOUT_LOSS {
            self.cx.executor().advance_clock(STORED_AFTER);
            self.settle(None).await?;
            self.cx.executor().advance_clock(STORED_AFTER);
            self.settle(None).await?;
            self.check(false)?;
            self.log.push("the last restarts".into());
            self.end_and_launch(true).await?;
            self.check(false)?;
        }
        let closed_projects = self
            .stored
            .values()
            .map(|stored| stored.roots.clone())
            .collect::<BTreeSet<_>>();
        for roots in closed_projects {
            self.log.push(format!("open {roots:?} again"));
            let app_state = self.app_state.clone();
            self.cx
                .update(|cx| open_paths(&roots, app_state, OpenOptions::default(), cx))
                .await
                .map_err(|error| format!("opening {roots:?} again: {error:#}"))?;
            self.settle(None).await?;
        }
        self.cx.executor().advance_clock(Duration::from_secs(1));
        self.settle(None).await?;
        self.check(true)?;
        self.tally.alive_at_the_end = self.alive.len();
        Ok(())
    }
}

fn file_path(file: usize) -> PathBuf {
    Path::new(PROJECTS[file / FILES.len()]).join(FILES[file % FILES.len()])
}

fn answers_to(message: &str) -> &'static [&'static str] {
    if message.starts_with("Do you want to save") {
        &["Save all", "Discard all", "Cancel"]
    } else if message.contains("contains unsaved edits") {
        &["Save", "Don't Save", "Cancel"]
    } else if message.contains("has been deleted on disk") {
        &["Save", "Close", "Cancel"]
    } else if message.contains("has changed on disk") {
        &["Overwrite", "Discard Edits", "Cancel"]
    } else if message.starts_with("Unable to save file") {
        &["Close Without Saving", "Cancel"]
    } else if message.starts_with("Failed to save") {
        &["OK"]
    } else {
        panic!("a question that this test doesn't know: {message}")
    }
}

fn answers_that_change_nothing(answers: &'static [&'static str]) -> &'static str {
    answers[answers.len() - 1]
}

struct Failure {
    message: String,
    log: Vec<String>,
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    match payload.downcast::<String>() {
        Ok(message) => *message,
        Err(payload) => payload
            .downcast_ref::<&str>()
            .map_or_else(|| "a panic".to_string(), |message| message.to_string()),
    }
}

fn replay(seed: u64, moves: &[Move]) -> Result<(Tally, Vec<String>), Failure> {
    let log = std::sync::Mutex::new(Vec::new());
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        let dispatcher = TestDispatcher::new(seed);
        let mut cx = TestAppContext::build(dispatcher.clone(), None);
        let executor = cx.foreground_executor().clone();
        let result = executor.block_test(async {
            let mut usage = Usage::start(seed, &mut cx).await;
            let result = async {
                for Move {
                    step,
                    choice,
                    ticks,
                } in moves
                {
                    usage.perform(*step, *choice).await?;
                    usage.settle(*ticks).await?;
                    let waited = matches!(step, Step::Wait(milliseconds) if *milliseconds >= 600);
                    usage.check(waited && ticks.is_none())?;
                    *log.lock().expect("no other thread logs") = usage.log.clone();
                }
                usage.finish().await?;
                Ok(usage.tally.clone())
            }
            .await;
            *log.lock().expect("no other thread logs") = usage.log.clone();
            result
        });
        cx.run_until_parked();
        cx.update(|cx| {
            cx.background_executor().forbid_parking();
            cx.quit();
        });
        cx.run_until_parked();
        drop(cx);
        dispatcher.drain_tasks();
        result
    }));
    let log = log.into_inner().unwrap_or_default();
    let message = match result {
        Ok(Ok(tally)) => return Ok((tally, log)),
        Ok(Err(message)) => message,
        Err(payload) => {
            let message = panic_message(payload);
            let message = message.split("Stack backtrace").next().unwrap_or_default();
            format!("panicked: {}", message.trim_end())
        }
    };
    Err(Failure { message, log })
}

/// Leaves out steps as long as the app still fails.
fn shorten(seed: u64, mut moves: Vec<Move>, mut failure: Failure) -> (Vec<Move>, Failure) {
    let started = Instant::now();
    let mut size = moves.len().div_ceil(2);
    while size > 0 {
        let mut start = 0;
        while start < moves.len() {
            if started.elapsed() > TIME_TO_SHORTEN {
                return (moves, failure);
            }
            let mut fewer = moves.clone();
            fewer.drain(start..(start + size).min(moves.len()));
            match replay(seed, &fewer) {
                Err(shorter) => {
                    moves = fewer;
                    failure = shorter;
                }
                Ok(_) => start += size,
            }
        }
        size /= 2;
    }
    (moves, failure)
}

fn use_at_random(seed: u64, other_programs: OtherPrograms) -> Result<Tally, String> {
    let moves = random_moves(seed, STEPS_PER_RUN, other_programs);
    let failure = match replay(seed, &moves) {
        Ok((tally, log)) => {
            eprintln!("{}", log.join("\n"));
            return Ok(tally);
        }
        Err(failure) => failure,
    };
    let first_message = failure.message.clone();
    let (moves, failure) = shorten(seed, moves, failure);
    Err(format!(
        "seed {seed}: {}\nWithout shortening: {first_message}\n\nWhat happened:\n{}\n\nSteps:\n{}",
        failure.message,
        failure.log.join("\n"),
        moves
            .iter()
            .map(|step| format!("{step:?},"))
            .collect::<Vec<_>>()
            .join("\n"),
    ))
}

fn use_with_seeds(count: u64, other_programs: OtherPrograms) {
    let (seeds, _) = gpui::calculate_seeds(count, &[]);
    use_with(seeds, other_programs);
}

fn use_with(seeds: impl IntoIterator<Item = u64>, other_programs: OtherPrograms) {
    let started = Instant::now();
    let mut tally = Tally::default();
    let mut failures = Vec::new();
    let mut finished = 0;
    for seed in seeds {
        match use_at_random(seed, other_programs) {
            Ok(seed_tally) => tally.add(seed_tally),
            Err(failure) => failures.push(failure),
        }
        finished += 1;
        if !failures.is_empty() && started.elapsed() > TIME_TO_LOOK_FOR_MORE_FAILURES {
            break;
        }
    }
    let summary = format!("{finished} seeds in {:?}: {tally:#?}", started.elapsed());
    eprintln!("{summary}");
    assert!(
        failures.is_empty(),
        "{}\n\n{summary}",
        failures.join("\n\n--------\n\n")
    );
}

#[test]
fn test_random_use_loses_no_edits() {
    use_with_seeds(4, OtherPrograms::None);
}

#[test]
fn test_random_use_next_to_other_programs_loses_no_edits() {
    use_with_seeds(4, OtherPrograms::ChangeFiles);
}

macro_rules! search {
    ($($name:ident: $seeds:expr, $other_programs:expr;)*) => {
        $(
            #[test]
            fn $name() {
                use_with($seeds, $other_programs);
            }
        )*
    };
}

search! {
    search_alone_0: 100..106, OtherPrograms::None;
    search_alone_1: 106..112, OtherPrograms::None;
    search_with_agent_0: 200..206, OtherPrograms::ChangeFiles;
    search_with_agent_1: 206..212, OtherPrograms::ChangeFiles;
    search_with_agent_2: 212..218, OtherPrograms::ChangeFiles;
    search_with_agent_3: 218..224, OtherPrograms::ChangeFiles;
}
