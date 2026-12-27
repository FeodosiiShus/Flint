use gpui::{
    AnyElement, Hsla, Interactivity, MouseButton, Rgba, Role, Stateful, linear_color_stop,
    linear_gradient,
};
use smallvec::SmallVec;

use crate::prelude::*;
use crate::{
    CloseButtonSize, GLASS_RADIUS_XSMALL, IconButton, IconButtonShape, PILL_TAB_HEIGHT,
    PILL_TAB_PADDING, PILL_TAB_RADIUS, strong_text, window_fills,
};

const SIDE_TAB_HEIGHT: Pixels = px(24.);
const TAB_CONTENT_GAP: Pixels = px(8.);
const SIDE_TAB_COUNT_GAP: Pixels = px(6.);
const TAB_FOCUS_BORDER: Pixels = px(1.);
/// How far the focus outline of a text tab stands around its text, without taking room.
const SIDE_TAB_OUTLINE_PADDING: Pixels = px(3.);
const PILL_TAB_GROUP: &str = "pill-tab";
/// How far a button in the [`TabCloseSlot`] reaches beyond the room it takes, on each side. The
/// gap to the name and the padding of the tab absorb it, at every icon scale.
const CLOSE_SLOT_OVERHANG: Pixels = px(3.);
/// Over how far the name fades out before the cross that lies on it.
const CLOSE_FADE_WIDTH: Pixels = px(12.);
/// How far past the middle of a tab the cross that lies over its name starts at the least, so
/// that a click in the middle opens the tab.
const CROSS_CLEARANCE: Pixels = px(4.);

/// A tool window of a side as a bare word: the open one in the strong text colour, the others in
/// the placeholder colour, none with a fill. Place them [`crate::SIDE_TAB_GAP`] apart.
///
/// Clicks, `Enter`, right clicks (`on_aux_click` or a [`crate::right_click_menu`] around it) and
/// tooltips come from GPUI's interactive elements.
#[derive(IntoElement)]
pub struct SideTab {
    base: Stateful<Div>,
    label: SharedString,
    selected: bool,
    count: usize,
    count_color: Color,
}

impl SideTab {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            base: focusable_tab(id.into()),
            label: label.into(),
            selected: false,
            count: 0,
            count_color: Color::Placeholder,
        }
    }

    /// The number beside the name. Zero shows none.
    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    /// [`Color::Error`] for a number of errors.
    pub fn count_color(mut self, color: Color) -> Self {
        self.count_color = color;
        self
    }
}

impl InteractiveElement for SideTab {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for SideTab {}

impl Toggleable for SideTab {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl RenderOnce for SideTab {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus_color = cx.theme().colors().border_focused;
        let color = side_tab_label_color(self.selected, cx);
        let count = (self.count > 0).then(|| {
            Label::new(self.count.to_string())
                .size(LabelSize::Small)
                .color(self.count_color)
        });

        self.base
            .flex()
            .flex_none()
            .items_center()
            .h(SIDE_TAB_HEIGHT)
            .gap(SIDE_TAB_COUNT_GAP)
            .px(SIDE_TAB_OUTLINE_PADDING)
            .mx(-(SIDE_TAB_OUTLINE_PADDING + TAB_FOCUS_BORDER))
            .border_1()
            .border_color(gpui::transparent_black())
            .rounded(GLASS_RADIUS_XSMALL)
            .cursor_pointer()
            .focus_visible(move |style| style.border_color(focus_color))
            .role(Role::Tab)
            .aria_label(self.label.clone())
            .aria_selected(self.selected)
            .child(Label::new(self.label).color(color))
            .children(count)
    }
}

fn side_tab_label_color(selected: bool, cx: &App) -> Color {
    if selected {
        Color::Custom(strong_text(cx))
    } else {
        Color::Placeholder
    }
}

/// The colour of the name on a [`PillTab`], for whoever builds what the tab shows.
pub fn pill_tab_label_color(open: bool, cx: &App) -> Color {
    if open {
        Color::Custom(strong_text(cx))
    } else {
        Color::Muted
    }
}

/// The place of a [`PillTab`] for its close button, for the unsaved dot that the button
/// replaces and for the pin of a pinned tab. A slot that shows [`Self::only_under_mouse`] takes
/// no room: it lies over the end of the name, on the fill of the tab, so that showing it moves
/// nothing.
pub struct TabCloseSlot {
    scale: f32,
    at_start: bool,
    only_under_mouse: bool,
    content: Option<AnyElement>,
}

impl TabCloseSlot {
    /// `scale` is the icon scale of the region the tab is in.
    pub fn new(scale: f32) -> Self {
        Self {
            scale,
            at_start: false,
            only_under_mouse: false,
            content: None,
        }
    }

    /// A slot whose content shows only while the mouse is over the tab.
    pub fn over_name(scale: f32) -> Self {
        Self::new(scale).only_under_mouse(true)
    }

    pub fn content(mut self, content: Option<impl IntoElement>) -> Self {
        self.content = content.map(IntoElement::into_any_element);
        self
    }

    /// Before the name instead of after it.
    pub fn at_start(mut self, at_start: bool) -> Self {
        self.at_start = at_start;
        self
    }

    /// Shows the content only while the mouse is over the tab, over the end of the name.
    pub fn only_under_mouse(mut self, only_under_mouse: bool) -> Self {
        self.only_under_mouse = only_under_mouse;
        self
    }

    fn side(&self) -> Pixels {
        CloseButtonSize::Inline.metrics().box_side * self.scale
    }

    fn into_element(self) -> Div {
        let side = self.side();
        div()
            .flex_none()
            .w(side - CLOSE_SLOT_OVERHANG * 2.)
            .h(side)
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex_none()
                    .size(side)
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(self.content),
            )
    }

    /// The least width of a tab whose cross lies over its name. It grows with the cross.
    fn min_tab_width(&self) -> Pixels {
        (PILL_TAB_PADDING - CLOSE_SLOT_OVERHANG + self.side() + CROSS_CLEARANCE) * 2.
    }

    /// The content over the end of the name, as far from the edge as in a slot with room of its
    /// own. `fill` is the opaque colour of the hovered tab.
    fn into_overlay(self, fill: Hsla) -> Option<Div> {
        let side = self.side();
        let at_start = self.at_start;
        let content = self.content?;
        let edge = PILL_TAB_PADDING - CLOSE_SLOT_OVERHANG - TAB_FOCUS_BORDER;
        let (from, to) = if at_start {
            (fill, fill.opacity(0.))
        } else {
            (fill.opacity(0.), fill)
        };
        let fade = div()
            .flex_none()
            .w(CLOSE_FADE_WIDTH)
            .h(side)
            .bg(linear_gradient(
                90.,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ));
        let button = div()
            .flex_none()
            .size(side)
            .flex()
            .items_center()
            .justify_center()
            .bg(fill)
            .child(content);
        let overlay = div()
            .absolute()
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .visible_on_hover(PILL_TAB_GROUP);
        Some(if at_start {
            overlay.left(edge).child(button).child(fade)
        } else {
            overlay.right(edge).child(fade).child(button)
        })
    }
}

/// The tab of a project or of a file: a light fill marks the open one. Place them
/// [`crate::PILL_TAB_GAP`] apart.
///
/// The end slot takes what the tab shows beside its name, such as a snake. Whatever can be closed
/// has a [`TabCloseSlot`]. The tab is an interactive element, so dragging, dropping, hover
/// listeners and tooltips work on it. It styles its own hover, so don't call `hover` on it.
#[derive(IntoElement)]
pub struct PillTab {
    base: Stateful<Div>,
    selected: bool,
    tint: Option<Hsla>,
    backdrop: Option<Hsla>,
    shrinkable: bool,
    end_slot: Option<AnyElement>,
    close_slot: Option<TabCloseSlot>,
    children: SmallVec<[AnyElement; 1]>,
}

impl PillTab {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            base: focusable_tab(id.into()),
            selected: false,
            tint: None,
            backdrop: None,
            shrinkable: false,
            end_slot: None,
            close_slot: None,
            children: SmallVec::new(),
        }
    }

    /// A colour the tab keeps also while it isn't open, such as the green of a test file.
    pub fn tint(mut self, tint: impl Into<Option<Hsla>>) -> Self {
        self.tint = tint.into();
        self
    }

    /// What is behind the row of tabs, if it isn't the background of a tab bar.
    pub fn backdrop(mut self, backdrop: Hsla) -> Self {
        self.backdrop = Some(backdrop);
        self
    }

    /// Lets the tab get narrower than its content, which then has to truncate itself.
    pub fn shrinkable(mut self) -> Self {
        self.shrinkable = true;
        self
    }

    pub fn end_slot(mut self, element: impl IntoElement) -> Self {
        self.end_slot = Some(element.into_any_element());
        self
    }

    pub fn close_slot(mut self, slot: TabCloseSlot) -> Self {
        self.close_slot = Some(slot);
        self
    }

    fn fill(selected: bool, tint: Option<Hsla>, cx: &App) -> Option<Hsla> {
        let open = selected.then(|| window_fills(cx).open);
        match (tint, open) {
            (Some(tint), Some(open)) => Some(layered(tint, open)),
            (tint, open) => open.or(tint),
        }
    }
}

/// The one colour that looks like `top` painted over `bottom`.
fn layered(bottom: Hsla, top: Hsla) -> Hsla {
    let (bottom, top) = (Rgba::from(bottom), Rgba::from(top));
    let alpha = top.a + bottom.a * (1. - top.a);
    if alpha <= 0. {
        return gpui::transparent_black();
    }
    let channel = |top_channel: f32, bottom_channel: f32| {
        (top_channel * top.a + bottom_channel * bottom.a * (1. - top.a)) / alpha
    };
    Rgba {
        r: channel(top.r, bottom.r),
        g: channel(top.g, bottom.g),
        b: channel(top.b, bottom.b),
        a: alpha,
    }
    .into()
}

impl InteractiveElement for PillTab {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl StatefulInteractiveElement for PillTab {}

impl Toggleable for PillTab {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl ParentElement for PillTab {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for PillTab {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus_color = cx.theme().colors().border_focused;
        let (slot_under_mouse, slot) = match self.close_slot {
            Some(slot) if slot.only_under_mouse => (Some(slot), None),
            slot => (None, slot),
        };
        let (leading_slot, trailing_slot) = match slot {
            Some(slot) if slot.at_start => (Some(slot.into_element()), None),
            slot => (None, slot.map(TabCloseSlot::into_element)),
        };
        let rest = Self::fill(self.selected, self.tint, cx);
        let hovered = if self.selected {
            rest
        } else {
            let hover = window_fills(cx).hover;
            Some(self.tint.map_or(hover, |tint| layered(tint, hover)))
        };
        let backdrop = self
            .backdrop
            .unwrap_or(cx.theme().colors().tab_bar_background);
        let under_cross = hovered.map_or(backdrop, |fill| layered(backdrop, fill));
        let min_width = slot_under_mouse.as_ref().map(TabCloseSlot::min_tab_width);
        let overlay = slot_under_mouse.and_then(|slot| slot.into_overlay(under_cross));

        self.base
            .group(PILL_TAB_GROUP)
            .flex()
            .map(|this| match self.shrinkable {
                true => this
                    .flex_grow_1()
                    .flex_shrink_1()
                    .min_w_0()
                    .justify_center(),
                false => this.flex_none(),
            })
            .when_some(min_width, |this, width| this.min_w(width).justify_center())
            .items_center()
            .h(PILL_TAB_HEIGHT)
            .px(PILL_TAB_PADDING - TAB_FOCUS_BORDER)
            .gap(TAB_CONTENT_GAP)
            .border_1()
            .border_color(gpui::transparent_black())
            .rounded(PILL_TAB_RADIUS)
            .cursor_pointer()
            .fade_hover_within(std::time::Duration::ZERO)
            .when_some(rest, |this, fill| this.bg(fill))
            .hover(move |style| match hovered {
                Some(fill) => style.bg(fill),
                None => style,
            })
            .focus_visible(move |style| style.border_color(focus_color))
            .role(Role::Tab)
            .aria_selected(self.selected)
            .children(leading_slot)
            .children(self.children)
            .children(self.end_slot)
            .children(trailing_slot)
            .children(overlay)
    }
}

/// A square button at the end of a row of file tabs: 28 px with a muted icon, the light fill
/// while it is toggled on.
pub fn tab_row_button(button: IconButton, cx: &App) -> IconButton {
    let fills = window_fills(cx);
    button
        .shape(IconButtonShape::Square)
        .size(ButtonSize::None)
        .box_size(PILL_TAB_HEIGHT)
        .corner_radius(PILL_TAB_RADIUS)
        .icon_color(Color::Muted)
        .selected_icon_color(Color::Default)
        .hover_background(fills.hover)
        .active_background(fills.open)
}

/// A tab the keyboard can reach. A click on it leaves the focus where it was.
fn focusable_tab(id: ElementId) -> Stateful<Div> {
    div()
        .id(id)
        .tab_index(0)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PILL_TAB_GAP, SIDE_TAB_GAP};
    use gpui::{
        AppContext as _, Context, FocusHandle, Modifiers, MouseDownEvent, MouseUpEvent, Render,
        TestAppContext, VisualTestContext, point,
    };
    use std::time::Duration;

    struct TooltipProbe;

    impl Render for TooltipProbe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().debug_selector(|| "TAB_TOOLTIP".into()).size(px(20.))
        }
    }

    struct TabsProbe {
        open: usize,
        right_clicks: usize,
        closed: usize,
        focus_handle: FocusHandle,
    }

    impl Render for TabsProbe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let side_tabs = ["Project", "Changes"]
                .into_iter()
                .enumerate()
                .map(|(index, name)| {
                    SideTab::new(name, name)
                        .debug_selector(move || format!("SIDE_TAB-{index}"))
                        .toggle_state(self.open == index)
                        .count(index * 5)
                        .tooltip(|_, cx| cx.new(|_| TooltipProbe).into())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open = index;
                            cx.notify();
                        }))
                        .on_aux_click(cx.listener(|this, _, _, _| this.right_clicks += 1))
                });
            let pill_tabs = ["web-app", "web-app-fix-login"]
                .into_iter()
                .enumerate()
                .map(|(index, name)| {
                    PillTab::new(name)
                        .debug_selector(move || format!("PILL_TAB-{index}"))
                        .toggle_state(self.open == index)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open = index;
                            cx.notify();
                        }))
                        .when(index == 1, |tab| {
                            tab.close_slot(
                                TabCloseSlot::new(1.).only_under_mouse(true).content(Some(
                                    div()
                                        .id(("close", index))
                                        .debug_selector(move || format!("PILL_TAB_CLOSE-{index}"))
                                        .size(px(16.))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.closed += 1;
                                        })),
                                )),
                            )
                        })
                        .child(
                            div()
                                .debug_selector(move || format!("PILL_TAB_NAME-{index}"))
                                .child(Label::new(name)),
                        )
                });
            div()
                .track_focus(&self.focus_handle)
                .p_4()
                .flex()
                .flex_col()
                .items_start()
                .gap_4()
                .child(div().flex().gap(SIDE_TAB_GAP).children(side_tabs))
                .child(div().flex().gap(PILL_TAB_GAP).children(pill_tabs))
        }
    }

    fn open_probe(cx: &mut TestAppContext) -> (gpui::Entity<TabsProbe>, &mut VisualTestContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        let (probe, cx) = cx.add_window_view(|_, cx| TabsProbe {
            open: 0,
            right_clicks: 0,
            closed: 0,
            focus_handle: cx.focus_handle(),
        });
        cx.update(|window, cx| {
            let focus_handle = probe.read(cx).focus_handle.clone();
            window.focus(&focus_handle, cx);
        });
        cx.run_until_parked();
        (probe, cx)
    }

    fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> gpui::Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
    }

    fn fills_of(cx: &mut VisualTestContext, selector: &'static str) -> usize {
        let tab = bounds(cx, selector);
        let open = cx.update(|_, cx| window_fills(cx).open);
        let (scale_factor, quads) =
            cx.update(|window, _| (window.scale_factor(), window.painted_quads()));
        let tab = tab.scale(scale_factor);
        quads
            .iter()
            .filter(|quad| quad.bounds == tab && quad.background == open.into())
            .count()
    }

    #[gpui::test]
    fn pill_tabs_have_the_size_of_the_design_and_fill_only_the_open_one(cx: &mut TestAppContext) {
        let (_, cx) = open_probe(cx);

        let first = bounds(cx, "PILL_TAB-0");
        let second = bounds(cx, "PILL_TAB-1");
        let name = bounds(cx, "PILL_TAB_NAME-0");
        assert_eq!(first.size.height, px(28.));
        assert_eq!(name.left() - first.left(), px(10.));
        assert_eq!(first.right() - name.right(), px(10.));
        assert_eq!(second.left() - first.right(), px(2.));
        // A cross that shows only under the mouse takes no room.
        let second_name = bounds(cx, "PILL_TAB_NAME-1");
        assert_eq!(second.right() - second_name.right(), px(10.));
        assert_eq!(fills_of(cx, "PILL_TAB-0"), 1);
        assert_eq!(fills_of(cx, "PILL_TAB-1"), 0);

        cx.simulate_click(second.center(), Modifiers::none());
        cx.simulate_mouse_move(point(px(0.), px(0.)), None, Modifiers::none());
        cx.run_until_parked();

        assert_eq!(fills_of(cx, "PILL_TAB-0"), 0);
        assert_eq!(fills_of(cx, "PILL_TAB-1"), 1);
    }

    #[gpui::test]
    fn the_cross_lies_on_the_name_and_works_under_the_mouse(cx: &mut TestAppContext) {
        let (probe, cx) = open_probe(cx);
        let first = bounds(cx, "PILL_TAB-0");
        let second = bounds(cx, "PILL_TAB-1");
        let name = bounds(cx, "PILL_TAB_NAME-1");
        assert_eq!(
            second.right() - name.right(),
            PILL_TAB_PADDING,
            "the tab keeps no room for its cross"
        );

        cx.simulate_mouse_move(second.center(), None, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(bounds(cx, "PILL_TAB-0"), first);
        assert_eq!(bounds(cx, "PILL_TAB-1"), second);

        let close = bounds(cx, "PILL_TAB_CLOSE-1");
        assert_eq!(second.right() - close.right(), px(7.));
        cx.simulate_click(close.center(), Modifiers::none());
        assert_eq!(probe.read_with(cx, |probe, _| probe.closed), 1);
        assert_eq!(probe.read_with(cx, |probe, _| probe.open), 0);
    }

    struct ShortTab {
        at_start: bool,
    }

    impl Render for ShortTab {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let side = CloseButtonSize::Inline.metrics().box_side * 2.;
            let cross = div().debug_selector(|| "SHORT_TAB_CLOSE".into()).size(side);
            div().flex().child(
                PillTab::new("short")
                    .debug_selector(|| "SHORT_TAB".into())
                    .close_slot(
                        TabCloseSlot::over_name(2.)
                            .at_start(self.at_start)
                            .content(Some(cross)),
                    )
                    .child(Label::new("a")),
            )
        }
    }

    #[gpui::test]
    fn a_larger_cross_stays_clear_of_the_middle_of_a_short_tab(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
        for at_start in [false, true] {
            let (_, cx) = cx.add_window_view(|_, _| ShortTab { at_start });
            cx.run_until_parked();
            let tab = bounds(cx, "SHORT_TAB");
            cx.simulate_mouse_move(tab.center(), None, Modifiers::none());
            cx.run_until_parked();

            let close = bounds(cx, "SHORT_TAB_CLOSE");
            assert!(
                close.right() < tab.center().x || close.left() > tab.center().x,
                "{close:?} in {tab:?}, at the start: {at_start}"
            );
        }
    }

    #[gpui::test]
    fn side_tabs_stand_14_px_apart_without_a_fill(cx: &mut TestAppContext) {
        let (_, cx) = open_probe(cx);

        let first = bounds(cx, "SIDE_TAB-0");
        let second = bounds(cx, "SIDE_TAB-1");
        // Each outline reaches 4 px beyond its text on both sides.
        assert_eq!(second.left() - first.right(), px(14. - 8.));
        assert_eq!(fills_of(cx, "SIDE_TAB-0"), 0);
    }

    #[gpui::test]
    fn the_open_side_tab_has_a_stronger_colour_than_the_text(cx: &mut TestAppContext) {
        let (_, cx) = open_probe(cx);

        cx.update(|_, cx| {
            let text = cx.theme().colors().text;
            let Color::Custom(open) = side_tab_label_color(true, cx) else {
                panic!("themes name no colour stronger than the text");
            };
            if cx.theme().appearance().is_light() {
                assert!(open.l < text.l);
            } else {
                assert!(open.l > text.l);
            }
            assert_eq!(side_tab_label_color(false, cx), Color::Placeholder);
        });
    }

    #[gpui::test]
    fn the_name_on_an_open_pill_tab_is_stronger_than_on_the_others(cx: &mut TestAppContext) {
        let (_, cx) = open_probe(cx);

        cx.update(|_, cx| {
            assert_eq!(
                pill_tab_label_color(true, cx),
                Color::Custom(strong_text(cx))
            );
            assert_eq!(pill_tab_label_color(false, cx), Color::Muted);
        });
    }

    #[gpui::test]
    fn a_click_opens_a_tab_and_leaves_the_focus(cx: &mut TestAppContext) {
        let (probe, cx) = open_probe(cx);

        let changes = bounds(cx, "SIDE_TAB-1").center();
        cx.simulate_click(changes, Modifiers::none());

        assert_eq!(probe.read_with(cx, |probe, _| probe.open), 1);
        cx.update(|window, cx| {
            assert!(probe.read(cx).focus_handle.is_focused(window));
        });
    }

    #[gpui::test]
    fn the_keyboard_reaches_and_opens_a_tab(cx: &mut TestAppContext) {
        let (probe, cx) = open_probe(cx);

        cx.update(|window, cx| {
            window.focus_next(cx);
            window.focus_next(cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        let keystroke = gpui::Keystroke::parse("enter").expect("enter is a key");
        cx.simulate_event(gpui::KeyUpEvent { keystroke });

        assert_eq!(probe.read_with(cx, |probe, _| probe.open), 1);
    }

    #[gpui::test]
    fn a_tab_takes_a_right_click_and_shows_a_tooltip(cx: &mut TestAppContext) {
        let (probe, cx) = open_probe(cx);
        let position = bounds(cx, "SIDE_TAB-1").center();

        cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Right,
            click_count: 1,
            ..Default::default()
        });
        cx.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Right,
            click_count: 1,
            ..Default::default()
        });
        assert_eq!(probe.read_with(cx, |probe, _| probe.right_clicks), 1);
        assert_eq!(probe.read_with(cx, |probe, _| probe.open), 0);

        cx.simulate_mouse_move(point(px(0.), px(0.)), None, Modifiers::none());
        assert!(cx.debug_bounds("TAB_TOOLTIP").is_none());
        cx.simulate_mouse_move(position, None, Modifiers::none());
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        assert!(cx.debug_bounds("TAB_TOOLTIP").is_some());
    }
}
