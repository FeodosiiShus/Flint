use gpui::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, Pixels, RenderOnce,
    SharedString, Window, div, prelude::*, px,
};
use theme::ActiveTheme;

const TITLE_COLUMN_WIDTH: Pixels = px(200.);
const TITLE_COLUMN_GAP: Pixels = px(32.);
const SECTION_PADDING: Pixels = px(20.);
const EXAMPLE_GAP: Pixels = px(24.);
const CAPTION_GAP: Pixels = px(8.);
const TITLE_SIZE: Pixels = px(13.);
const CAPTION_SIZE: Pixels = px(12.);
const LINE_OPACITY: f32 = 0.1;
const CAPTION_LINE_HEIGHT: Pixels = px(17.);

/// What the mouse or the keyboard does to an example while its picture is taken. The example is
/// the ordinary element: whoever takes the picture finds it by [`ExampleState::selector_prefix`]
/// and really points at it, presses it or moves the focus to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExampleState {
    Hovered,
    Pressed,
    Focused,
}

impl ExampleState {
    pub const ALL: [ExampleState; 3] = [Self::Hovered, Self::Pressed, Self::Focused];

    pub fn selector_prefix(self) -> &'static str {
        match self {
            Self::Hovered => "EXAMPLE_HOVERED-",
            Self::Pressed => "EXAMPLE_PRESSED-",
            Self::Focused => "EXAMPLE_FOCUSED-",
        }
    }
}

/// A single example of a component: the element, and under it what it shows.
#[derive(IntoElement)]
pub struct ComponentExample {
    pub variant_name: SharedString,
    pub description: Option<SharedString>,
    pub element: AnyElement,
    pub width: Option<Pixels>,
    pub state: Option<ExampleState>,
}

impl RenderOnce for ComponentExample {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let name = self.variant_name.clone();
        div()
            .flex()
            .flex_col()
            .gap(CAPTION_GAP)
            .min_w_0()
            .when_some(self.width, |this, width| this.w(width))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .when_some(self.state, |this, state| {
                        // The mouse goes to the middle of it, which has to be on the element.
                        let this = this.when(self.width.is_none(), |this| this.self_start());
                        this.debug_selector(|| format!("{}{name}", state.selector_prefix()))
                    })
                    .child(self.element),
            )
            .child(
                div()
                    .text_size(CAPTION_SIZE)
                    .line_height(CAPTION_LINE_HEIGHT)
                    .text_color(colors.text_placeholder)
                    .child(self.variant_name)
                    .children(self.description),
            )
    }
}

impl ComponentExample {
    pub fn new(variant_name: impl Into<SharedString>, element: AnyElement) -> Self {
        Self {
            variant_name: variant_name.into(),
            element,
            description: None,
            width: None,
            state: None,
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    pub fn state(mut self, state: ExampleState) -> Self {
        self.state = Some(state);
        self
    }
}

/// A group of component examples: its title in a column at the left, the examples beside it.
#[derive(IntoElement)]
pub struct ComponentExampleGroup {
    pub title: Option<SharedString>,
    pub description: Option<SharedString>,
    pub examples: Vec<ComponentExample>,
    pub vertical: bool,
}

impl RenderOnce for ComponentExampleGroup {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .flex()
            .items_start()
            .w_full()
            .gap(TITLE_COLUMN_GAP)
            .py(SECTION_PADDING)
            .border_t_1()
            .border_color(if cx.theme().appearance().is_light() {
                gpui::black().opacity(LINE_OPACITY)
            } else {
                gpui::white().opacity(LINE_OPACITY)
            })
            .child(
                div()
                    .flex_none()
                    .w(TITLE_COLUMN_WIDTH)
                    .text_size(CAPTION_SIZE)
                    .line_height(CAPTION_LINE_HEIGHT)
                    .text_color(colors.text_placeholder)
                    .children(self.title.map(|title| {
                        div()
                            .text_size(TITLE_SIZE)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.text)
                            .child(title)
                    }))
                    .children(self.description),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(EXAMPLE_GAP)
                    .map(|this| {
                        if self.vertical {
                            this.flex_col()
                        } else {
                            this.flex_wrap().items_start()
                        }
                    })
                    .children(self.examples),
            )
    }
}

impl ComponentExampleGroup {
    pub fn new(examples: Vec<ComponentExample>) -> Self {
        Self {
            title: None,
            description: None,
            examples,
            vertical: false,
        }
    }

    pub fn with_title(title: impl Into<SharedString>, examples: Vec<ComponentExample>) -> Self {
        Self {
            title: Some(title.into()),
            ..Self::new(examples)
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// One example per line, as wide as the page. For elements that fill the width they get.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
}

pub fn single_example(
    variant_name: impl Into<SharedString>,
    example: AnyElement,
) -> ComponentExample {
    ComponentExample::new(variant_name, example)
}

pub fn empty_example(variant_name: impl Into<SharedString>) -> ComponentExample {
    ComponentExample::new(variant_name, div().w_full().text_center().items_center().text_xs().opacity(0.4).child("This space is intentionally left blank. It indicates a case that should render nothing.").into_any_element())
}

pub fn example_group(examples: Vec<ComponentExample>) -> ComponentExampleGroup {
    ComponentExampleGroup::new(examples)
}

pub fn example_group_with_title(
    title: impl Into<SharedString>,
    examples: Vec<ComponentExample>,
) -> ComponentExampleGroup {
    ComponentExampleGroup::with_title(title, examples)
}

/// An element id for the example of `element` in `state`.
pub fn example_id(element: &str, state: &str) -> SharedString {
    format!("{element}-{state}").into()
}
