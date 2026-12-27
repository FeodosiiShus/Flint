use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, ScrollHandle, Window, div,
};
use ui::{GradientFade, PILL_TAB_GAP, prelude::*};

const PROJECT_TABS_FADE_WIDTH: Pixels = px(24.);

struct ShownIf {
    shown: Box<dyn Fn() -> bool>,
    child: AnyElement,
}

impl IntoElement for ShownIf {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for ShownIf {
    type RequestLayoutState = ();
    type PrepaintState = bool;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let shown = (self.shown)();
        if shown {
            self.child.prepaint(window, cx);
        }
        shown
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        shown: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if *shown {
            self.child.paint(window, cx);
        }
    }
}

pub(crate) fn overflow_fade(scroll_handle: &ScrollHandle, cx: &App) -> AnyElement {
    let background = cx.theme().colors().background;
    let fade = GradientFade::new(background, background, background)
        .width(PROJECT_TABS_FADE_WIDTH)
        .gradient_stop(1.);
    let handle = scroll_handle.clone();
    ShownIf {
        shown: Box::new(move || handle.max_offset().x > Pixels::ZERO),
        child: fade.into_any_element(),
    }
    .into_any_element()
}

pub(crate) fn project_tabs_row(
    tab_elements: Vec<AnyElement>,
    menu: Option<AnyElement>,
    scroll_handle: &ScrollHandle,
    selector: &'static str,
    cx: &App,
) -> AnyElement {
    div()
        .relative()
        .h_full()
        .flex_shrink_1()
        .min_w_0()
        .child(
            h_flex()
                .id("project-tabs")
                .debug_selector(move || selector.into())
                .h_full()
                .w_full()
                .min_w_0()
                .gap(PILL_TAB_GAP)
                .overflow_x_scroll()
                .track_scroll(scroll_handle)
                .children(tab_elements)
                .children(menu),
        )
        .child(overflow_fade(scroll_handle, cx))
        .into_any_element()
}
