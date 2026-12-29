use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::Result;
use gpui::{TestAppContext, VisualTestContext, px, size};
use parking_lot::Mutex;
use workspace::AppState;

use super::clean_title;
use crate::{
    AgentsServices, AgentsWindow,
    harness::Harness,
    saved_sessions_tests::{agent, app},
    sidebar::tests::TestWindow,
    tests::{shell::install_every_harness, window::add_session},
    usage::{CommandRunner, UsageEnvironment},
};

const FIRST_PROMPT: &str = "fix the build";
const CLOSING_CALLS: &str = "</\u{FF5C}DSML\u{FF5C}calls>";
const TOOL_CALL_BLOCK: &str = concat!(
    "<\u{FF5C}DSML\u{FF5C}function_calls>\n",
    "<\u{FF5C}DSML\u{FF5C}invoke name=\"edit_file\">\n",
    "<\u{FF5C}DSML\u{FF5C}parameter name=\"path\" string=\"true\">src/main.rs</\u{FF5C}DSML\u{FF5C}parameter>\n",
    "</\u{FF5C}DSML\u{FF5C}invoke>\n",
    "</\u{FF5C}DSML\u{FF5C}function_calls>",
);

struct MarkupCommands {
    output: String,
    runs: Mutex<Vec<String>>,
}

impl MarkupCommands {
    fn new(output: String) -> Arc<Self> {
        Arc::new(Self {
            output,
            runs: Mutex::new(Vec::new()),
        })
    }

    fn runs(&self) -> Vec<String> {
        self.runs.lock().clone()
    }
}

#[async_trait::async_trait]
impl CommandRunner for MarkupCommands {
    async fn run(&self, program: &str, arguments: &[&str], _timeout: Duration) -> Result<String> {
        self.runs
            .lock()
            .push(format!("{program} {}", arguments.join(" ")));
        Ok(self.output.clone())
    }
}

fn open_markup_window(
    app_state: Arc<AppState>,
    output: String,
    cx: &mut TestAppContext,
) -> (TestWindow, Arc<MarkupCommands>) {
    let launcher = agent(Harness::Omp, |_, _| false);
    let commands = MarkupCommands::new(output);
    let services = AgentsServices {
        commands: commands.clone(),
        launcher: launcher.clone(),
        usage_environment: UsageEnvironment {
            home: PathBuf::from("/home/nobody"),
            claude_config_dir: None,
            codex_home: None,
            data_home: None,
            use_keychain: false,
        },
        search_path: Some(std::ffi::OsString::new()),
        git_binary: None,
    };
    let window_app_state = app_state.clone();
    let handle = cx.add_window(move |window, cx| {
        AgentsWindow::new(
            window_app_state,
            services,
            vec![PathBuf::from("/code/app")],
            window,
            cx,
        )
    });
    let view = handle
        .update(cx, |_, _, cx| cx.entity())
        .expect("the window is open");
    let cx = VisualTestContext::from_window(handle.into(), cx);
    let mut window = TestWindow {
        app_state,
        view,
        launcher,
        cx,
    };
    window.cx.simulate_resize(size(px(1200.), px(800.)));
    window.draw();
    install_every_harness(&mut window);
    (window, commands)
}

fn shown_title(window: &TestWindow) -> String {
    window.view.read_with(&window.cx, |this, cx| {
        this.active_session()
            .expect("a session is active")
            .title(cx)
            .to_string()
    })
}

fn assert_title_was_asked(commands: &MarkupCommands) {
    let runs = commands.runs();
    assert!(
        runs.iter().any(|run| run.contains("--model smol")),
        "{runs:?}"
    );
}

#[gpui::test]
async fn model_markup_alone_keeps_the_first_message_as_the_session_name(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let (mut window, commands) = open_markup_window(app_state, CLOSING_CALLS.to_string(), cx);
    add_session(&window.view, Harness::Omp, FIRST_PROMPT, &mut window.cx);
    window.draw();
    assert_title_was_asked(&commands);
    assert_eq!(window.rows(), ["app", "  fix the build"]);
    assert_eq!(shown_title(&window), "fix the build");
}

#[gpui::test]
async fn a_tool_call_block_alone_keeps_the_first_message_as_the_session_name(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let (mut window, commands) = open_markup_window(app_state, TOOL_CALL_BLOCK.to_string(), cx);
    add_session(&window.view, Harness::Omp, FIRST_PROMPT, &mut window.cx);
    window.draw();
    assert_title_was_asked(&commands);
    assert_eq!(window.rows(), ["app", "  fix the build"]);
    assert_eq!(shown_title(&window), "fix the build");
}

#[gpui::test]
async fn a_title_before_a_tool_call_block_still_names_the_session(cx: &mut TestAppContext) {
    let app_state = app(cx).await;
    let output = format!("Title: \"Fix the build.\"\n{}", TOOL_CALL_BLOCK);
    let (mut window, commands) = open_markup_window(app_state, output, cx);
    add_session(&window.view, Harness::Omp, FIRST_PROMPT, &mut window.cx);
    window.draw();
    assert_title_was_asked(&commands);
    assert_eq!(window.rows(), ["app", "  Fix the build"]);
    assert_eq!(shown_title(&window), "Fix the build");
}

#[gpui::test]
async fn a_tag_only_model_answer_keeps_the_first_message_as_the_session_name(
    cx: &mut TestAppContext,
) {
    let app_state = app(cx).await;
    let (mut window, commands) = open_markup_window(app_state, "</tool_call>".to_string(), cx);
    add_session(&window.view, Harness::Omp, FIRST_PROMPT, &mut window.cx);
    window.draw();
    assert_title_was_asked(&commands);
    assert_eq!(window.rows(), ["app", "  fix the build"]);
    assert_eq!(shown_title(&window), "fix the build");
}

#[test]
fn model_markup_is_dropped_from_titles() {
    assert_eq!(clean_title(CLOSING_CALLS).as_deref(), None);
    assert_eq!(clean_title(TOOL_CALL_BLOCK).as_deref(), None);
    assert_eq!(
        clean_title(&format!("Title: \"Fix the build.\"\n{}", TOOL_CALL_BLOCK)).as_deref(),
        Some("Fix the build")
    );
    assert_eq!(
        clean_title(&format!("{}\nFix the build", TOOL_CALL_BLOCK)).as_deref(),
        Some("Fix the build")
    );
    assert_eq!(
        clean_title(&format!("Fix the build {}", CLOSING_CALLS)).as_deref(),
        Some("Fix the build")
    );
    assert_eq!(
        clean_title("Fix the <Button> props").as_deref(),
        Some("Fix the <Button> props")
    );
}

#[test]
fn only_tag_titles_are_rejected() {
    assert_eq!(clean_title("</tool_call>").as_deref(), None);
    assert_eq!(clean_title("</tool_call> ").as_deref(), None);
    assert_eq!(clean_title("<\u{200B}thinking>").as_deref(), None);
    assert_eq!(clean_title("<\u{200B}/think>").as_deref(), None);
    assert_eq!(
        clean_title("Fix the build\n</tool_call>").as_deref(),
        Some("Fix the build")
    );
    assert_eq!(clean_title("\"</tool_call>\"").as_deref(), None);
}
