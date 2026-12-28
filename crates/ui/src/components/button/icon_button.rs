use gpui::{AnyView, DefiniteLength, Hsla, Transformation, radians};

use super::button_like::{ButtonCommon, ButtonLike, ButtonSize, ButtonStyle};
use crate::{
    ElevationIndex, Icon, IconWithIndicator, Indicator, SelectableButton, icon_button_icon_size,
    icon_button_side, prelude::*, strong_text, ui_density,
};
use crate::{IconName, IconSize, traits::transformable::Transformable as _};

/// The shape of an [`IconButton`].
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
pub enum IconButtonShape {
    Square,
    Wide,
}

#[derive(IntoElement, RegisterComponent)]
pub struct IconButton {
    base: ButtonLike,
    shape: IconButtonShape,
    icon: IconName,
    icon_size: IconSize,
    icon_color: Option<Color>,
    selected_icon: Option<IconName>,
    selected_icon_color: Option<Color>,
    selected_style: Option<ButtonStyle>,
    indicator: Option<Indicator>,
    indicator_border_color: Option<Hsla>,
    alpha: Option<f32>,
    box_side: Option<Pixels>,
    turn: Option<bool>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: IconName) -> Self {
        let mut this = Self {
            base: ButtonLike::new(id),
            shape: IconButtonShape::Wide,
            icon,
            icon_size: IconSize::default(),
            icon_color: None,
            selected_icon: None,
            selected_icon_color: None,
            selected_style: None,
            indicator: None,
            indicator_border_color: None,
            alpha: None,
            box_side: None,
            turn: None,
        };
        this.base.base = this.base.base.debug_selector(|| format!("ICON-{:?}", icon));
        this
    }

    pub fn shape(mut self, shape: IconButtonShape) -> Self {
        self.shape = shape;
        self
    }

    /// Turns the chevron from pointing right to pointing down as `open` changes. The icon must
    /// be the chevron that fits `open`.
    pub(crate) fn turning_chevron(mut self, open: bool) -> Self {
        self.turn = Some(open);
        self
    }

    /// Sets the label announced by assistive technology.
    ///
    /// Icon buttons have no visible text, so they should always set this for
    /// screen reader users. Often this matches the tooltip text.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.base = self.base.aria_label(label);
        self
    }

    /// Sets the expanded state reported to assistive technology, for buttons
    /// that control a popup (e.g. dropdown or disclosure triggers).
    pub fn aria_expanded(mut self, expanded: bool) -> Self {
        self.base = self.base.aria_expanded(expanded);
        self
    }

    /// Registers a handler for an accessibility action (e.g.
    /// [`gpui::accesskit::Action::Expand`]) dispatched by assistive technology.
    pub fn on_a11y_action(
        mut self,
        action: gpui::accesskit::Action,
        listener: impl FnMut(Option<&gpui::accesskit::ActionData>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.base = self.base.on_a11y_action(action, listener);
        self
    }

    pub fn icon_size(mut self, icon_size: IconSize) -> Self {
        self.icon_size = icon_size;
        self
    }

    pub fn box_size(mut self, side: Pixels) -> Self {
        self.box_side = Some(side);
        self
    }

    pub fn corner_radius(mut self, radius: Pixels) -> Self {
        self.base.corner_radius = Some(radius);
        self
    }

    pub fn chrome_region(mut self, region: crate::ChromeRegion) -> Self {
        self.base = self.base.chrome_region(region);
        self
    }

    pub fn active_background(mut self, background: Hsla) -> Self {
        self.base.active_background = Some(background);
        self
    }

    pub fn hover_background(mut self, background: Hsla) -> Self {
        self.base.hover_background = Some(background);
        self
    }

    pub fn icon_color(mut self, icon_color: Color) -> Self {
        self.icon_color = Some(icon_color);
        self
    }

    pub(crate) fn rest_background(mut self, background: Hsla) -> Self {
        self.base = self.base.rest_background(background);
        self
    }

    pub fn alpha(mut self, alpha: f32) -> Self {
        self.alpha = Some(alpha);
        self
    }

    pub fn selected_icon(mut self, icon: impl Into<Option<IconName>>) -> Self {
        self.selected_icon = icon.into();
        self
    }

    pub fn on_right_click(
        mut self,
        handler: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.base = self.base.on_right_click(handler);
        self
    }

    /// Sets the icon color used when the button is in a selected state.
    pub fn selected_icon_color(mut self, color: impl Into<Option<Color>>) -> Self {
        self.selected_icon_color = color.into();
        self
    }

    pub fn indicator(mut self, indicator: Indicator) -> Self {
        self.indicator = Some(indicator);
        self
    }

    pub fn indicator_border_color(mut self, color: Option<Hsla>) -> Self {
        self.indicator_border_color = color;

        self
    }

    /// Use the given callback to construct a new tooltip view when the mouse hovers over this
    /// button. The tooltip itself is also hoverable and won't disappear when the user moves the
    /// mouse into the tooltip, allowing it to contain interactive elements like links or buttons.
    pub fn hoverable_tooltip(
        mut self,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.base = self.base.hoverable_tooltip(tooltip);
        self
    }
}

impl Disableable for IconButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.base = self.base.disabled(disabled);
        self
    }
}

impl Toggleable for IconButton {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.base = self.base.toggle_state(selected);
        self
    }
}

impl SelectableButton for IconButton {
    fn selected_style(mut self, style: ButtonStyle) -> Self {
        self.selected_style = Some(style);
        self.base = self.base.selected_style(style);
        self
    }
}

impl Clickable for IconButton {
    #[inline(always)]
    fn on_click(
        mut self,
        handler: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.base = self.base.on_click(handler);
        self
    }

    fn cursor_style(mut self, cursor_style: gpui::CursorStyle) -> Self {
        self.base = self.base.cursor_style(cursor_style);
        self
    }
}

impl FixedWidth for IconButton {
    fn width(mut self, width: impl Into<DefiniteLength>) -> Self {
        self.base = self.base.width(width);
        self
    }

    fn full_width(mut self) -> Self {
        self.base = self.base.full_width();
        self
    }
}

impl ButtonCommon for IconButton {
    fn id(&self) -> &ElementId {
        self.base.id()
    }

    fn style(mut self, style: ButtonStyle) -> Self {
        self.base = self.base.style(style);
        self
    }

    fn size(mut self, size: ButtonSize) -> Self {
        self.base = self.base.size(size);
        self
    }

    #[inline(always)]
    fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.base = self.base.tooltip(tooltip);
        self
    }

    fn tab_index(mut self, tab_index: impl Into<isize>) -> Self {
        self.base = self.base.tab_index(tab_index);
        self
    }

    fn layer(mut self, elevation: ElevationIndex) -> Self {
        self.base = self.base.layer(elevation);
        self
    }

    fn track_focus(mut self, focus_handle: &gpui::FocusHandle) -> Self {
        self.base = self.base.track_focus(focus_handle);
        self
    }
}

impl VisibleOnHover for IconButton {
    fn visible_on_hover(mut self, group_name: impl Into<SharedString>) -> Self {
        self.base = self.base.visible_on_hover(group_name);
        self
    }
}

impl RenderOnce for IconButton {
    #[allow(refining_impl_trait)]
    fn render(self, window: &mut Window, cx: &mut App) -> ButtonLike {
        let is_disabled = self.base.disabled;
        let is_selected = self.base.selected;

        let icon = self
            .selected_icon
            .filter(|_| is_selected)
            .unwrap_or(self.icon);

        let style = self
            .selected_style
            .filter(|_| is_selected)
            .unwrap_or(self.base.style);
        let rest_color = self.icon_color.unwrap_or_else(|| style.text_color(cx));
        let selected_color = self
            .selected_icon_color
            .or(self
                .icon_color
                .filter(|color| !matches!(color, Color::Muted | Color::Default)))
            .unwrap_or_else(|| {
                if matches!(
                    style,
                    ButtonStyle::Ghost | ButtonStyle::Subtle | ButtonStyle::OutlinedCustom(_)
                ) {
                    Color::Custom(strong_text(cx))
                } else {
                    style.text_color(cx)
                }
            });

        let icon_color = if is_disabled {
            Color::Custom(cx.theme().colors().icon_disabled)
        } else if let Some(selected_style) = self.selected_style.filter(|_| is_selected) {
            Color::Custom(icon_foreground(selected_style.into(), cx))
        } else if is_selected {
            Color::Custom(icon_foreground(selected_color, cx))
        } else {
            Color::Custom(icon_foreground(rest_color, cx).opacity(self.alpha.unwrap_or(1.0)))
        };

        let chrome_region = self.base.chrome_region;
        let region_configured =
            chrome_region.is_some_and(|region| crate::chrome_icon_scale(region, cx).is_some());
        let size = self.base.size;
        let hugging = size == ButtonSize::None;
        let rem_size = window.rem_size();
        let icon_size = match chrome_region {
            Some(region) if region_configured => {
                crate::chrome_icon_size(region, self.icon_size, cx)
            }
            _ if hugging => self.icon_size,
            _ => icon_button_icon_size(self.icon_size, rem_size),
        };
        let chrome_side = chrome_region
            .filter(|_| self.shape == IconButtonShape::Square)
            .and_then(|region| crate::chrome_square_side(region, self.icon_size, window, cx));
        let icon_element = Icon::new(icon).size(icon_size).color(icon_color);

        let fixed_side = match self.box_side {
            Some(side) => Some(side),
            None => match self.shape {
                IconButtonShape::Square => match hugging || region_configured {
                    true => {
                        let side = self.icon_size.square(window, cx);
                        Some(chrome_side.map_or(side, |chrome| side.max(chrome)))
                    }
                    false => Some(icon_button_side(
                        size,
                        ui_density(cx),
                        icon_size.rems() * rem_size,
                    )),
                },
                IconButtonShape::Wide if hugging => None,
                IconButtonShape::Wide => Some(icon_button_side(
                    size,
                    ui_density(cx),
                    icon_size.rems() * rem_size,
                )),
            },
        };

        let mut base = self.base;
        base.fixed_side = fixed_side;
        base.child(match self.indicator {
            Some(indicator) => IconWithIndicator::new(icon_element, Some(indicator))
                .indicator_border_color(self.indicator_border_color)
                .into_any_element(),
            None => match self.turn {
                Some(open) => crate::toggle_motion(
                    "chevron-turn",
                    open,
                    icon_element,
                    move |icon, openness| {
                        // The icon drawn is the one at rest, so it starts turned a quarter back.
                        let quarters = if open { openness - 1. } else { openness };
                        icon.transform(Transformation::rotate(radians(
                            quarters * std::f32::consts::FRAC_PI_2,
                        )))
                    },
                    cx,
                ),
                None => icon_element.into_any_element(),
            },
        })
    }
}

fn icon_foreground(color: Color, cx: &App) -> Hsla {
    let colors = cx.theme().colors();
    match color {
        Color::Default => colors.icon,
        Color::Muted => colors.icon_muted,
        Color::Disabled => colors.icon_disabled,
        Color::Placeholder => colors.icon_placeholder,
        Color::Accent => colors.icon_accent,
        other => other.color(cx),
    }
}

impl Component for IconButton {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn sort_name() -> &'static str {
        "ButtonB"
    }

    fn description() -> &'static str {
        "An icon that triggers an action, in a toolbar or a row. Its tooltip says what it does."
    }

    fn preview(_window: &mut Window, cx: &mut App) -> AnyElement {
        let states = |name: &'static str, button: &dyn Fn(&'static str) -> IconButton| {
            let example = |state: &'static str| {
                single_example(state, button(state).tab_index(0isize).into_any_element())
            };
            example_group_with_title(
                name,
                vec![
                    example("Rest"),
                    example("Mouse over it").state(ExampleState::Hovered),
                    example("Pressed").state(ExampleState::Pressed),
                    example("Keyboard focus").state(ExampleState::Focused),
                    single_example("Open", button("Open").toggle_state(true).into_any_element()),
                    single_example(
                        "Can't be used",
                        button("Can't be used").disabled(true).into_any_element(),
                    ),
                ],
            )
        };
        let toolbar = |state: &'static str| {
            IconButton::new(example_id("toolbar", state), IconName::Filter).icon_color(Color::Muted)
        };
        let tab_row = |state: &'static str| {
            crate::tab_row_button(
                IconButton::new(example_id("tab-row", state), IconName::EllipsisVertical),
                cx,
            )
        };
        v_flex()
            .child(states("In a toolbar", &toolbar).description("22 px, radius 6, icon 16 px."))
            .child(
                states("At the end of a row of tabs", &tab_row)
                    .description("28 px, radius 8. Take tab_row_button."),
            )
            .child(example_group_with_title(
                "Close",
                vec![
                    single_example(
                        "Header",
                        crate::CloseButton::new("close-header", crate::CloseButtonSize::Header)
                            .into_any_element(),
                    ),
                    single_example(
                        "Mouse over it",
                        crate::CloseButton::new("close-hovered", crate::CloseButtonSize::Header)
                            .into_any_element(),
                    )
                    .state(ExampleState::Hovered),
                    single_example(
                        "In a tab or a field",
                        crate::CloseButton::new("close-inline", crate::CloseButtonSize::Inline)
                            .into_any_element(),
                    ),
                ],
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Render, TestAppContext, VisualTestContext};

    struct SizeProbe;

    impl Render for SizeProbe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            h_flex()
                .child(IconButton::new("wide", IconName::Check))
                .child(IconButton::new("square", IconName::Plus).shape(IconButtonShape::Square))
                .child(
                    IconButton::new("wide-box", IconName::Dash)
                        .shape(IconButtonShape::Wide)
                        .box_size(px(30.)),
                )
                .child(
                    IconButton::new("square-box", IconName::ChevronDown)
                        .shape(IconButtonShape::Square)
                        .box_size(px(30.)),
                )
        }
    }

    fn init_theme(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
    }

    fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> gpui::Bounds<Pixels> {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"))
    }

    #[track_caller]
    fn assert_box(cx: &mut VisualTestContext, selector: &'static str, expected: f32) {
        let bounds = bounds(cx, selector);
        for side in [bounds.size.width, bounds.size.height] {
            assert!(
                (f32::from(side) - expected).abs() < 1e-3,
                "{selector} is {bounds:?}, expected {expected} px square"
            );
        }
    }

    #[gpui::test]
    fn icon_button_chrome_size_wide_default_is_the_toolbar_box(cx: &mut TestAppContext) {
        init_theme(cx);
        let (_, cx) = cx.add_window_view(|_, _| SizeProbe);
        assert_box(cx, "ICON-Check", 22.);
        assert_box(cx, "ICON-Plus", 22.);
    }

    #[gpui::test]
    fn icon_button_chrome_size_box_size_overrides_shape(cx: &mut TestAppContext) {
        init_theme(cx);
        let (_, cx) = cx.add_window_view(|_, _| SizeProbe);
        assert_box(cx, "ICON-Dash", 30.);
        assert_box(cx, "ICON-ChevronDown", 30.);
    }

    #[test]
    fn a_selected_icon_button_keeps_its_own_icon_colour() {
        struct Probe;

        impl Render for Probe {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                h_flex().size(px(40.)).child(
                    IconButton::new("selected-amber", IconName::StarFilled)
                        .icon_color(crate::waiting_color(cx))
                        .toggle_state(true),
                )
            }
        }

        let mut cx = TestAppContext::build_with_headless_renderer(
            gpui::TestDispatcher::new(0),
            None,
            std::sync::Arc::new(gpui::NoopTextSystem::new()),
            std::sync::Arc::new(assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        init_theme(&mut cx);
        let (_, cx) = cx.add_window_view(|_, _| Probe);
        cx.run_until_parked();
        let bounds = bounds(cx, "ICON-StarFilled");
        let (image, scale, target) = cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let image = window
                .render_to_image()
                .expect("the headless renderer captures the window");
            let Color::Custom(amber) = crate::waiting_color(cx) else {
                panic!("the waiting colour is amber");
            };
            let amber = gpui::Rgba::from(amber);
            (image, window.scale_factor(), [amber.r, amber.g, amber.b])
        });
        let left = (f32::from(bounds.left()) * scale).max(0.) as u32;
        let top = (f32::from(bounds.top()) * scale).max(0.) as u32;
        let right = (f32::from(bounds.right()) * scale).ceil() as u32;
        let bottom = (f32::from(bounds.bottom()) * scale).ceil() as u32;
        let painted = (top..bottom.min(image.height())).any(|y| {
            (left..right.min(image.width())).any(|x| {
                let [red, green, blue, _] = image.get_pixel(x, y).0;
                [red, green, blue]
                    .into_iter()
                    .zip(target)
                    .all(|(channel, expected)| (f32::from(channel) / 255. - expected).abs() < 0.04)
            })
        });
        assert!(
            painted,
            "the selected icon keeps the amber of its icon colour"
        );
    }
}
