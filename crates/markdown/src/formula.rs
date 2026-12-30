//! Formulas drawn in place of their TeX, for Markdown that reads them
//! ([`crate::MarkdownOptions::parse_math`]). A formula within a line stands on its baseline, one on
//! lines of its own scrolls sideways. What can't be drawn stays as typed.

use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc};

use collections::HashMap;
use gpui::{
    App, AppContext as _, Bounds, Context, Corners, DevicePixels, Div, Entity, Hsla, ParsedSvg,
    Pixels, RenderImage, SharedString, Size, Subscription, SvgSize, TextStyle, Window, img, point,
};
use math_render::{FormulaStyle, render};
use settings::Settings as _;
use theme_settings::ThemeSettings;
use ui::prelude::*;
use util::ResultExt as _;

use crate::{
    CodePadding, Markdown, MarkdownElement, MarkdownElementBuilder, RenderedLine,
    parser::{CodeBlockKind, CodeBlockMetadata},
};

/// How far a formula within a line may reach into the lines around it.
const OVERHANG: Pixels = px(3.);
/// A formula that has to be smaller than this to fit its line stays as typed.
const MIN_SCALE: f32 = 0.7;
/// The surface of all formulas one message keeps drawn, in square pixels as they are shown.
const MAX_KEPT_AREA: f32 = 32_000_000.;

#[derive(Default)]
pub(crate) struct Formulas(Option<Entity<FormulaCache>>);

struct FormulaCache {
    /// `None` for what can't be drawn.
    drawn: HashMap<FormulaKey, Option<Drawn>>,
    kept_area: f32,
    _release: Subscription,
}

#[derive(PartialEq, Eq, Hash)]
struct FormulaKey {
    tex: SharedString,
    is_display: bool,
    font_size: u32,
    color: [u32; 4],
}

#[derive(Clone)]
struct Drawn {
    svg: Rc<ParsedSvg>,
    size: Size<Pixels>,
    baseline: Pixels,
    /// The picture of the SVG as it was last painted.
    raster: Rc<RefCell<Option<Raster>>>,
}

/// A picture with exactly the pixels it is painted with: resampled, a thin stroke can vanish,
/// and a plus then reads as a minus.
#[derive(Clone)]
struct Raster {
    picture: Arc<RenderImage>,
    /// The pixels asked for. A very wide picture is drawn with fewer.
    asked: Size<DevicePixels>,
    painted: Size<Pixels>,
}

impl Drawn {
    /// Its picture at `scale` times its size on the display of `window`.
    fn raster(&self, scale: f32, window: &Window, cx: &mut App) -> Option<Raster> {
        let device_scale = window.scale_factor();
        let pixels = self.size.map(|length| {
            DevicePixels((f32::from(length) * scale * device_scale).round().max(1.) as i32)
        });
        if let Some(raster) = self.raster.borrow().as_ref()
            && raster.asked == pixels
        {
            return Some(raster.clone());
        }
        let picture = cx
            .svg_renderer()
            .render_parsed(&self.svg, SvgSize::ExactSize(pixels))
            .log_err()?;
        let raster = Raster {
            picture,
            asked: pixels,
            painted: pixels.map(|length| px(length.0 as f32 / device_scale)),
        };
        if let Some(old) = self.raster.replace(Some(raster.clone())) {
            cx.drop_image(old.picture, None);
        }
        Some(raster)
    }

    fn drop_picture(&self, cx: &mut App) {
        if let Some(raster) = self.raster.take() {
            cx.drop_image(raster.picture, None);
        }
    }
}

/// A formula painted over the room that was left for it in a line.
#[derive(Clone)]
pub(crate) struct InlineFormula {
    rendered: Range<usize>,
    drawn: Drawn,
    scale: f32,
    /// How far below the top of its line the baseline of the text is.
    baseline: Pixels,
}

/// Whether a formula of `size` can still be kept beside `kept_area`, which then grows by it.
fn has_room(kept_area: &mut f32, size: Size<Pixels>) -> bool {
    let area = *kept_area + f32::from(size.width) * f32::from(size.height);
    let has_room = area <= MAX_KEPT_AREA;
    if has_room {
        *kept_area = area;
    }
    has_room
}

impl FormulaCache {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            drawn: HashMap::default(),
            kept_area: 0.,
            _release: cx.on_release(|this, cx| {
                for drawn in this.drawn.drain().filter_map(|(_, drawn)| drawn) {
                    drawn.drop_picture(cx);
                }
            }),
        }
    }
}

fn draw(tex: &str, is_display: bool, font_size: Pixels, color: Hsla, cx: &App) -> Option<Drawn> {
    let settings = ThemeSettings::get_global(cx);
    let family = gpui::font_name_with_fallbacks(&settings.ui_font.family, "system-ui").to_string();
    let svg_renderer = cx.svg_renderer();
    let style = FormulaStyle {
        font_size: font_size.into(),
        color,
        fallback_family: &family,
        is_display,
    };
    let formula = render(tex, style, &svg_renderer).log_err()?;
    let tree = svg_renderer.parse_svg(formula.svg.as_bytes()).log_err()?;
    Some(Drawn {
        svg: Rc::new(tree),
        raster: Rc::default(),
        size: gpui::size(px(formula.width), px(formula.height)),
        baseline: px(formula.baseline),
    })
}

#[cfg(test)]
impl Markdown {
    /// Each drawn formula: the pixels of its picture and the size it is painted in.
    fn formula_pictures(&self, cx: &App) -> Vec<(Size<DevicePixels>, Size<Pixels>)> {
        let Some(cache) = &self.formulas.0 else {
            return Vec::new();
        };
        cache
            .read(cx)
            .drawn
            .values()
            .flatten()
            .filter_map(|drawn| drawn.raster.borrow().clone())
            .map(|raster| (raster.picture.size(0), raster.painted))
            .collect()
    }
}

impl MarkdownElement {
    fn formula(
        &self,
        tex: &str,
        is_display: bool,
        text: &TextStyle,
        window: &Window,
        cx: &mut App,
    ) -> Option<Drawn> {
        let font_size = text.font_size.to_pixels(window.rem_size());
        let color = text.color;
        let key = FormulaKey {
            tex: SharedString::from(tex.to_string()),
            is_display,
            font_size: f32::from(font_size).to_bits(),
            color: [color.h, color.s, color.l, color.a].map(f32::to_bits),
        };
        let cache = self.markdown.update(cx, |markdown: &mut Markdown, cx| {
            markdown
                .formulas
                .0
                .get_or_insert_with(|| cx.new(FormulaCache::new))
                .clone()
        });
        if let Some(drawn) = cache.read(cx).drawn.get(&key) {
            return drawn.clone();
        }
        let drawn = draw(tex, is_display, font_size, color, cx);
        cache.update(cx, |cache, _| {
            // What is beyond the room of the message stays as typed.
            let drawn = drawn.and_then(|drawn| {
                if has_room(&mut cache.kept_area, drawn.size) {
                    return Some(drawn);
                }
                None
            });
            cache.drawn.insert(key, drawn.clone());
            drawn
        })
    }

    /// Whether a match of the search is inside, which has to be seen in what was typed.
    fn is_found(&self, range: &Range<usize>, cx: &App) -> bool {
        self.markdown
            .read(cx)
            .search_highlights
            .iter()
            .any(|found| found.start < range.end && range.start < found.end)
    }

    /// Draws the formula at `range`, whose TeX is `tex`, or writes it as it was typed.
    pub(crate) fn push_formula(
        &self,
        builder: &mut MarkdownElementBuilder,
        source: &str,
        range: &Range<usize>,
        (tex, is_display): (Range<usize>, bool),
        markdown_end: usize,
        window: &Window,
        cx: &mut App,
    ) {
        let typed = source.get(range.clone()).unwrap_or_default();
        let tex = source.get(tex).unwrap_or_default().trim();
        let text = builder.text_style();
        let drawn = (!self.is_found(range, cx))
            .then(|| self.formula(tex, is_display, &text, window, cx))
            .flatten();
        let raster = drawn
            .as_ref()
            .filter(|_| is_display)
            .and_then(|drawn| drawn.raster(1., window, cx));
        match (drawn, raster) {
            (Some(_), Some(raster)) => {
                builder.push_div(display_block(range.start, &raster), range, markdown_end);
                builder.pop_div();
                builder.current_source_index = range.end;
            }
            (Some(drawn), None) if !is_display => {
                builder.push_inline_formula(drawn, typed, range, &text, window)
            }
            _ => builder.push_text(typed, range.clone()),
        }
    }

    /// A finished ```` ```math ```` or ```` ```latex ```` block as a formula.
    pub(crate) fn formula_block(
        &self,
        range: &Range<usize>,
        kind: &CodeBlockKind,
        metadata: &CodeBlockMetadata,
        window: &Window,
        cx: &mut App,
    ) -> Option<Div> {
        let CodeBlockKind::FencedLang(language) = kind else {
            return None;
        };
        let markdown = self.markdown.read(cx);
        if !markdown.options.parse_math
            || !metadata.is_fenced_closed
            || !matches!(language.as_ref(), "math" | "latex")
            || self.is_found(range, cx)
        {
            return None;
        }
        let source = markdown.parsed_markdown.source.clone();
        let tex = source.get(metadata.content_range.clone())?.trim();
        let drawn = self.formula(tex, true, &self.style.base_text_style, window, cx)?;
        let mut block = display_block(range.start, &drawn.raster(1., window, cx)?);
        block.style().margin = self.style.code_block.margin.clone();
        Some(block)
    }
}

fn display_block(start: usize, raster: &Raster) -> Div {
    div().w_full().min_w_0().my(px(8.)).child(
        div()
            .id(("markdown-formula", start))
            .debug_selector(move || format!("markdown-formula-{start}"))
            .w_full()
            .flex()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .child(
                div().flex_none().mx_auto().child(
                    img(raster.picture.clone())
                        .w(raster.painted.width)
                        .h(raster.painted.height),
                ),
            ),
    )
}

impl MarkdownElementBuilder {
    /// Leaves room for the formula with spaces that don't break, which are copied as `typed`.
    fn push_inline_formula(
        &mut self,
        drawn: Drawn,
        typed: &str,
        range: &Range<usize>,
        text: &TextStyle,
        window: &Window,
    ) {
        let rem = window.rem_size();
        let font_size = text.font_size.to_pixels(rem);
        let line_height = text.line_height_in_pixels(rem);
        let text_system = window.text_system();
        let font = text_system.resolve_font(&text.font());
        let ascent = text_system.ascent(font, font_size);
        let descent = text_system.descent(font, font_size).abs();
        let baseline = (line_height - ascent - descent) / 2. + ascent;
        let depth = drawn.size.height - drawn.baseline;
        let scale = ((baseline + OVERHANG) / drawn.baseline)
            .min((line_height - baseline + OVERHANG) / depth.max(px(1.)))
            .min(1.);
        let space = text_system
            .advance(font, font_size, ' ')
            .map(|advance| advance.width)
            .ok();
        let Some(space) = space.filter(|space| *space > px(0.) && scale >= MIN_SCALE) else {
            self.push_text(typed, range.clone());
            return;
        };
        let count = (drawn.size.width * scale / space).ceil().max(1.) as usize;
        let room = "\u{a0}".repeat(count);
        let start = self.pending_line.text.len();
        self.push_text(&room, range.clone());
        let rendered = start..self.pending_line.text.len();
        self.pending_line.code_padding.push(CodePadding {
            rendered: rendered.clone(),
            source_index: range.start,
            copied_as: Some(SharedString::from(typed.to_string())),
        });
        self.pending_line.formulas.push(InlineFormula {
            rendered,
            drawn,
            scale,
            baseline,
        });
    }
}

impl RenderedLine {
    pub(crate) fn paint_formulas(&self, window: &mut Window, cx: &mut App) {
        if self.formulas.is_empty() {
            return;
        }
        let segments = self.wrapped_line_segments();
        for formula in &self.formulas {
            let mut room: Option<Bounds<Pixels>> = None;
            self.for_each_bounds_in_rendered_range(
                &segments,
                formula.rendered.clone(),
                |bounds, _range| {
                    room.get_or_insert(bounds);
                },
            );
            let Some(room) = room else {
                continue;
            };
            let Some(Raster {
                picture, painted, ..
            }) = formula.drawn.raster(formula.scale, window, cx)
            else {
                continue;
            };
            let device_scale = window.scale_factor();
            let on_pixel =
                |length: Pixels| px((f32::from(length) * device_scale).round() / device_scale);
            let origin = point(
                on_pixel(room.origin.x + (room.size.width - painted.width).max(px(0.)) / 2.),
                on_pixel(room.origin.y + formula.baseline - formula.drawn.baseline * formula.scale),
            );
            window
                .paint_image(
                    Bounds {
                        origin,
                        size: painted,
                    },
                    Bounds {
                        origin,
                        size: painted,
                    },
                    Corners::default(),
                    picture,
                    0,
                    false,
                )
                .log_err();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, size};

    use super::*;
    use crate::MarkdownStyle;

    #[gpui::test]
    fn what_is_no_formula_or_cannot_be_drawn_shows_as_typed(cx: &mut TestAppContext) {
        cx.update(|cx| {
            settings::init(cx);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let source = "Pay $5 and $10 for $x^2$ today.\n\n$$\\frac{1}{$$\n\necho $HOME/$USER";
        let cx = cx.add_empty_window();
        let markdown = cx.new(|cx| Markdown::new_answer(source.into(), None, cx));
        cx.run_until_parked();
        let (text, _) = cx.draw(Default::default(), size(px(600.), px(600.)), |_, _| {
            MarkdownElement::new(markdown, MarkdownStyle::default())
        });
        let shown: Vec<_> = text
            .text
            .lines
            .iter()
            .map(|line| line.layout.text())
            .collect();
        let shown = shown.join("\n");

        assert!(shown.contains("Pay $5 and $10 for "), "{shown}");
        assert!(!shown.contains("x^2"), "the formula is drawn: {shown}");
        assert!(shown.contains("$$\\frac{1}{$$"), "{shown}");
        assert!(shown.contains("echo $HOME/$USER"), "{shown}");

        let large = gpui::size(px(1000.), px(2000.));
        let mut kept_area = 0.;
        let kept = (0..20).filter(|_| has_room(&mut kept_area, large)).count();
        assert_eq!(kept, 16);
        assert!(has_room(&mut kept_area, gpui::size(px(0.), px(0.))));
    }

    struct Answer(Entity<Markdown>);

    impl Render for Answer {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            MarkdownElement::new(self.0.clone(), MarkdownStyle::default())
        }
    }

    #[gpui::test]
    fn a_formula_is_drawn_with_the_pixels_it_is_painted_with(cx: &mut TestAppContext) {
        cx.update(|cx| {
            settings::init(cx);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        for scale_factor in [1., 2.] {
            let source = "A fraction $\\frac{a}{b}$ and\n\n$$a_1 + a_2 = c$$";
            let markdown = cx.new(|cx| Markdown::new_answer(source.into(), None, cx));
            let shown = markdown.clone();
            let (_, cx) = cx.add_window_view(|_, _| Answer(shown));
            cx.simulate_scale_factor_change(scale_factor);
            cx.run_until_parked();
            let pictures = markdown.read_with(cx, |markdown, cx| markdown.formula_pictures(cx));
            assert_eq!(pictures.len(), 2);
            for (pixels, painted) in pictures {
                let expected = painted.map(|length| (f32::from(length) * scale_factor).round());
                let pixels = pixels.map(|length| length.0 as f32);
                assert_eq!(pixels, expected, "at scale {scale_factor}");
            }
        }

        // Wider than gpui draws a picture, so it has fewer pixels than were asked for.
        let source = "$$\\rule{400em}{10em}$$";
        let markdown = cx.new(|cx| Markdown::new_answer(source.into(), None, cx));
        cx.run_until_parked();
        let shown = markdown.clone();
        let (_, cx) = cx.add_window_view(|_, _| Answer(shown));
        cx.simulate_scale_factor_change(2.);
        cx.run_until_parked();
        let picture = |cx: &mut gpui::VisualTestContext| {
            markdown.read_with(cx, |markdown, cx| {
                let cache = markdown.formulas.0.as_ref().expect("a formula was drawn");
                let drawn = cache.read(cx).drawn.values().flatten().next();
                let raster = drawn.and_then(|drawn| drawn.raster.borrow().clone());
                raster.expect("it was painted").picture
            })
        };
        let first = picture(cx);
        markdown.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(Arc::ptr_eq(&first, &picture(cx)), "it was drawn again");
    }
}
