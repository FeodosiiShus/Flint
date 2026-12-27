use std::ops::Range;

use gpui::{AnyElement, Bounds, Hsla, ScrollHandle, canvas, point, size};
use smallvec::SmallVec;

use crate::prelude::*;
use crate::{PILL_TAB_GAP, PillTab, SIDEBAR_INSET, TAB_ROW_HEIGHT, tab_row_button};

const CUT_TAB_FADE_WIDTH: Pixels = px(24.);
const CUT_TAB_FADE_STEP: Pixels = px(1.);

struct ScrolledTabs {
    scroll_handle: ScrollHandle,
    tab_count: usize,
}

#[derive(Debug, PartialEq)]
struct CutTabFade {
    columns: Range<Pixels>,
    opaque_at_end: bool,
}

#[derive(IntoElement, RegisterComponent)]
pub struct TabBar {
    id: ElementId,
    start_children: SmallVec<[AnyElement; 2]>,
    children: SmallVec<[AnyElement; 2]>,
    end_children: SmallVec<[AnyElement; 2]>,
    scroll_handle: Option<ScrollHandle>,
    scrolled_tabs: SmallVec<[ScrolledTabs; 2]>,
    in_header: bool,
}

impl TabBar {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            start_children: SmallVec::new(),
            children: SmallVec::new(),
            end_children: SmallVec::new(),
            scroll_handle: None,
            scrolled_tabs: SmallVec::new(),
            in_header: false,
        }
    }

    pub fn track_scroll(mut self, scroll_handle: &ScrollHandle) -> Self {
        self.scroll_handle = Some(scroll_handle.clone());
        self
    }

    pub fn fade_cut_tabs(mut self, scroll_handle: &ScrollHandle, tab_count: usize) -> Self {
        self.scrolled_tabs.push(ScrolledTabs {
            scroll_handle: scroll_handle.clone(),
            tab_count,
        });
        self
    }

    /// Lays the tab bar out inside a tool window header, which draws the background itself.
    pub fn in_header(mut self, in_header: bool) -> Self {
        self.in_header = in_header;
        self
    }

    /// 40 px, unless the settings ask for another height.
    pub fn strip_height(cx: &App) -> Pixels {
        let region = crate::ChromeRegion::TabBar;
        match crate::chrome_height(region, cx) {
            Some(height) => height.max(crate::chrome_fit_height(region, ButtonSize::Default, cx)),
            None => TAB_ROW_HEIGHT,
        }
    }

    pub fn start_children_mut(&mut self) -> &mut SmallVec<[AnyElement; 2]> {
        &mut self.start_children
    }

    pub fn start_child(mut self, start_child: impl IntoElement) -> Self
    where
        Self: Sized,
    {
        self.start_children_mut()
            .push(start_child.into_element().into_any());
        self
    }

    pub fn start_children(
        mut self,
        start_children: impl IntoIterator<Item = impl IntoElement>,
    ) -> Self
    where
        Self: Sized,
    {
        self.start_children_mut().extend(
            start_children
                .into_iter()
                .map(|child| child.into_any_element()),
        );
        self
    }

    pub fn end_children_mut(&mut self) -> &mut SmallVec<[AnyElement; 2]> {
        &mut self.end_children
    }

    pub fn end_child(mut self, end_child: impl IntoElement) -> Self
    where
        Self: Sized,
    {
        self.end_children_mut()
            .push(end_child.into_element().into_any());
        self
    }

    pub fn end_children(mut self, end_children: impl IntoIterator<Item = impl IntoElement>) -> Self
    where
        Self: Sized,
    {
        self.end_children_mut().extend(
            end_children
                .into_iter()
                .map(|child| child.into_any_element()),
        );
        self
    }
}

impl ParentElement for TabBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

fn cut_tab_fades(
    viewport: Bounds<Pixels>,
    scroll_offset: Pixels,
    tab_bounds: impl IntoIterator<Item = Bounds<Pixels>>,
) -> SmallVec<[CutTabFade; 2]> {
    let mut fades = SmallVec::new();
    for bounds in tab_bounds {
        let left = bounds.left() + scroll_offset;
        let right = bounds.right() + scroll_offset;
        if left < viewport.left() && right > viewport.left() {
            let width = CUT_TAB_FADE_WIDTH
                .min(viewport.left() - left)
                .min(viewport.size.width);
            fades.push(CutTabFade {
                columns: viewport.left()..viewport.left() + width,
                opaque_at_end: false,
            });
        }
        if left < viewport.right() && right > viewport.right() {
            let width = CUT_TAB_FADE_WIDTH
                .min(right - viewport.right())
                .min(viewport.size.width);
            fades.push(CutTabFade {
                columns: viewport.right() - width..viewport.right(),
                opaque_at_end: true,
            });
        }
    }
    fades
}

fn render_cut_tab_fade(fade: &CutTabFade, background: Hsla) -> impl IntoElement {
    let width = fade.columns.end - fade.columns.start;
    let step_count = (width / CUT_TAB_FADE_STEP).ceil().max(1.) as usize;
    let opaque_at_end = fade.opaque_at_end;
    h_flex()
        .size_full()
        .children((0..step_count).map(move |step| {
            let progress = (step as f32 + 0.5) / step_count as f32;
            div()
                .relative()
                .flex_1()
                .h_full()
                .opacity(if opaque_at_end {
                    progress
                } else {
                    1. - progress
                })
                .bg(background)
                .child(crate::background_image_layer(
                    crate::BackgroundImageTarget::EditorAndTools,
                    crate::BackgroundImageArea::Window,
                    background,
                    true,
                    gpui::Corners::default(),
                ))
        }))
}

fn cut_tab_fade_layer(scrolled_tabs: ScrolledTabs, background: Hsla) -> impl IntoElement {
    canvas(
        move |_, window, cx| {
            if window.on_glass_surface() || !background.is_opaque() {
                return SmallVec::<[AnyElement; 2]>::new();
            }
            let ScrolledTabs {
                scroll_handle,
                tab_count,
            } = scrolled_tabs;
            let viewport = scroll_handle.bounds();
            let height = viewport.size.height;
            cut_tab_fades(
                viewport,
                scroll_handle.offset().x,
                (0..tab_count).filter_map(|index| scroll_handle.bounds_for_item(index)),
            )
            .into_iter()
            .map(|fade| {
                let width = fade.columns.end - fade.columns.start;
                let mut element = render_cut_tab_fade(&fade, background).into_any_element();
                element.prepaint_as_root(
                    point(fade.columns.start, viewport.top()),
                    size(width, height).into(),
                    window,
                    cx,
                );
                element
            })
            .collect()
        },
        |_, fades, window, cx| {
            for mut fade in fades {
                fade.paint(window, cx);
            }
        },
    )
    .absolute()
}

impl RenderOnce for TabBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let in_header = self.in_header;
        let background = if in_header {
            cx.theme().colors().panel_background
        } else {
            cx.theme().colors().editor_background
        };
        div()
            .id(self.id)
            .group("tab_bar")
            .flex()
            .flex_none()
            .w_full()
            .map(|this| {
                if in_header {
                    this.h_full()
                } else {
                    this.h(Self::strip_height(cx)).bg(background).child(
                        crate::background_image_layer(
                            crate::BackgroundImageTarget::EditorAndTools,
                            crate::BackgroundImageArea::Window,
                            background,
                            true,
                            gpui::Corners::default(),
                        ),
                    )
                }
            })
            .when(!self.start_children.is_empty(), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .gap(DynamicSpacing::Base04.rems(cx))
                        .px(DynamicSpacing::Base06.rems(cx))
                        .children(self.start_children),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .overflow_x_hidden()
                    .when(!in_header, |this| this.px(SIDEBAR_INSET))
                    // Tabs keep the height of a tab strip, which a header may not have.
                    .when(in_header, |this| this.flex().items_center())
                    .child(
                        h_flex()
                            .id("tabs")
                            .flex_grow_1()
                            .overflow_x_scroll()
                            .when(!in_header, |this| this.h_full())
                            .gap(PILL_TAB_GAP)
                            .when_some(self.scroll_handle, |cx, scroll_handle| {
                                cx.track_scroll(&scroll_handle)
                            })
                            .children(self.children),
                    )
                    .children(
                        self.scrolled_tabs
                            .into_iter()
                            .map(|scrolled_tabs| cut_tab_fade_layer(scrolled_tabs, background)),
                    ),
            )
            .when(!self.end_children.is_empty(), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap(PILL_TAB_GAP)
                        .pr(SIDEBAR_INSET)
                        .children(self.end_children),
                )
            })
    }
}

impl Component for TabBar {
    fn scope() -> ComponentScope {
        ComponentScope::Navigation
    }

    fn name() -> &'static str {
        "TabBar"
    }

    fn description() -> &'static str {
        "A horizontal bar containing tabs for navigation between different views \
        or sections."
    }

    fn preview(_window: &mut Window, cx: &mut App) -> AnyElement {
        let tab = |id: &'static str| PillTab::new(id).child(Label::new(id));
        let bar = |id: &'static str| {
            TabBar::new(id)
                .child(tab("button.rs").toggle_state(true))
                .child(tab("checkbox.rs"))
                .child(tab("switch.rs"))
        };
        let button = |id: &'static str, icon| tab_row_button(IconButton::new(id, icon), cx);
        let example = |name: &'static str, bar: TabBar| {
            single_example(name, bar.into_any_element()).width(px(420.))
        };
        example_group(vec![
            example("Tabs of a pane", bar("tabs")),
            example(
                "With buttons",
                bar("buttons")
                    .start_child(button("back", IconName::ArrowLeft))
                    .end_child(button("new", IconName::Plus)),
            ),
        ])
        .vertical()
        .into_any_element()
    }
}
