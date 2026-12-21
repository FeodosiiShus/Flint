use std::ops::Range;

use gpui::{AnyElement, Bounds, Hsla, ScrollHandle, canvas, point, size};
use smallvec::SmallVec;

use crate::prelude::*;
use crate::{Tab, island_tab_metrics};

const ISLAND_END_CHILDREN_GAP: Pixels = px(4.);
const ISLAND_END_CHILDREN_LEADING_PADDING: Pixels = px(8.);
const ISLAND_END_CHILDREN_TRAILING_PADDING: Pixels = px(9.);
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
    islands: bool,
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
            islands: false,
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

    pub fn islands(mut self, islands: bool) -> Self {
        self.islands = islands;
        self
    }

    /// Lays the tab bar out inside a tool window header, which draws the strip's background and
    /// bottom line itself.
    pub fn in_header(mut self, in_header: bool) -> Self {
        self.in_header = in_header;
        self
    }

    pub fn strip_height(islands: bool, cx: &App) -> Pixels {
        if islands {
            Tab::island_strip_height(cx)
        } else {
            Tab::container_height(cx)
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

fn cut_tab_fade_layer(
    scrolled_tabs: ScrolledTabs,
    background: Hsla,
    bottom_border_width: Pixels,
) -> impl IntoElement {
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
            let height = viewport.size.height - bottom_border_width;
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let islands = self.islands;
        let in_header = self.in_header;
        let classic_borders = !islands && !in_header;
        let background = if in_header {
            cx.theme().colors().panel_background
        } else if islands {
            cx.theme().colors().editor_background
        } else {
            cx.theme().colors().tab_bar_background
        };
        let bottom_border_width = island_tab_metrics(cx).bottom_border_width;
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
                    this.h(Self::strip_height(islands, cx))
                        .bg(background)
                        .child(crate::background_image_layer(
                            crate::BackgroundImageTarget::EditorAndTools,
                            crate::BackgroundImageArea::Window,
                            background,
                            true,
                            gpui::Corners::default(),
                        ))
                }
            })
            .when(!self.start_children.is_empty(), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .gap(DynamicSpacing::Base04.rems(cx))
                        .px(DynamicSpacing::Base06.rems(cx))
                        .when(classic_borders, |this| {
                            this.border_b_1()
                                .border_r_1()
                                .border_color(cx.theme().colors().border)
                        })
                        .children(self.start_children),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .overflow_x_hidden()
                    // Tabs keep the height of a tab strip, which a header may not have.
                    .when(in_header, |this| this.flex().items_center())
                    .when(classic_borders, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .border_b_1()
                                .border_color(cx.theme().colors().border),
                        )
                    })
                    .child(
                        h_flex()
                            .id("tabs")
                            .flex_grow_1()
                            .overflow_x_scroll()
                            .when_some(self.scroll_handle, |cx, scroll_handle| {
                                cx.track_scroll(&scroll_handle)
                            })
                            .children(self.children),
                    )
                    .children(self.scrolled_tabs.into_iter().map(|scrolled_tabs| {
                        cut_tab_fade_layer(scrolled_tabs, background, bottom_border_width)
                    })),
            )
            .when(!self.end_children.is_empty(), |this| {
                this.child(
                    h_flex()
                        .flex_none()
                        .when(islands, |this| {
                            this.gap(ISLAND_END_CHILDREN_GAP)
                                .pl(ISLAND_END_CHILDREN_LEADING_PADDING)
                                .pr(ISLAND_END_CHILDREN_TRAILING_PADDING)
                        })
                        .when(classic_borders, |this| {
                            this.gap(DynamicSpacing::Base04.rems(cx))
                                .px(DynamicSpacing::Base06.rems(cx))
                                .border_color(cx.theme().colors().border)
                                .border_b_1()
                                .border_l_1()
                        })
                        .children(self.end_children),
                )
            })
            .when(islands && !in_header, |this| {
                // The line under the strip masks the content that scrolls beneath it. On a glass
                // surface an opaque line would read as a bar across the material, so the tabs and
                // the glass edge separate the strip instead.
                this.when_some(
                    (!window.on_glass_surface()).then_some(cx.theme().colors().background),
                    |this, line_color| {
                        this.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .w_full()
                                .h(bottom_border_width)
                                .bg(line_color),
                        )
                    },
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

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        v_flex()
            .gap_6()
            .children(vec![
                example_group_with_title(
                    "Basic Usage",
                    vec![
                        single_example(
                            "Empty TabBar",
                            TabBar::new("empty_tab_bar").into_any_element(),
                        ),
                        single_example(
                            "With Tabs",
                            TabBar::new("tab_bar_with_tabs")
                                .child(Tab::new("tab1"))
                                .child(Tab::new("tab2"))
                                .child(Tab::new("tab3"))
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "With Start and End Children",
                    vec![single_example(
                        "Full TabBar",
                        TabBar::new("full_tab_bar")
                            .start_child(Button::new("start_button", "Start"))
                            .child(Tab::new("tab1"))
                            .child(Tab::new("tab2"))
                            .child(Tab::new("tab3"))
                            .end_child(Button::new("end_button", "End"))
                            .into_any_element(),
                    )],
                ),
            ])
            .into_any_element()
    }
}
