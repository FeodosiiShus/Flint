use std::sync::{Arc, OnceLock};

use agents_window::bench_support::AgentsScenario;
use client::{Client, UserStore};
use db::{AppDatabase, kvp::KeyValueStore};
use fs::{Fs, RealFs};
use gpui::{App, AppContext as _, px};
use http_client::{BlockedHttpClient, HttpClientWithUrl};
use language::LanguageRegistry;
use node_runtime::NodeRuntime;
use session::{AppSession, Session};
use workspace::{AppState, WorkspaceStore};

use crate::{AppContext, draw_until_still, start_app, wait_for};

const STREAMED_TEXT: &str = "The next part of the answer explains `add` a little more. ";
const NAMING_TEXT: &str = "It compares `src/main.rs` with `out/chart.png` as before. ";
const ROWS_PER_STEP: usize = 5;

/// The agents window with a session whose agent answered in so many steps.
pub struct OpenAgents {
    app: AppContext,
    scenario: AgentsScenario,
}

impl OpenAgents {
    pub fn with_conversation(steps: usize) -> Self {
        let mut this = Self::with_steps(steps);
        this.add_session();
        this
    }

    /// A conversation in which nothing happens by itself.
    pub fn with_still_conversation(steps: usize) -> Self {
        let mut this = Self::with_conversation(steps);
        this.app.settle_and_hold_timers();
        this
    }

    /// Two sessions with an agent among `count` stored ones.
    pub fn with_stored_sessions(count: usize) -> Self {
        let mut this = Self::with_steps(1);
        this.app
            .update(|cx| this.scenario.store_sessions(count, cx))
            .expect("the window is open");
        this.app.settle();
        this.add_session();
        this.add_session();
        this.app.settle_and_hold_timers();
        this
    }

    /// A conversation with its changes beside it, in which nothing happens by itself.
    pub fn with_open_review(steps: usize) -> Self {
        let mut this = Self::with_conversation(steps);
        this.app
            .update(|cx| this.scenario.open_review(cx))
            .expect("the window is open");
        this.app.settle_and_hold_timers();
        this
    }

    /// A session whose agent works on its answer.
    pub fn with_running_turn(steps: usize) -> Self {
        let mut this = Self::with_conversation(steps);
        this.app
            .update(|cx| this.scenario.start_turn(cx))
            .expect("the window is open");
        this.app.settle_and_hold_timers();
        this
    }

    /// A session whose agent works on one answer of `paragraph_count` paragraphs.
    pub fn with_long_answer(paragraph_count: usize) -> Self {
        Self::with_answer(STREAMED_TEXT, paragraph_count)
    }

    /// As [`Self::with_long_answer`], with every paragraph naming files.
    pub fn with_answer_naming_files(paragraph_count: usize) -> Self {
        Self::with_answer(NAMING_TEXT, paragraph_count)
    }

    fn with_answer(sentence: &str, paragraph_count: usize) -> Self {
        let mut this = Self::with_running_turn(1);
        let text = format!("{}\n\n", sentence.repeat(4)).repeat(paragraph_count);
        this.app
            .update(|cx| this.scenario.stream(&text, cx))
            .expect("the window is open");
        this.app.settle();
        this
    }

    fn with_steps(steps: usize) -> Self {
        let mut app = start_app();
        let app_state = app_state(&mut app);
        let scenario = app
            .update(|cx| AgentsScenario::open(app_state, steps, cx))
            .expect("the window opens");
        app.settle();
        let this = Self { app, scenario };
        assert_eq!(this.shown_work().0, 0);
        this
    }

    /// Starts a session and waits for all of its first answer.
    pub fn add_session(&mut self) {
        self.app
            .update(|cx| self.scenario.add_session(cx))
            .expect("the window is open");
        self.app.settle();
        assert!(
            self.shown_work().0 > ROWS_PER_STEP,
            "the conversation is there: {:?}",
            self.shown_work()
        );
    }

    pub fn delete_shown_session(&mut self) {
        self.app
            .update(|cx| self.scenario.delete_shown_session(cx))
            .expect("the window is open");
        self.app.settle();
    }

    pub fn switch_sessions(&mut self, count: usize) -> usize {
        let mut frame_count = 0;
        for index in 0..count {
            self.app
                .update(|cx| self.scenario.show_session(index % 2, cx))
                .expect("the window is open");
            frame_count += draw_until_still(&self.app);
        }
        frame_count
    }

    pub fn stream(&mut self, chunk_count: usize) -> usize {
        let mut frame_count = 0;
        for _ in 0..chunk_count {
            self.app
                .update(|cx| self.scenario.stream(STREAMED_TEXT, cx))
                .expect("the window is open");
            frame_count += draw_until_still(&self.app);
        }
        frame_count
    }

    pub fn edit_files(&mut self, count: usize) -> usize {
        let mut frame_count = 0;
        for _ in 0..count {
            self.app
                .update(|cx| self.scenario.edit_file(cx))
                .expect("the window is open");
            frame_count += draw_until_still(&self.app);
        }
        frame_count
    }

    pub fn type_text(&mut self, text: &str) -> usize {
        let mut frame_count = 0;
        for character in text.chars() {
            let mut encoded = [0; 4];
            let character = character.encode_utf8(&mut encoded);
            self.app
                .update(|cx| self.scenario.type_in_composer(character, cx))
                .expect("the window is open");
            frame_count += draw_until_still(&self.app);
        }
        frame_count
    }

    pub fn scroll(&mut self, step_count: usize, pixels_per_step: f32) -> usize {
        let mut frame_count = 0;
        for _ in 0..step_count {
            self.app
                .update(|cx| self.scenario.scroll(px(pixels_per_step), cx))
                .expect("the window is open");
            frame_count += draw_until_still(&self.app);
        }
        frame_count
    }

    /// Drags the edge of the side panel, one frame for every width.
    pub fn resize_review(&mut self, step_count: usize, pixels_per_step: f32) -> usize {
        let mut frame_count = 0;
        for step in 1..=step_count {
            let width = px(400. + step as f32 * pixels_per_step);
            self.app
                .update(|cx| self.scenario.resize_review(width, cx))
                .expect("the window is open");
            frame_count += draw_until_still(&self.app);
        }
        frame_count
    }

    /// The rows of the shown conversation, the bytes of its answers and the changed files.
    pub fn shown_work(&self) -> (usize, usize, usize) {
        self.app
            .read(|cx| self.scenario.shown_work(cx))
            .expect("the window is open")
    }
}

pub(crate) fn app_state(app: &mut AppContext) -> Arc<AppState> {
    use_empty_data_directory();
    app.update(|cx| cx.set_global(AppDatabase::new()));
    let session = app.update(|cx| {
        let store = KeyValueStore::global(cx);
        cx.background_spawn(Session::new("performance".to_string(), store))
    });
    let session = wait_for(session, app);
    app.update(|cx| {
        let app_state = new_app_state(session, cx);
        workspace::init(app_state.clone(), cx);
        AppState::set_global(app_state.clone(), cx);
        agents_window::init(cx);
        app_state
    })
}

fn new_app_state(session: Session, cx: &mut App) -> Arc<AppState> {
    let fs = RealFs::new(None, cx.background_executor().clone());
    <dyn Fs>::set_global(fs.clone(), cx);
    let http_client = HttpClientWithUrl::new(Arc::new(BlockedHttpClient), "", None);
    let client = Client::new(Arc::new(http_client));
    Arc::new(AppState {
        languages: Arc::new(LanguageRegistry::new(cx.background_executor().clone())),
        user_store: cx.new(|cx| UserStore::new(client.clone(), cx)),
        client,
        workspace_store: cx.new(|_| WorkspaceStore::default()),
        fs,
        build_window_options: |_, _| Default::default(),
        node_runtime: NodeRuntime::unavailable(),
        session: cx.new(|cx| AppSession::new(session, cx)),
    })
}

/// Keeps the database of the benchmarks apart from the one of the user.
fn use_empty_data_directory() {
    static DIRECTORY: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIRECTORY.get_or_init(|| {
        let directory = tempfile::tempdir().expect("a temporary directory can be made");
        paths::set_custom_data_dir(&directory.path().to_string_lossy());
        directory
    });
}
