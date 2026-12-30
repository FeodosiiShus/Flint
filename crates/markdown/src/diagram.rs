//! Mermaid blocks drawn as diagrams, for a view that asks for it with
//! [`MarkdownElement::diagrams`]. A block is drawn once its closing fence is there; until then, when
//! it can't be drawn and when the reader asks for it, the code block shows as always.

use std::{ops::Range, rc::Rc, sync::Arc, time::Duration};

use collections::{HashMap, HashSet};
use futures::{FutureExt as _, select_biased};
use gpui::{
    App, AppContext as _, Context, DevicePixels, Div, Entity, Image, ImageFormat, IntoElement,
    ObjectFit, RenderImage, SharedString, Size, StyledImage as _, Subscription, SvgSize, Task,
    TextStyle, WeakEntity, Window, img,
};
use mermaid_render::{MermaidTheme, RenderError, on_background, render_to_svg};
use settings::Settings as _;
use theme_settings::ThemeSettings;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use crate::{
    Markdown, MarkdownElement,
    code_buttons::render_copy_code_block_button,
    parser::{CodeBlockKind, CodeBlockMetadata},
};

/// Opens a diagram large. The picture is an SVG on the background of the theme.
pub type OpenDiagram = Rc<dyn Fn(Arc<Image>, &mut Window, &mut App)>;

const TIME_LIMIT: Duration = Duration::from_secs(10);
/// The text of the widest column: a diagram wider than that is drawn for it.
const MAX_DRAWN_WIDTH: f32 = 736.;
const MAX_DRAWN_AREA: f32 = 2048. * 2048.;
/// How far the large picture of a diagram may be from its natural size.
const OPENED_SCALE: f32 = 4.;
const OPENED_SIDE: f32 = 2048.;

#[derive(Default)]
pub(crate) struct Diagrams {
    by_source: HashMap<SharedString, Entity<Diagram>>,
    /// The blocks, by where they start, that the reader turned to their source.
    showing_source: HashSet<usize>,
}

struct Diagram {
    source: SharedString,
    theme: MermaidTheme,
    /// The pixels of a point on the display it was drawn for.
    device_scale: f32,
    state: DiagramState,
    _drawing: Task<()>,
    _release: Subscription,
}

#[derive(Clone)]
enum DiagramState {
    Drawing,
    Drawn(Drawn),
    Failed(SharedString),
}

#[derive(Clone)]
struct Drawn {
    picture: Arc<RenderImage>,
    size: Size<f32>,
    /// The size it is laid out in where there is room for it.
    shown: Size<f32>,
    svg: Arc<str>,
    background: gpui::Hsla,
}

impl Diagram {
    fn new(
        source: SharedString,
        theme: MermaidTheme,
        device_scale: f32,
        markdown: WeakEntity<Markdown>,
        cx: &mut Context<Self>,
    ) -> Self {
        let drawing = Self::draw(source.clone(), theme.clone(), device_scale, markdown, cx);
        Self {
            source,
            theme,
            device_scale,
            state: DiagramState::Drawing,
            _drawing: drawing,
            _release: cx.on_release(|this, cx| {
                if let DiagramState::Drawn(drawn) = &this.state {
                    cx.drop_image(drawn.picture.clone(), None);
                }
            }),
        }
    }

    /// What was drawn before stays until the new picture is there.
    fn redraw(
        &mut self,
        theme: MermaidTheme,
        device_scale: f32,
        markdown: WeakEntity<Markdown>,
        cx: &mut Context<Self>,
    ) {
        self.theme = theme.clone();
        self.device_scale = device_scale;
        self._drawing = Self::draw(self.source.clone(), theme, device_scale, markdown, cx);
    }

    fn draw(
        source: SharedString,
        theme: MermaidTheme,
        device_scale: f32,
        markdown: WeakEntity<Markdown>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let svg_renderer = cx.svg_renderer();
        let background = theme.background;
        let mut drawing = cx
            .background_spawn(async move {
                let svg = render_to_svg(&source, &theme, &svg_renderer)?;
                let tree = svg_renderer
                    .parse_svg(svg.as_bytes())
                    .map_err(|error| RenderError::Failed(error.into()))?;
                let size = tree.size();
                let scale = (MAX_DRAWN_WIDTH / size.width)
                    .min((MAX_DRAWN_AREA / (size.width * size.height)).sqrt())
                    .min(1.);
                // Exactly the pixels it is shown with: resampled, thin lines break up.
                let pixels = gpui::size(size.width, size.height).map(|length| {
                    DevicePixels((length * scale * device_scale).round().max(1.) as i32)
                });
                let shown = if scale < 1. {
                    size
                } else {
                    pixels.map(|length| length.0 as f32 / device_scale)
                };
                let picture = svg_renderer
                    .render_parsed(&tree, SvgSize::ExactSize(pixels))
                    .map_err(|error| RenderError::Failed(error.into()))?;
                Ok::<_, RenderError>(Drawn {
                    picture,
                    size,
                    shown,
                    svg: svg.into(),
                    background,
                })
            })
            .fuse();
        let mut too_long = cx.background_executor().timer(TIME_LIMIT).fuse();
        cx.spawn(async move |this, cx| {
            let result = select_biased! {
                result = drawing => result.log_err().ok_or("This diagram can’t be drawn"),
                _ = too_long => Err("This diagram takes too long to draw"),
            };
            this.update(cx, |this, cx| {
                let state = match result {
                    Ok(drawn) => DiagramState::Drawn(drawn),
                    Err(reason) => DiagramState::Failed(reason.into()),
                };
                if let DiagramState::Drawn(old) = std::mem::replace(&mut this.state, state) {
                    cx.drop_image(old.picture, None);
                }
                cx.notify();
            })
            .ok();
            markdown.update(cx, |_, cx| cx.notify()).ok();
        })
    }
}

fn is_mermaid(kind: &CodeBlockKind) -> bool {
    match kind {
        CodeBlockKind::FencedLang(info) => info
            .split_whitespace()
            .next()
            .is_some_and(|language| language.eq_ignore_ascii_case("mermaid")),
        CodeBlockKind::FencedSrc(path) => std::path::Path::new(path.path.as_ref())
            .extension()
            .is_some_and(|extension| extension == "mmd" || extension == "mermaid"),
        CodeBlockKind::Fenced | CodeBlockKind::Indented => false,
    }
}

fn theme(text: &TextStyle, window: &Window, cx: &App) -> MermaidTheme {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let mut accents = cx
        .theme()
        .players()
        .0
        .iter()
        .map(|player| player.cursor)
        .cycle();
    let settings = ThemeSettings::get_global(cx);
    MermaidTheme {
        dark_mode: !cx.theme().appearance.is_light(),
        font_family: gpui::font_name_with_fallbacks(&settings.ui_font.family, "system-ui")
            .to_string(),
        font_size: text.font_size.to_pixels(window.rem_size()).into(),
        background: colors.editor_background,
        surface: colors.surface_background,
        container: colors.panel_background,
        border: colors.border,
        text: colors.text,
        warning: status.warning,
        error: status.error,
        accents: std::array::from_fn(|_| accents.next().unwrap_or(colors.text_accent)),
    }
}

/// What stands for a Mermaid block.
pub(crate) enum DiagramBlock {
    Drawn(Div),
    Code,
}

impl MarkdownElement {
    /// Draws finished ```` ```mermaid ```` blocks as diagrams. A click on one calls `open`.
    pub fn diagrams(mut self, open: OpenDiagram) -> Self {
        self.open_diagram = Some(open);
        self
    }

    pub(crate) fn diagram_block(
        &self,
        range: &Range<usize>,
        kind: &CodeBlockKind,
        metadata: &CodeBlockMetadata,
        window: &Window,
        cx: &mut App,
    ) -> DiagramBlock {
        let Some(open) = self.open_diagram.clone() else {
            return DiagramBlock::Code;
        };
        if !metadata.is_fenced_closed || !is_mermaid(kind) {
            return DiagramBlock::Code;
        }
        let theme = theme(&self.style.base_text_style, window, cx);
        let device_scale = window.scale_factor();
        let markdown = self.markdown.downgrade();
        let start = range.start;
        let (diagram, source, is_found) = self.markdown.update(cx, |this, cx| {
            let text = &this.parsed_markdown.source;
            let source = text.get(metadata.content_range.clone()).unwrap_or_default();
            let source = SharedString::from(source.trim_end().to_string());
            let diagram = this
                .diagrams
                .by_source
                .entry(source.clone())
                .or_insert_with(|| {
                    let (theme, markdown) = (theme.clone(), markdown.clone());
                    cx.new(|cx| Diagram::new(source.clone(), theme, device_scale, markdown, cx))
                })
                .clone();
            // A match of the search has to be seen, and it is in the source.
            let is_found = this
                .search_highlights
                .iter()
                .any(|found| found.start < range.end && range.start < found.end);
            (diagram, source, is_found)
        });
        let drawn_for = diagram.read(cx);
        if drawn_for.theme != theme || drawn_for.device_scale != device_scale {
            diagram.update(cx, |diagram, cx| {
                diagram.redraw(theme, device_scale, markdown, cx)
            });
        }
        let DiagramState::Drawn(drawn) = diagram.read(cx).state.clone() else {
            return DiagramBlock::Code;
        };
        if is_found
            || self
                .markdown
                .read(cx)
                .diagrams
                .showing_source
                .contains(&start)
        {
            return DiagramBlock::Code;
        }
        DiagramBlock::Drawn(self.drawn_diagram(range, source, drawn, open))
    }

    fn drawn_diagram(
        &self,
        range: &Range<usize>,
        source: SharedString,
        drawn: Drawn,
        open: OpenDiagram,
    ) -> Div {
        let start = range.start;
        let Size { width, height } = drawn.shown;
        // The picture takes the width of the column when the diagram is wider than that.
        let picture = div()
            .id(("markdown-diagram", start))
            .debug_selector(move || format!("markdown-diagram-{start}"))
            .role(gpui::Role::Button)
            .aria_label("Open Diagram")
            .tab_index(0)
            .cursor_pointer()
            .relative()
            .w(px(width))
            .max_w_full()
            .aspect_ratio(width / height)
            .child(
                div().absolute().inset_0().child(
                    img(drawn.picture.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
            )
            .on_click(move |_, window, cx| {
                let longest = drawn.size.width.max(drawn.size.height);
                let scale = (OPENED_SIDE / longest)
                    .max(1.0_f32.min(2. * OPENED_SIDE / longest))
                    .min(OPENED_SCALE);
                let Size { width, height } = drawn.size;
                let svg = on_background(&drawn.svg, width, height, scale, drawn.background);
                open(
                    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())),
                    window,
                    cx,
                );
            });
        let buttons = h_flex()
            .absolute()
            .top(px(6.))
            .right(px(6.))
            .gap(px(2.))
            .rounded(ui::GLASS_RADIUS_SMALL)
            .bg(gpui::transparent_black())
            .visible_on_hover("markdown_diagram")
            .child(render_source_toggle(start, false, self.markdown.clone()))
            .child(render_copy_code_block_button(
                range.end,
                source.to_string(),
                self.markdown.clone(),
            ));
        let mut block = div().group("markdown_diagram").relative().w_full();
        block.style().margin = self.style.code_block.margin.clone();
        block.child(picture).child(buttons)
    }

    /// The button that turns a block back into its diagram, in the row of its copy button.
    pub(crate) fn source_toggle(&self, start: usize, cx: &App) -> Option<impl IntoElement + use<>> {
        let diagrams = &self.markdown.read(cx).diagrams;
        diagrams
            .showing_source
            .contains(&start)
            .then(|| render_source_toggle(start, true, self.markdown.clone()))
    }

    /// Why the block above is not a diagram.
    pub(crate) fn diagram_note(
        &self,
        source: &str,
        start: usize,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        self.open_diagram.as_ref()?;
        let diagram = self
            .markdown
            .read(cx)
            .diagrams
            .by_source
            .get(source.trim_end())?;
        let DiagramState::Failed(reason) = &diagram.read(cx).state else {
            return None;
        };
        Some(
            div()
                .debug_selector(move || format!("markdown-diagram-note-{start}"))
                .child(
                    Label::new(reason.clone())
                        .size(LabelSize::Custom(rems(12. / 15.)))
                        .color(Color::Placeholder),
                ),
        )
    }
}

fn render_source_toggle(
    start: usize,
    showing_source: bool,
    markdown: Entity<Markdown>,
) -> impl IntoElement {
    let (icon, label) = if showing_source {
        (IconName::Image, "Show Diagram")
    } else {
        (IconName::Code, "Show Source")
    };
    let selector = format!("markdown-diagram-toggle-{start}");
    div().debug_selector(move || selector).child(
        IconButton::new(("markdown-diagram-toggle", start), icon)
            .icon_size(IconSize::Small)
            .icon_color(Color::Muted)
            .aria_label(label)
            .tooltip(Tooltip::text(label))
            .on_click(move |_, _, cx| {
                markdown.update(cx, |markdown, cx| {
                    let showing = &mut markdown.diagrams.showing_source;
                    if !showing.remove(&start) {
                        showing.insert(start);
                    }
                    cx.notify();
                });
            }),
    )
}
