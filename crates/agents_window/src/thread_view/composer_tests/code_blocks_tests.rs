use std::borrow::Cow;
use std::sync::Arc;

use gpui::{
    Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, GlyphId, LineLayout, NoopTextSystem,
    Pixels, PlatformTextSystem, RenderGlyphParams, Result, Size, TestDispatcher, TextRenderingMode,
    UpdateGlobal as _,
};
use parking_lot::Mutex;
use settings::{FontFamilyName, SettingsStore};

use super::view_tests::{answer, user};
use super::*;

const CODE_MESSAGE_UI_FONT: &str = "Agent Message UI Test";
const CODE_MESSAGE_CODE_FONT: &str = "Agent Message Code Test";
const CODE_BLOCK_MESSAGE: &str = "This is my code:\n```ts\nexport function sum(a: number, b: number): number {\n  return a + b;\n}\n```\nAlso `inline code`, a list:\n- one\n- two";

#[derive(Clone, Debug)]
struct CodeMessageRun {
    family: String,
    len: usize,
}

#[derive(Clone, Debug)]
struct CodeMessageShapedLine {
    text: String,
    runs: Vec<CodeMessageRun>,
}

impl CodeMessageShapedLine {
    fn families_covering(&self, needle: &str) -> Option<Vec<String>> {
        let start = self.text.find(needle)?;
        let end = start + needle.len();
        let mut families = Vec::new();
        let mut offset = 0;
        for run in &self.runs {
            let run_end = offset + run.len;
            if run_end > start && offset < end {
                families.push(run.family.clone());
            }
            offset = run_end;
        }
        Some(families)
    }
}

#[derive(Default)]
struct CodeMessageTextSystem {
    fonts: Arc<Mutex<Vec<Font>>>,
    shaped: Arc<Mutex<Vec<CodeMessageShapedLine>>>,
}

impl PlatformTextSystem for CodeMessageTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        NoopTextSystem.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        NoopTextSystem.all_font_names()
    }

    fn font_id(&self, descriptor: &Font) -> Result<FontId> {
        let mut fonts = self.fonts.lock();
        let index = fonts
            .iter()
            .position(|font| font == descriptor)
            .unwrap_or_else(|| {
                fonts.push(descriptor.clone());
                fonts.len() - 1
            });
        Ok(FontId(index))
    }

    fn font_metrics(&self, font_id: FontId) -> FontMetrics {
        NoopTextSystem.font_metrics(font_id)
    }

    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Bounds<f32>> {
        NoopTextSystem.typographic_bounds(font_id, glyph_id)
    }

    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        NoopTextSystem.advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: FontId, character: char) -> Option<GlyphId> {
        NoopTextSystem.glyph_for_char(font_id, character)
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        NoopTextSystem.glyph_raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        NoopTextSystem.rasterize_glyph(params, raster_bounds)
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        let recorded_runs = {
            let fonts = self.fonts.lock();
            runs.iter()
                .map(|run| CodeMessageRun {
                    family: fonts
                        .get(run.font_id.0)
                        .map(|font| font.family.to_string())
                        .unwrap_or_default(),
                    len: run.len,
                })
                .collect()
        };
        self.shaped.lock().push(CodeMessageShapedLine {
            text: text.to_string(),
            runs: recorded_runs,
        });
        NoopTextSystem.layout_line(text, font_size, runs)
    }

    fn recommended_rendering_mode(&self, font_id: FontId, font_size: Pixels) -> TextRenderingMode {
        NoopTextSystem.recommended_rendering_mode(font_id, font_size)
    }
}

fn set_code_message_fonts(cx: &mut TestAppContext) {
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.ui_font_family = Some(FontFamilyName(CODE_MESSAGE_UI_FONT.into()));
                settings.theme.ui_font_size = Some(15_f32.into());
                settings.theme.buffer_font_family =
                    Some(FontFamilyName(CODE_MESSAGE_CODE_FONT.into()));
                settings.theme.buffer_font_size = Some(13_f32.into());
            });
        });
    });
    cx.run_until_parked();
}

fn type_code_message_lines(cx: &mut VisualTestContext, lines: &[&str]) {
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            cx.simulate_keystrokes("shift-enter");
        }
        cx.simulate_input(line);
    }
    cx.run_until_parked();
}

fn markdown_bounds_in_code_message_row(
    cx: &mut VisualTestContext,
    prefix: &str,
    row_selector: &str,
) -> Vec<(String, Bounds<Pixels>)> {
    let row = assert_bounds(cx, row_selector);
    cx.debug_bounds_with_prefix(prefix)
        .into_iter()
        .filter(|(_, bounds)| row.contains(&bounds.center()))
        .collect()
}

fn assert_code_message_fonts(
    shaped: &[CodeMessageShapedLine],
    needle: &str,
    family: &str,
    at_least: usize,
) {
    let matching: Vec<_> = shaped
        .iter()
        .filter_map(|line| line.families_covering(needle))
        .collect();
    assert!(
        matching.len() >= at_least,
        "{needle:?} should be shaped at least {at_least} times, found {matching:?}"
    );
    for families in matching {
        assert!(
            !families.is_empty() && families.iter().all(|found| found.as_str() == family),
            "{needle:?} should be drawn in {family:?}, found {families:?}"
        );
    }
}

async fn field_code_font_case(
    cx: &mut TestAppContext,
    shaped: Arc<Mutex<Vec<CodeMessageShapedLine>>>,
) {
    let app_state = init(cx);
    set_code_message_fonts(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    cx.run_until_parked();
    type_code_message_lines(
        cx,
        &[
            "This is my code:",
            "```ts",
            "export function sum(a: number, b: number): number {",
            "  return a + b;",
            "}",
            "```",
            "Also `inline code`, a list:",
        ],
    );
    let field_text = composer_text(&view, cx);
    assert!(
        field_text.starts_with("This is my code:\n```ts\nexport function sum"),
        "the message is typed into the field: {field_text:?}"
    );
    shaped.lock().clear();
    draw(cx);
    let lines = shaped.lock().clone();
    assert_code_message_fonts(&lines, "export function sum", CODE_MESSAGE_CODE_FONT, 1);
    assert_code_message_fonts(&lines, "return a + b", CODE_MESSAGE_CODE_FONT, 1);
    assert_code_message_fonts(&lines, "This is my code:", CODE_MESSAGE_UI_FONT, 1);
}

async fn sent_message_code_formatting_case(
    cx: &mut TestAppContext,
    shaped: Arc<Mutex<Vec<CodeMessageShapedLine>>>,
) {
    let app_state = init(cx);
    set_code_message_fonts(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
    cx.run_until_parked();
    let entries = vec![user(CODE_BLOCK_MESSAGE), answer(CODE_BLOCK_MESSAGE, cx)];
    push_entries(&view, cx, entries);
    shaped.lock().clear();
    draw(cx);
    draw(cx);

    for row in ["timeline-row-content-0", "timeline-row-content-1"] {
        let code_blocks = markdown_bounds_in_code_message_row(cx, "markdown-code-block-", row);
        assert_eq!(
            code_blocks.len(),
            1,
            "{row} shows the fenced block as a code block: {code_blocks:?}"
        );
        let markers = markdown_bounds_in_code_message_row(cx, "markdown-list-marker-", row);
        assert_eq!(markers.len(), 2, "{row} shows both list items: {markers:?}");
    }

    let lines = shaped.lock().clone();
    assert_code_message_fonts(&lines, "export function sum", CODE_MESSAGE_CODE_FONT, 2);
    assert_code_message_fonts(&lines, "return a + b", CODE_MESSAGE_CODE_FONT, 2);
    assert_code_message_fonts(&lines, "inline code", CODE_MESSAGE_CODE_FONT, 2);
    assert_code_message_fonts(&lines, "This is my code:", CODE_MESSAGE_UI_FONT, 2);
}

#[test]
fn the_message_field_sets_a_fenced_block_in_the_code_font() {
    let dispatcher = TestDispatcher::new(0);
    let text_system = CodeMessageTextSystem::default();
    let shaped = text_system.shaped.clone();
    let mut cx = TestAppContext::build_with_text_system(
        dispatcher.clone(),
        Some("the_message_field_sets_a_fenced_block_in_the_code_font"),
        Arc::new(text_system),
    );
    let executor = cx.foreground_executor().clone();
    executor.block_test(field_code_font_case(&mut cx, shaped));
    cx.run_until_parked();
    cx.update(|cx| {
        cx.background_executor().forbid_parking();
        cx.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();
}

#[test]
fn a_sent_message_shows_code_blocks_inline_code_and_lists_like_an_answer() {
    let dispatcher = TestDispatcher::new(0);
    let text_system = CodeMessageTextSystem::default();
    let shaped = text_system.shaped.clone();
    let mut cx = TestAppContext::build_with_text_system(
        dispatcher.clone(),
        Some("a_sent_message_shows_code_blocks_inline_code_and_lists_like_an_answer"),
        Arc::new(text_system),
    );
    let executor = cx.foreground_executor().clone();
    executor.block_test(sent_message_code_formatting_case(&mut cx, shaped));
    cx.run_until_parked();
    cx.update(|cx| {
        cx.background_executor().forbid_parking();
        cx.quit();
    });
    cx.run_until_parked();
    drop(cx);
    dispatcher.drain_tasks();
}

#[gpui::test]
async fn a_new_line_after_a_closing_fence_starts_at_the_left_edge(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let launcher = agent(json!([]), json!([]));
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    cx.run_until_parked();
    type_code_message_lines(
        cx,
        &[
            "This is my code:",
            "```ts",
            "export function sum(a: number, b: number): number {",
            "  return a + b;",
            "}",
            "```",
            "After the code.",
        ],
    );
    let field_text = composer_text(&view, cx);
    assert_eq!(
        field_text.lines().last(),
        Some("After the code."),
        "a new line after a closing fence starts at the left edge: {field_text:?}"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let sent = prompts(&launcher);
    let sent_text = sent
        .first()
        .and_then(|prompt| prompt.pointer("/0/text"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        sent_text.lines().last(),
        Some("After the code."),
        "the line after the closing fence is sent at the left edge: {sent_text:?}"
    );
}
