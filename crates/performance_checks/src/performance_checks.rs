#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
#![cfg(feature = "bench-support")]

mod agents;
mod editor_window;

use std::{
    cell::RefCell,
    fmt::Write as _,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use buffer_diff::BufferDiff;
use editor::Editor;
use gpui::{
    AppContext as _, BenchAppContext, BenchWindowContext, Entity, Focusable as _, Task,
    UpdateGlobal as _, WeakEntity, point,
};
use language::{Buffer, Capability, Language, ToPoint as _};
use multi_buffer::{MultiBuffer, PathKey};
use settings::SettingsStore;

pub use agents::OpenAgents;
pub use editor_window::{EditorWindow, Shown};

const LINES_PER_FUNCTION: usize = 8;
const LINES_PER_CHANGE: usize = 40;
const CONTEXT_LINE_COUNT: u32 = 3;
const MAXIMUM_FRAMES_PER_ACTION: usize = 10;
/// The longest timer of an editor takes two seconds.
const TIMERS_OF_EDITOR_TIMEOUT: Duration = Duration::from_secs(3);

type AppContext = BenchAppContext<'static, 'static>;
type WindowContext = BenchWindowContext<'static, 'static>;

pub struct ClosedEditor {
    app: AppContext,
    window: WindowContext,
    content: Entity<MultiBuffer>,
    closed_editors: Vec<WeakEntity<Editor>>,
}

pub struct OpenEditor {
    app: AppContext,
    window: WindowContext,
    editor: Entity<Editor>,
    closed_editors: Vec<WeakEntity<Editor>>,
}

impl ClosedEditor {
    pub fn with_file(line_count: usize) -> Self {
        let mut app = start_app();
        let buffer = parsed_buffer(source_text(line_count, None), &rust_language(), &mut app);
        let content = app.new(|cx| MultiBuffer::singleton(buffer, cx));
        Self::new(app, content)
    }

    pub fn with_diff(file_count: usize, line_count: usize) -> Self {
        let mut app = start_app();
        let language = rust_language();
        let content = app.new(|_| MultiBuffer::new(Capability::ReadWrite));
        for file_index in 0..file_count {
            let changed_text = source_text(line_count, Some(LINES_PER_CHANGE));
            let buffer = parsed_buffer(changed_text, &language, &mut app);
            let diff = diff_against(source_text(line_count, None), &buffer, &mut app);
            content.update(&mut app, |content, cx| {
                let buffer_snapshot = buffer.read(cx).snapshot();
                let changed_ranges = diff
                    .read(cx)
                    .snapshot(cx)
                    .hunks(&buffer_snapshot)
                    .map(|hunk| {
                        hunk.buffer_range.start.to_point(&buffer_snapshot)
                            ..hunk.buffer_range.end.to_point(&buffer_snapshot)
                    })
                    .collect::<Vec<_>>();
                assert_eq!(changed_ranges.len(), line_count / LINES_PER_CHANGE);
                content.set_excerpts_for_path(
                    PathKey::sorted(file_index as u64),
                    buffer,
                    changed_ranges,
                    CONTEXT_LINE_COUNT,
                    cx,
                );
                content.add_diff(diff, cx);
            });
        }
        content.update(&mut app, |content, cx| {
            content.set_all_diff_hunks_expanded(cx)
        });
        Self::new(app, content)
    }

    fn new(mut app: AppContext, content: Entity<MultiBuffer>) -> Self {
        let window = app.add_empty_window();
        app.settle();
        Self {
            app,
            window,
            content,
            closed_editors: Vec::new(),
        }
    }

    pub fn arm_timer(&mut self, seconds: u64, again: Arc<std::sync::atomic::AtomicBool>) {
        self.app.update(|cx| {
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(seconds))
                        .await;
                    if !again.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                }
            })
            .detach();
        });
    }

    pub fn hold_an_editor(self) -> (Self, Entity<Editor>) {
        let open = self.open();
        let editor = open.editor.clone();
        (open.close(), editor)
    }

    /// Waits until the timers of the closed editors are over, which keep memory until then, and
    /// makes sure that nothing keeps one of the editors.
    pub fn wait_for_timers(&mut self) {
        let deadline = Instant::now() + TIMERS_OF_EDITOR_TIMEOUT;
        loop {
            self.app.settle();
            let last_timer_due = self
                .app
                .background_executor()
                .dispatcher()
                .as_threaded()
                .expect("benchmarks run on the threaded dispatcher")
                .last_timer_due();
            let Some(due) = last_timer_due else {
                break;
            };
            assert!(
                due <= deadline,
                "a closed editor keeps timers for more than {TIMERS_OF_EDITOR_TIMEOUT:?}"
            );
            thread::sleep(due.saturating_duration_since(Instant::now()));
        }
        let kept = self
            .closed_editors
            .drain(..)
            .filter(|editor| editor.upgrade().is_some())
            .count();
        assert_eq!(kept, 0, "closed editors are still there after their timers");
    }

    pub fn open(mut self) -> OpenEditor {
        let content = self.content.clone();
        let editor = self.window.update(|window, cx| {
            let editor = window.replace_root(cx, |window, cx| {
                Editor::for_multibuffer(content, None, window, cx)
            });
            window.focus(&editor.focus_handle(cx), cx);
            editor
        });
        self.app.draw_scheduled_frames();
        OpenEditor {
            app: self.app,
            window: self.window,
            editor,
            closed_editors: self.closed_editors,
        }
    }
}

impl OpenEditor {
    pub fn with_file(line_count: usize) -> Self {
        ClosedEditor::with_file(line_count).open().still()
    }

    pub fn with_diff(file_count: usize, line_count: usize) -> Self {
        ClosedEditor::with_diff(file_count, line_count)
            .open()
            .still()
    }

    /// An editor in which nothing happens by itself.
    fn still(mut self) -> Self {
        self.app.settle_and_hold_timers();
        self
    }

    pub fn type_text(&mut self, text: &str) -> usize {
        let mut frame_count = 0;
        for character in text.chars() {
            let mut encoded = [0; 4];
            let character = character.encode_utf8(&mut encoded);
            self.window.update(|window, cx| {
                self.editor.update(cx, |editor, cx| {
                    editor.handle_input(character, window, cx);
                });
            });
            frame_count += draw_until_still(&self.app);
        }
        frame_count
    }

    pub fn scroll(&mut self, step_count: usize, rows_per_step: f64) -> usize {
        let mut frame_count = 0;
        for step in 1..=step_count {
            self.window.update(|window, cx| {
                self.editor.update(cx, |editor, cx| {
                    let top_row = step as f64 * rows_per_step;
                    editor.set_scroll_position(point(0., top_row), window, cx);
                });
            });
            frame_count += draw_until_still(&self.app);
        }
        frame_count
    }

    pub fn close(mut self) -> ClosedEditor {
        let content = self
            .editor
            .read_with(&self.app, |editor, _| editor.buffer().clone());
        self.closed_editors.push(self.editor.downgrade());
        drop(self.editor);
        self.window
            .update(|window, cx| window.replace_root(cx, |_, _| gpui::Empty));
        self.app.settle();
        ClosedEditor {
            app: self.app,
            window: self.window,
            content,
            closed_editors: self.closed_editors,
        }
    }

    pub fn text(&self) -> String {
        self.editor.read_with(&self.app, |editor, cx| {
            editor.buffer().read(cx).snapshot(cx).text()
        })
    }
}

/// Draws one frame for all that finished in the background since the last one, so that every frame
/// that is really needed counts, but not how fast the background threads were. Returns how many
/// frames that took. The last one draws nothing, it only finds out that there is nothing left.
fn draw_until_still(app: &AppContext) -> usize {
    for frame_count in 0..MAXIMUM_FRAMES_PER_ACTION {
        let has_frame = app.draw_scheduled_frames();
        app.run_until_idle_without_frames();
        if !has_frame {
            return frame_count;
        }
    }
    panic!("the window doesn't stop drawing");
}

type RendererFactory =
    Box<dyn Fn() -> anyhow::Result<Option<Box<dyn gpui::PlatformHeadlessRenderer>>>>;

fn start_app() -> AppContext {
    start_app_on(None)
}

fn start_app_on(renderer: Option<RendererFactory>) -> AppContext {
    let platform = gpui::bench_platform(renderer, gpui_platform::bench_text_system());
    let mut app = BenchAppContext::without_bencher(platform);
    app.update(|cx| {
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        settings::init(cx);
        // Motion and the blinking caret draw as many frames as fit into the time, so no two runs
        // would do the same work, and a needless redraw would be one of those frames.
        cx.set_reduce_motion(true);
        SettingsStore::update_global(cx, |store, cx| {
            store
                .set_user_settings(r#"{ "cursor_blink": false }"#, cx)
                .expect("the benchmark settings are valid");
        });
        assets::Assets.load_test_fonts(cx);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
    });
    app
}

fn rust_language() -> Arc<Language> {
    let language = Language::new(
        grammars::load_config("rust"),
        Some(tree_sitter_rust::LANGUAGE.into()),
    )
    .with_queries(grammars::load_queries("rust"))
    .expect("the bundled Rust queries are valid");
    Arc::new(language)
}

fn source_text(line_count: usize, lines_per_change: Option<usize>) -> String {
    let mut text = String::new();
    for line_index in 0..line_count {
        let is_changed =
            lines_per_change.is_some_and(|interval| line_index % interval == interval / 2);
        let value = if is_changed { "changed" } else { "value" };
        match line_index % LINES_PER_FUNCTION {
            0 => writeln!(text, "/// Returns the total of item {line_index}."),
            1 => writeln!(
                text,
                "pub fn item_{line_index}(input: &[u64], {value}: usize) -> Option<u64> {{"
            ),
            2 => writeln!(
                text,
                "    let {value}_{line_index} = input.get({line_index})?;"
            ),
            3 => writeln!(
                text,
                "    if *input > {line_index} && \"{value}\".len() == 5 {{"
            ),
            4 => writeln!(
                text,
                "        return Some({value}.checked_add({line_index})?);"
            ),
            5 => writeln!(text, "    }}"),
            6 => writeln!(text, "    Some(input.iter().sum::<u64>() + {line_index})"),
            _ => writeln!(text, "}}"),
        }
        .expect("writing to a string does not fail");
    }
    text
}

fn parsed_buffer(text: String, language: &Arc<Language>, app: &mut AppContext) -> Entity<Buffer> {
    let buffer = app.new(|cx| {
        let mut buffer = Buffer::local(text, cx);
        buffer.set_sync_parse_timeout(None);
        buffer.set_language(Some(language.clone()), cx);
        buffer
    });
    app.run_until_idle();
    buffer
}

fn diff_against(
    base_text: String,
    buffer: &Entity<Buffer>,
    app: &mut AppContext,
) -> Entity<BufferDiff> {
    let buffer_snapshot = buffer.read_with(app, |buffer, _| buffer.snapshot());
    let base_buffer = app.new(|cx| {
        let mut base_buffer = Buffer::local(base_text.clone(), cx);
        base_buffer.set_capability(Capability::ReadOnly, cx);
        base_buffer
    });
    let base_snapshot = base_buffer.read_with(app, |base_buffer, _| base_buffer.snapshot());
    let diff =
        app.new(|cx| BufferDiff::new_with_base_text_buffer(&buffer_snapshot.text, base_buffer, cx));
    let update = diff.update(app, |diff, cx| {
        diff.update_diff(
            buffer_snapshot.text.clone(),
            &base_snapshot,
            Some(Arc::from(base_text)),
            cx,
        )
    });
    let update = wait_for(update, app);
    diff.update(app, |diff, cx| {
        diff.set_snapshot(update, cx);
    });
    diff
}

fn wait_for<Output: 'static>(task: Task<Output>, app: &AppContext) -> Output {
    let output = Rc::new(RefCell::new(None));
    app.foreground_executor()
        .spawn({
            let output = output.clone();
            async move {
                *output.borrow_mut() = Some(task.await);
            }
        })
        .detach();
    app.run_until(|| output.borrow_mut().take())
}
