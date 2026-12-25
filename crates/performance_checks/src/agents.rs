use std::{
    os::unix::fs::PermissionsExt as _,
    sync::{Arc, OnceLock},
};

use agents_window::{OpenAgentsWindow, ToggleAgentsWindow, bench_support::AgentsScenario};
use client::{Client, UserStore};
use db::{AppDatabase, kvp::KeyValueStore};
use fs::{Fs, RealFs};
use gpui::{App, AppContext as _, UpdateGlobal as _, px};
use http_client::{BlockedHttpClient, HttpClientWithUrl};
use language::LanguageRegistry;
use node_runtime::NodeRuntime;
use session::{AppSession, Session};
use settings::SettingsStore;
use workspace::{AppState, WorkspaceStore};

use crate::{AppContext, start_app, wait_for};

const STREAMED_TEXT: &str = "The next part of the answer explains `add` a little more. ";
const ROWS_PER_STEP: usize = 5;
static DIRECTORY: OnceLock<tempfile::TempDir> = OnceLock::new();

/// The agents window with a session whose agent answered in so many steps.
pub struct OpenAgents {
    app: AppContext,
    scenario: AgentsScenario,
}

/// The app after a restart, with a long session shown when it was left.
pub struct ClosedAgents {
    app: AppContext,
}

impl ClosedAgents {
    pub fn with_last_session(steps: usize, stored_count: usize) -> Self {
        let mut agents = OpenAgents::with_steps(steps);
        let directory = DIRECTORY
            .get()
            .expect("the data directory is there")
            .path()
            .to_path_buf();
        let programs = directory.join("programs");
        std::fs::create_dir_all(&programs).expect("a directory can be made");
        for name in ["codex", "codex-acp", "claude", "claude-agent-acp"] {
            let program = programs.join(name);
            std::fs::write(&program, "#!/bin/sh\n").expect("a file can be written");
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
                .expect("a file can be made a program");
        }
        agents
            .app
            .update(|cx| agents.scenario.store_sessions(stored_count, cx))
            .expect("the window is open");
        agents
            .app
            .update(|cx| agents.scenario.add_session_in(directory, cx))
            .expect("the window is open");
        agents.app.settle();
        let saved = agents
            .app
            .update(|cx| agents.scenario.save(cx))
            .expect("the window is open");
        wait_for(saved, &agents.app);
        let OpenAgents { mut app, scenario } = agents;
        app.update(|cx| scenario.close(cx))
            .expect("the window is open");
        app.settle();
        app.update(|cx| {
            let search_path = std::env::var_os("PATH").unwrap_or_default();
            let folders = std::env::split_paths(&search_path).chain([programs]);
            let search_path = std::env::join_paths(folders).expect("the folders can be joined");
            AgentsScenario::restart_app(search_path, steps, cx)
        });
        app.settle();
        Self { app }
    }

    /// Opens the window with its shortcut and waits until it shows the session.
    pub fn open(mut self) -> OpenAgents {
        self.toggle();
        let scenario = self
            .app
            .run_until(|| self.app.read(AgentsScenario::opened));
        OpenAgents {
            app: self.app,
            scenario,
        }
    }

    fn toggle(&mut self) {
        self.app
            .update(|cx| cx.dispatch_action(&ToggleAgentsWindow));
    }
}

impl OpenAgents {
    pub fn show_again(&mut self) {
        self.app
            .update(|cx| cx.dispatch_action(&OpenAgentsWindow));
        self.app
            .run_until(|| self.app.read(AgentsScenario::opened));
    }

    pub fn settle(&mut self) {
        self.app.settle();
    }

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
        let mut this = Self::with_running_turn(1);
        let text = format!("{}\n\n", STREAMED_TEXT.repeat(4)).repeat(paragraph_count);
        this.app
            .update(|cx| this.scenario.stream(&text, cx))
            .expect("the window is open");
        this.app.settle();
        this
    }

    fn with_steps(steps: usize) -> Self {
        let mut app = start_app();
        // Motion and the blinking caret draw as many frames as fit into the time, so no two runs
        // would do the same work.
        app.update(|cx| {
            cx.set_reduce_motion(true);
            SettingsStore::update_global(cx, |store, cx| {
                store
                    .set_user_settings(r#"{"cursor_blink": false}"#, cx)
                    .result()
                    .expect("the settings are valid");
            });
        });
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

    pub fn switch_sessions(&mut self, count: usize) {
        for index in 0..count {
            self.app
                .update(|cx| self.scenario.show_session(index % 2, cx))
                .expect("the window is open");
            self.draw();
        }
    }

    pub fn stream(&mut self, chunk_count: usize) {
        for _ in 0..chunk_count {
            self.app
                .update(|cx| self.scenario.stream(STREAMED_TEXT, cx))
                .expect("the window is open");
            self.draw();
        }
    }

    pub fn edit_files(&mut self, count: usize) {
        for _ in 0..count {
            self.app
                .update(|cx| self.scenario.edit_file(cx))
                .expect("the window is open");
            self.draw();
        }
    }

    pub fn type_text(&mut self, text: &str) {
        for character in text.chars() {
            let mut encoded = [0; 4];
            let character = character.encode_utf8(&mut encoded);
            self.app
                .update(|cx| self.scenario.type_in_composer(character, cx))
                .expect("the window is open");
            self.draw();
        }
    }

    pub fn scroll(&mut self, frame_count: usize, pixels_per_frame: f32) {
        for _ in 0..frame_count {
            self.app
                .update(|cx| self.scenario.scroll(px(pixels_per_frame), cx))
                .expect("the window is open");
            self.draw();
        }
    }

    /// The rows of the shown conversation, the bytes of its answers and the changed files.
    pub fn shown_work(&self) -> (usize, usize, usize) {
        self.app
            .read(|cx| self.scenario.shown_work(cx))
            .expect("the window is open")
    }

    /// Draws what changed at once, and then what followed from it in the background.
    fn draw(&mut self) {
        self.app.draw_scheduled_frames();
        self.app.run_until_idle_without_frames();
        self.app.draw_scheduled_frames();
    }
}

fn app_state(app: &mut AppContext) -> Arc<AppState> {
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
    DIRECTORY.get_or_init(|| {
        let directory = tempfile::tempdir().expect("a temporary directory can be made");
        paths::set_custom_data_dir(&directory.path().to_string_lossy());
        directory
    });
}
