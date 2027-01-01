//! Records every frame the window draws after an input until it comes to rest, and finds what
//! went away and came back. What is compared is what was painted: letters with their size, font
//! and colour, icons, fills, and where the named elements are.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use gpui::{
    AssetSource, Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, GlyphId, HeadlessAtlas,
    Keystroke, LineLayout, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    NoopTextSystem, Pixels, PlatformAtlas, PlatformHeadlessRenderer, PlatformInput,
    PlatformTextSystem, RenderGlyphParams, Result, Scene, ShapedGlyph, ShapedRun, SharedString,
    Size, TestAppContext, TestDispatcher, TextRenderingMode, VisualTestContext, point, px, size,
};
use parking_lot::Mutex;

mod keyword_animation;

/// A frame can be drawn between any two steps of this length.
const TIME_STEP: Duration = Duration::from_millis(8);
const TILE_HEIGHT_PER_FONT: i32 = 1000;
const ADVANCE: f32 = 0.6;

/// Lays out text like GPUI's text system for tests, but paints glyphs whose tiles say which
/// letter, font and size they are.
#[derive(Default)]
struct ReadableTextSystem {
    fonts: Mutex<Vec<Font>>,
}

impl PlatformTextSystem for ReadableTextSystem {
    fn add_fonts(&self, _: Vec<Cow<'static, [u8]>>) -> Result<()> {
        Ok(())
    }

    fn all_font_names(&self) -> Vec<String> {
        Vec::new()
    }

    fn font_id(&self, font: &Font) -> Result<FontId> {
        let mut fonts = self.fonts.lock();
        let index = fonts
            .iter()
            .position(|known| known == font)
            .unwrap_or_else(|| {
                fonts.push(font.clone());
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

    fn advance(&self, _: FontId, _: GlyphId) -> Result<Size<f32>> {
        Ok(size(ADVANCE * 1000., 0.))
    }

    fn glyph_for_char(&self, _: FontId, character: char) -> Option<GlyphId> {
        Some(GlyphId(character as u32))
    }

    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        let font_size = (params.font_size.as_f32() * params.scale_factor).round() as i32;
        Ok(Bounds {
            origin: point(DevicePixels(0), DevicePixels(0)),
            size: size(
                DevicePixels(params.glyph_id.0 as i32),
                DevicePixels(params.font_id.0 as i32 * TILE_HEIGHT_PER_FONT + font_size),
            ),
        })
    }

    fn rasterize_glyph(
        &self,
        _: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        Ok((raster_bounds.size, Vec::new()))
    }

    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout {
        let mut width = px(0.);
        let mut start = 0;
        let mut shaped_runs = Vec::new();
        for run in runs {
            let end = (start + run.len).min(text.len());
            let glyphs = text
                .get(start..end)
                .unwrap_or_default()
                .char_indices()
                .map(|(index, character)| {
                    let position = point(width, px(0.));
                    width += font_size * ADVANCE;
                    ShapedGlyph {
                        id: GlyphId(character as u32),
                        position,
                        index: start + index,
                        is_emoji: false,
                        is_rtl: false,
                    }
                })
                .collect::<Vec<_>>();
            start = end;
            if !glyphs.is_empty() {
                shaped_runs.push(ShapedRun {
                    font_id: run.font_id,
                    glyphs,
                });
            }
        }
        let metrics = NoopTextSystem.font_metrics(FontId(0));
        LineLayout {
            font_size,
            width,
            ascent: font_size * (metrics.ascent / metrics.units_per_em as f32),
            descent: font_size * (metrics.descent / metrics.units_per_em as f32),
            runs: shaped_runs,
            len: text.len(),
        }
    }

    fn recommended_rendering_mode(&self, _: FontId, _: Pixels) -> TextRenderingMode {
        TextRenderingMode::Grayscale
    }
}

/// Every icon is a square, so that icons are painted and each path has a tile of its own.
struct SquareIcons;

impl AssetSource for SquareIcons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(path.ends_with(".svg").then_some(Cow::Borrowed(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16"/></svg>"#
                .as_slice(),
        )))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Letter {
    y: i32,
    x: i32,
    pub(crate) character: char,
    /// The font and its size, as one number.
    pub(crate) face: i32,
    color: [i32; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Painted {
    letters: Vec<Letter>,
}

thread_local! {
    static PAINTED: RefCell<Painted> = RefCell::default();
}

/// Reads the scene instead of drawing it.
struct SceneReader {
    atlas: Arc<HeadlessAtlas>,
}

impl PlatformHeadlessRenderer for SceneReader {
    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        _: Size<DevicePixels>,
    ) -> Result<image::RgbaImage> {
        let mut letters = scene
            .monochrome_sprites
            .iter()
            .filter_map(|sprite| {
                let origin = sprite.bounds.origin;
                let mask = sprite.content_mask.bounds;
                let is_visible = origin.x >= mask.left()
                    && origin.x < mask.right()
                    && origin.y >= mask.top()
                    && origin.y < mask.bottom()
                    && sprite.color.a > 0.;
                // Icons are painted from tiles, which are square; the letters' never are, as no
                // letter has the code of a font size.
                let (width, height) = (
                    sprite.tile.bounds.size.width.0,
                    sprite.tile.bounds.size.height.0,
                );
                if !is_visible || width == height {
                    return None;
                }
                let character = char::from_u32(width as u32)?;
                let hundredths = |value: f32| (value * 100.).round() as i32;
                (!character.is_whitespace()).then(|| Letter {
                    y: origin.y.as_f32().round() as i32,
                    x: origin.x.as_f32().round() as i32,
                    character,
                    face: height,
                    color: [
                        hundredths(sprite.color.h),
                        hundredths(sprite.color.s),
                        hundredths(sprite.color.l),
                        hundredths(sprite.color.a),
                    ],
                })
            })
            .collect::<Vec<_>>();
        letters.sort();
        PAINTED.with_borrow_mut(|painted| painted.letters = letters);
        Ok(image::RgbaImage::new(1, 1))
    }

    fn render_scene(&mut self, _: &Scene, _: Size<DevicePixels>) -> Result<()> {
        Ok(())
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.atlas.clone()
    }
}

/// Runs `test` with each of the seeds, which decide in which order background work answers.
pub(crate) fn run(seeds: std::ops::Range<u64>, test: impl AsyncFn(&mut TestAppContext)) {
    run_with_motion(false, seeds, test)
}

/// Like [`run`], with surfaces that fade and slide as they do by default.
pub(crate) fn run_moving(seeds: std::ops::Range<u64>, test: impl AsyncFn(&mut TestAppContext)) {
    run_with_motion(true, seeds, test)
}

fn run_with_motion(
    is_moving: bool,
    seeds: std::ops::Range<u64>,
    test: impl AsyncFn(&mut TestAppContext),
) {
    for seed in seeds {
        let dispatcher = TestDispatcher::new(seed);
        let mut cx = TestAppContext::build_with_headless_renderer(
            dispatcher.clone(),
            None,
            Arc::new(ReadableTextSystem::default()),
            Arc::new(SquareIcons),
            || {
                Ok(Some(Box::new(SceneReader {
                    atlas: Arc::default(),
                })))
            },
        );
        cx.update(|cx| {
            cx.set_reduce_motion(!is_moving);
            ui::enable_surface_motion(is_moving, cx);
        });
        let executor = cx.foreground_executor().clone();
        executor.block_test(test(&mut cx));
        cx.run_until_parked();
        cx.update(|cx| {
            cx.background_executor().forbid_parking();
            cx.quit();
        });
        cx.run_until_parked();
        drop(cx);
        dispatcher.drain_tasks();
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Frame {
    painted: Painted,
    /// Where each named element is, in half pixels.
    places: BTreeMap<String, [i32; 4]>,
    /// Where one color fills a rectangle, and how opaque it is in percent.
    fills: Vec<([i32; 4], i32)>,
}

impl Frame {
    pub(crate) fn take(cx: &mut VisualTestContext) -> Self {
        cx.update(|window, _| window.render_to_image())
            .expect("the scene is read");
        let painted = PAINTED.with_borrow(Clone::clone);
        let halves = |value: Pixels| (value.as_f32() * 2.).round() as i32;
        let mut places = BTreeMap::new();
        for (name, bounds) in cx.debug_bounds_with_prefix("") {
            places.insert(
                name,
                [
                    halves(bounds.left()),
                    halves(bounds.top()),
                    halves(bounds.right()),
                    halves(bounds.bottom()),
                ],
            );
        }
        let fills = cx.update(|window, _| window.painted_quads());
        let fills = fills
            .into_iter()
            .filter_map(|quad| {
                let opacity = (quad.background.as_solid()?.a * 100.).round() as i32;
                let edges = [
                    quad.bounds.left(),
                    quad.bounds.top(),
                    quad.bounds.right(),
                    quad.bounds.bottom(),
                ];
                (opacity > 0).then(|| (edges.map(|edge| edge.as_f32().round() as i32), opacity))
            })
            .collect();
        Self {
            painted,
            places,
            fills,
        }
    }

    pub(crate) fn place(&self, name: &str) -> Option<[i32; 4]> {
        self.places.get(name).copied()
    }

    /// How opaque the strongest fill is that covers exactly the element, in percent.
    pub(crate) fn fill_of(&self, name: &str) -> i32 {
        let Some(place) = self.place(name) else {
            return 0;
        };
        self.fills
            .iter()
            .filter(|(bounds, _)| {
                bounds
                    .iter()
                    .zip(place)
                    .all(|(edge, wanted)| (edge - wanted).abs() <= 1)
            })
            .map(|(_, opacity)| *opacity)
            .max()
            .unwrap_or_default()
    }

    /// Where the caret is in the element.
    pub(crate) fn caret_in(&self, name: &str) -> Option<[i32; 4]> {
        let [left, top, right, bottom] = self.place(name)?;
        self.fills
            .iter()
            .map(|(bounds, _)| *bounds)
            .find(|[start, upper, end, lower]| {
                (1..=4).contains(&(end - start))
                    && lower - upper >= 20
                    && *start >= left
                    && *end <= right
                    && *upper >= top
                    && *lower <= bottom
            })
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.places.keys().map(String::as_str)
    }

    pub(crate) fn letters_in(&self, name: &str) -> Vec<Letter> {
        let Some([left, top, right, bottom]) = self.place(name) else {
            return Vec::new();
        };
        self.painted
            .letters
            .iter()
            .filter(|letter| (left..right).contains(&letter.x) && (top..bottom).contains(&letter.y))
            .copied()
            .collect()
    }

    /// The text in an element, without its spaces.
    pub(crate) fn text_in(&self, name: &str) -> String {
        self.letters_in(name)
            .iter()
            .map(|letter| letter.character)
            .collect()
    }

    /// The pieces of text on screen, each with its look but not its place.
    fn lines(&self) -> BTreeSet<(String, i32, [i32; 4])> {
        let mut lines = BTreeSet::new();
        for row in self
            .painted
            .letters
            .chunk_by(|letter, next| letter.y == next.y)
        {
            for piece in row.chunk_by(|letter, next| {
                let advance = (letter.face % TILE_HEIGHT_PER_FONT) as f32 * ADVANCE;
                (next.x - letter.x) as f32 <= advance * 2.5
                    && letter.face == next.face
                    && letter.color == next.color
            }) {
                if let Some(first) = piece.first() {
                    lines.insert((
                        piece.iter().map(|letter| letter.character).collect(),
                        first.face,
                        first.color,
                    ));
                }
            }
        }
        lines
    }
}

/// The frames from before an input to the rest after it, without repeated ones.
pub(crate) struct Recording(pub(crate) Vec<Frame>);

/// Draws every frame that follows from `input`: after each task that runs, and after each step of
/// time, until nothing has changed for `quiet`.
///
/// A frame that makes the window draw again in the same update, as one that measures itself and
/// notifies does, is not recorded: tests draw the next one at once, while the screen shows both.
/// Where a view does that, count what each of its draws had instead, as
/// `the_panel_has_its_width_the_first_time_it_is_drawn` does.
pub(crate) fn record(
    cx: &mut VisualTestContext,
    quiet: Duration,
    input: impl FnOnce(&mut VisualTestContext),
) -> Recording {
    fn take(frames: &mut Vec<Frame>, cx: &mut VisualTestContext) -> bool {
        let frame = Frame::take(cx);
        let is_new = frames.last() != Some(&frame);
        if is_new {
            frames.push(frame);
        }
        is_new
    }
    let mut frames = vec![Frame::take(cx)];
    input(cx);
    take(&mut frames, cx);
    let mut still = Duration::ZERO;
    let mut total = Duration::ZERO;
    while still < quiet && total < Duration::from_secs(5) {
        let mut has_changed = false;
        while cx.executor().tick() {
            has_changed |= take(&mut frames, cx);
        }
        cx.update(|window, cx| window.simulate_next_frame(cx));
        has_changed |= take(&mut frames, cx);
        still = if has_changed {
            Duration::ZERO
        } else {
            still + TIME_STEP
        };
        total += TIME_STEP;
        cx.executor().advance_clock(TIME_STEP);
    }
    Recording(frames)
}

/// The values of one thing over the frames, each once for as long as it lasts, that were there
/// before with something else in between.
fn returns<Value: PartialEq>(values: impl IntoIterator<Item = Value>) -> bool {
    let mut distinct: Vec<Value> = Vec::new();
    for value in values {
        if distinct.last() == Some(&value) {
            continue;
        }
        if distinct.contains(&value) {
            return true;
        }
        distinct.push(value);
    }
    false
}

impl Recording {
    /// The elements and texts that went away or changed and came back.
    pub(crate) fn flickers(&self) -> Vec<String> {
        let names = self
            .0
            .iter()
            .flat_map(|frame| frame.places.keys())
            .collect::<BTreeSet<_>>();
        let mut flickers = names
            .into_iter()
            .filter(|name| returns(self.0.iter().map(|frame| frame.place(name))))
            .map(|name| {
                let places = self
                    .0
                    .iter()
                    .map(|frame| frame.place(name))
                    .collect::<Vec<_>>();
                format!("{name}: {places:?}")
            })
            .collect::<Vec<_>>();
        let frames = self.0.iter().map(Frame::lines).collect::<Vec<_>>();
        let first_and_last = frames.first().zip(frames.last());
        let lines = frames.iter().flatten().collect::<BTreeSet<_>>();
        for line in lines {
            let is_shown = frames
                .iter()
                .map(|lines| lines.contains(line))
                .collect::<Vec<_>>();
            let was_there = first_and_last
                .is_some_and(|(first, last)| first.contains(line) || last.contains(line));
            if was_there && returns(is_shown.iter().copied()) {
                flickers.push(format!("{line:?}: {is_shown:?}"));
            }
        }
        flickers
    }

    /// Also what was there only between the first and the last frame, or passed through a place
    /// that is neither its first nor its last: for an input that has a single result.
    pub(crate) fn detours(&self) -> Vec<String> {
        let mut detours = self.flickers();
        let (Some(first), Some(last)) = (self.0.first(), self.0.last()) else {
            return detours;
        };
        let names = self
            .0
            .iter()
            .flat_map(|frame| frame.places.keys())
            .collect::<BTreeSet<_>>();
        for name in names {
            for frame in &self.0 {
                let place = frame.place(name);
                if place != first.place(name) && place != last.place(name) {
                    detours.push(format!(
                        "{name}: {:?} → {place:?} → {:?}",
                        first.place(name),
                        last.place(name)
                    ));
                    break;
                }
            }
        }
        let (first, last) = (first.lines(), last.lines());
        let passing = self
            .0
            .iter()
            .flat_map(Frame::lines)
            .filter(|line| !first.contains(line) && !last.contains(line))
            .collect::<BTreeSet<_>>();
        detours.extend(
            passing
                .into_iter()
                .map(|line| format!("only in between: {line:?}")),
        );
        detours
    }

    /// Fills that went away and came back, or were there only between the first and the last
    /// frame. Marks under the mouse, selections and the caret are fills.
    #[track_caller]
    pub(crate) fn assert_fills_direct(&self, input: &str) {
        let fills = self
            .0
            .iter()
            .flat_map(|frame| frame.fills.iter())
            .collect::<BTreeSet<_>>();
        let detours = fills
            .into_iter()
            .map(|fill| {
                let is_shown = self
                    .0
                    .iter()
                    .map(|frame| frame.fills.contains(fill))
                    .collect::<Vec<_>>();
                (fill, is_shown)
            })
            .filter(|(_, is_shown)| returns(is_shown.iter().copied()))
            .map(|(fill, is_shown)| format!("{fill:?}: {is_shown:?}"))
            .collect::<Vec<_>>();
        assert!(
            detours.is_empty(),
            "{input}: fills did not go straight to their result:\n{}",
            detours.join("\n")
        );
    }

    #[track_caller]
    pub(crate) fn assert_steady(&self, input: &str) {
        let flickers = self.flickers();
        assert!(
            flickers.is_empty(),
            "{input}: went away and came back:\n{}",
            flickers.join("\n")
        );
    }

    #[track_caller]
    pub(crate) fn assert_direct(&self, input: &str) {
        let detours = self.detours();
        assert!(
            detours.is_empty(),
            "{input}: did not go straight to its result:\n{}",
            detours.join("\n")
        );
    }
}

/// Moves the mouse onto the middle of the element.
pub(crate) fn point_at(cx: &mut VisualTestContext, name: &str) {
    let position = cx
        .debug_bounds_with_prefix(name)
        .into_iter()
        .find(|(painted, _)| painted == name)
        .map(|(_, bounds)| bounds.center())
        .unwrap_or_else(|| panic!("{name} is painted"));
    let moved = PlatformInput::MouseMove(MouseMoveEvent {
        position,
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    cx.update(|window, cx| window.dispatch_event(moved, cx));
}

pub(crate) fn press(cx: &mut VisualTestContext, keystroke: &str) {
    let keystroke = Keystroke::parse(keystroke).expect("the keystroke is valid");
    cx.update(|window, cx| window.dispatch_keystroke(keystroke, cx));
}

/// A click without waiting for what follows from it.
pub(crate) fn click(cx: &mut VisualTestContext, name: &str) {
    let position = cx
        .debug_bounds_with_prefix(name)
        .into_iter()
        .find(|(painted, _)| painted == name)
        .map(|(_, bounds)| bounds.center())
        .unwrap_or_else(|| panic!("{name} is painted"));
    let down = PlatformInput::MouseDown(MouseDownEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    let up = PlatformInput::MouseUp(MouseUpEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 1,
    });
    for event in [down, up] {
        cx.update(|window, cx| window.dispatch_event(event, cx));
    }
}

pub(crate) fn click_and_settle(cx: &mut VisualTestContext, name: &str) {
    click(cx, name);
    record(cx, super::LONG_QUIET, |_| {});
}
