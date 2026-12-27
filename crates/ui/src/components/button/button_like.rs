use documented::Documented;
use gpui::{
    AnyElement, AnyView, ClickEvent, CursorStyle, DefiniteLength, FocusHandle, Hsla, MouseButton,
    MouseClickEvent, MouseDownEvent, MouseUpEvent, Rems, Role, Toggled, relative,
    transparent_black,
};
use smallvec::SmallVec;

use crate::{
    ButtonMetrics, DynamicSpacing, ElevationIndex, HOVER_FILL_OPACITY, OPEN_FILL_OPACITY,
    PRESSED_FILL_OPACITY, danger_color, keyboard_focus_ring, light_fill, prelude::*, raised_fill,
    strong_text, ui_density,
};

const TINT_FILL_OPACITY: f32 = 0.14;
const TINT_HOVER_OPACITY: f32 = 0.2;
const TINT_PRESSED_OPACITY: f32 = 0.27;
const PRIMARY_HOVER_LIGHT: f32 = 0.12;
const PRIMARY_PRESSED_SHADE: f32 = 0.16;
const PRIMARY_FOCUS_LIGHT: f32 = 0.7;
const PRIMARY_FOCUS_SHADE: f32 = 0.5;
pub(crate) const STRONG_PRESSED_FILL_OPACITY: f32 = 0.19;
pub(crate) const DISABLED_FILL_OPACITY: f32 = 0.06;

/// A trait for buttons that can be Selected. Enables setting the [`ButtonStyle`] of a button when it is selected.
pub trait SelectableButton: Toggleable {
    fn selected_style(self, style: ButtonStyle) -> Self;
}

/// A common set of traits all buttons must implement.
pub trait ButtonCommon: Clickable + Disableable {
    /// A unique element ID to identify the button.
    fn id(&self) -> &ElementId;

    /// The visual style of the button.
    ///
    /// Most commonly will be [`ButtonStyle::Subtle`], or [`ButtonStyle::Filled`]
    /// for an emphasized button.
    fn style(self, style: ButtonStyle) -> Self;

    /// The size of the button.
    ///
    /// Most buttons will use the default size.
    ///
    /// [`ButtonSize`] can also be used to help build non-button elements
    /// that are consistently sized with buttons.
    fn size(self, size: ButtonSize) -> Self;

    /// The tooltip that shows when a user hovers over the button.
    ///
    /// Nearly all interactable elements should have a tooltip. Some example
    /// exceptions might a scroll bar, or a slider.
    fn tooltip(self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self;

    fn tab_index(self, tab_index: impl Into<isize>) -> Self;

    fn layer(self, elevation: ElevationIndex) -> Self;

    fn track_focus(self, focus_handle: &FocusHandle) -> Self;
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy, Default)]
pub enum IconPosition {
    #[default]
    Start,
    End,
}

#[derive(Default, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
pub enum KeybindingPosition {
    Start,
    #[default]
    End,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy, Default)]
pub enum TintColor {
    #[default]
    Accent,
    Error,
    Warning,
    Success,
}

impl From<TintColor> for Color {
    fn from(tint: TintColor) -> Self {
        match tint {
            TintColor::Accent => Color::Accent,
            TintColor::Error => Color::Error,
            TintColor::Warning => Color::Warning,
            TintColor::Success => Color::Success,
        }
    }
}

// Used to go from ButtonStyle -> Color through tint colors.
impl From<ButtonStyle> for Color {
    fn from(style: ButtonStyle) -> Self {
        match style {
            ButtonStyle::Tinted(tint) => tint.into(),
            _ => Color::Default,
        }
    }
}

/// What a button means, which decides how it looks. The four meanings are [`Self::Primary`],
/// [`Self::Secondary`], [`Self::Danger`] and [`Self::Ghost`]. The other names are older and look
/// like one of them; `design/refactoring.md` says when they go.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy, Default)]
pub enum ButtonStyle {
    /// The main action of a dialog or a card. One per surface.
    Primary,
    /// The other actions beside it.
    Secondary,
    /// Deletes or discards something for good.
    Danger,
    /// Everything else: no fill until the mouse is over it.
    Ghost,

    /// Looks like [`Self::Secondary`].
    Filled,
    /// A fill in a colour that says something: [`TintColor::Error`] looks like [`Self::Danger`],
    /// [`TintColor::Accent`] marks what is chosen.
    Tinted(TintColor),
    /// Looks like [`Self::Secondary`].
    Outlined,
    /// Looks like [`Self::Secondary`].
    OutlinedGhost,
    /// Looks like [`Self::Ghost`] with an outline.
    OutlinedCustom(Hsla),
    /// Looks like [`Self::Ghost`].
    #[default]
    Subtle,
    Field,
    /// Text or an icon that never gets a fill.
    Transparent,
}

/// Rounding for a button that may have straight edges.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
pub(crate) struct ButtonLikeRounding {
    /// Top-left corner rounding
    pub top_left: bool,
    /// Top-right corner rounding
    pub top_right: bool,
    /// Bottom-right corner rounding
    pub bottom_right: bool,
    /// Bottom-left corner rounding
    pub bottom_left: bool,
}

impl ButtonLikeRounding {
    pub const ALL: Self = Self {
        top_left: true,
        top_right: true,
        bottom_right: true,
        bottom_left: true,
    };
    pub const LEFT: Self = Self {
        top_left: true,
        top_right: false,
        bottom_right: false,
        bottom_left: true,
    };
    pub const RIGHT: Self = Self {
        top_left: false,
        top_right: true,
        bottom_right: true,
        bottom_left: false,
    };
}

/// The fills of a button in its states, and the colour of its text where the style has one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ButtonFills {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub text: Option<Hsla>,
}

impl ButtonFills {
    fn tinted(color: Hsla, text: Option<Hsla>) -> Self {
        Self {
            rest: color.opacity(TINT_FILL_OPACITY),
            hover: color.opacity(TINT_HOVER_OPACITY),
            pressed: color.opacity(TINT_PRESSED_OPACITY),
            text,
        }
    }
}

impl ButtonStyle {
    pub(crate) fn fills(self, cx: &App) -> ButtonFills {
        match self {
            ButtonStyle::Primary => {
                let accent = cx.theme().colors().text_accent;
                ButtonFills {
                    rest: accent,
                    hover: accent.blend(gpui::white().opacity(PRIMARY_HOVER_LIGHT)),
                    pressed: accent.blend(gpui::black().opacity(PRIMARY_PRESSED_SHADE)),
                    text: Some(gpui::white()),
                }
            }
            ButtonStyle::Secondary
            | ButtonStyle::Filled
            | ButtonStyle::Outlined
            | ButtonStyle::OutlinedGhost => ButtonFills {
                rest: light_fill(OPEN_FILL_OPACITY, cx),
                hover: light_fill(PRESSED_FILL_OPACITY, cx),
                pressed: light_fill(STRONG_PRESSED_FILL_OPACITY, cx),
                text: Some(strong_text(cx)),
            },
            ButtonStyle::Danger | ButtonStyle::Tinted(TintColor::Error) => {
                let danger = danger_color(cx);
                ButtonFills::tinted(danger, Some(danger))
            }
            ButtonStyle::Tinted(tint) => ButtonFills::tinted(Color::from(tint).color(cx), None),
            ButtonStyle::Field => ButtonFills {
                rest: raised_fill(cx),
                hover: light_fill(OPEN_FILL_OPACITY, cx),
                pressed: light_fill(PRESSED_FILL_OPACITY, cx),
                text: None,
            },
            ButtonStyle::Ghost | ButtonStyle::Subtle | ButtonStyle::OutlinedCustom(_) => {
                ButtonFills {
                    rest: transparent_black(),
                    hover: light_fill(HOVER_FILL_OPACITY, cx),
                    pressed: light_fill(PRESSED_FILL_OPACITY, cx),
                    text: Some(cx.theme().colors().text_muted),
                }
            }
            ButtonStyle::Transparent => ButtonFills {
                rest: transparent_black(),
                hover: transparent_black(),
                pressed: transparent_black(),
                text: None,
            },
        }
    }

    /// The colour of the text on the button, unless its caller chooses one.
    pub(crate) fn text_color(self, cx: &App) -> Color {
        self.fills(cx).text.map_or(Color::Default, Color::Custom)
    }

    /// The colour of the text while the mouse is over the button, when it differs from rest.
    pub(crate) fn hover_text_color(self, cx: &App) -> Option<Hsla> {
        match self {
            ButtonStyle::Ghost | ButtonStyle::Subtle => Some(strong_text(cx)),
            _ => None,
        }
    }

    /// Whether the button has a fill at rest, which shows that it can't be used.
    fn has_rest_fill(self) -> bool {
        match self {
            ButtonStyle::Primary
            | ButtonStyle::Secondary
            | ButtonStyle::Danger
            | ButtonStyle::Filled
            | ButtonStyle::Tinted(_)
            | ButtonStyle::Field
            | ButtonStyle::Outlined
            | ButtonStyle::OutlinedGhost => true,
            ButtonStyle::Ghost
            | ButtonStyle::OutlinedCustom(_)
            | ButtonStyle::Subtle
            | ButtonStyle::Transparent => false,
        }
    }
}

/// The height of a button.
///
/// Can also be used to size non-button elements to align with [`Button`]s.
#[derive(Default, PartialEq, Clone, Copy)]
pub enum ButtonSize {
    Large,
    Medium,
    #[default]
    Default,
    Compact,
    None,
}

impl ButtonSize {
    pub fn rems(self) -> Rems {
        match self {
            ButtonSize::Large => rems_from_px(32_f32),
            ButtonSize::Medium => rems_from_px(28_f32),
            ButtonSize::Default => rems_from_px(22_f32),
            ButtonSize::Compact => rems_from_px(18_f32),
            ButtonSize::None => rems_from_px(16_f32),
        }
    }
}

/// The colour of a button's text in its states.
#[derive(Clone, Copy)]
pub(super) struct ButtonTextColors {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub focus: Hsla,
}

/// A button-like element that can be used to create a custom button when
/// prebuilt buttons are not sufficient. Use this sparingly, as it is
/// unconstrained and may make the UI feel less consistent.
///
/// This is also used to build the prebuilt buttons.
#[derive(IntoElement, Documented, RegisterComponent)]
pub struct ButtonLike {
    pub(super) base: Div,
    id: ElementId,
    pub(super) style: ButtonStyle,
    pub(super) disabled: bool,
    pub(super) selected: bool,
    pub(super) selected_style: Option<ButtonStyle>,
    pub(super) hover_background: Option<Hsla>,
    pub(super) active_background: Option<Hsla>,
    pub(super) rest_background: Option<Hsla>,
    pub(super) width: Option<DefiniteLength>,
    pub(super) height: Option<DefiniteLength>,
    tab_index: Option<isize>,
    pub(super) size: ButtonSize,
    pub(super) chrome_region: Option<crate::ChromeRegion>,
    pub(super) corner_radius: Option<Pixels>,
    pub(super) fixed_side: Option<Pixels>,
    fades_selection: bool,
    shrinkable: bool,
    pub(super) padding_override: Option<(Pixels, Pixels)>,
    rounding: Option<ButtonLikeRounding>,
    pub(super) aria_label: Option<SharedString>,
    aria_description: Option<SharedString>,
    pub(super) aria_value: Option<SharedString>,
    pub(super) aria_keyshortcuts: Option<SharedString>,
    pub(super) aria_role: Option<Role>,
    aria_expanded: Option<bool>,
    toggled: Option<bool>,
    pub(super) text_colors: Option<ButtonTextColors>,
    tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView>>,
    hoverable_tooltip: Option<Box<dyn Fn(&mut Window, &mut App) -> AnyView>>,
    cursor_style: CursorStyle,
    on_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    on_right_click: Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>,
    a11y_actions: Vec<(
        gpui::accesskit::Action,
        Box<dyn FnMut(Option<&gpui::accesskit::ActionData>, &mut Window, &mut App) + 'static>,
    )>,
    children: SmallVec<[AnyElement; 2]>,
    focus_handle: Option<FocusHandle>,
}

impl ButtonLike {
    /// Fades the background as the button is selected. Only for buttons whose frames do not
    /// redraw an editor, a terminal or a conversation.
    pub(crate) fn fades_selection(mut self) -> Self {
        self.fades_selection = true;
        self
    }

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            base: div(),
            id: id.into(),
            style: ButtonStyle::default(),
            disabled: false,
            selected: false,
            selected_style: None,
            hover_background: None,
            active_background: None,
            rest_background: None,
            width: None,
            height: None,
            size: ButtonSize::Default,
            chrome_region: None,
            corner_radius: None,
            fixed_side: None,
            fades_selection: false,
            shrinkable: false,
            padding_override: None,
            rounding: Some(ButtonLikeRounding::ALL),
            aria_label: None,
            aria_description: None,
            aria_value: None,
            aria_keyshortcuts: None,
            aria_role: None,
            aria_expanded: None,
            toggled: None,
            text_colors: None,
            tooltip: None,
            hoverable_tooltip: None,
            children: SmallVec::new(),
            cursor_style: CursorStyle::PointingHand,
            on_click: None,
            on_right_click: None,
            a11y_actions: Vec::new(),
            tab_index: None,
            focus_handle: None,
        }
    }

    pub fn new_rounded_left(id: impl Into<ElementId>) -> Self {
        Self::new(id).rounding(ButtonLikeRounding::LEFT)
    }

    pub fn new_rounded_right(id: impl Into<ElementId>) -> Self {
        Self::new(id).rounding(ButtonLikeRounding::RIGHT)
    }

    pub fn new_rounded_all(id: impl Into<ElementId>) -> Self {
        Self::new(id).rounding(ButtonLikeRounding::ALL)
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.base = self.base.opacity(opacity);
        self
    }

    pub fn height(mut self, height: DefiniteLength) -> Self {
        self.height = Some(height);
        self
    }

    /// Makes the button as large as its content, for content that is the whole button, such as a
    /// picture: no padding and no height of its own.
    pub fn hug_content(self) -> Self {
        self.height(relative(1.)).horizontal_padding(px(0.), px(0.))
    }

    pub fn chrome_region(mut self, region: crate::ChromeRegion) -> Self {
        self.chrome_region = Some(region);
        self
    }

    pub(crate) fn rounding(mut self, rounding: impl Into<Option<ButtonLikeRounding>>) -> Self {
        self.rounding = rounding.into();
        self
    }

    pub fn horizontal_padding(mut self, left: Pixels, right: Pixels) -> Self {
        self.padding_override = Some((left, right));
        self
    }

    /// Lets the button get narrower than its content, which then has to truncate itself.
    pub fn shrinkable(mut self) -> Self {
        self.shrinkable = true;
        self
    }

    pub(crate) fn hover_background(mut self, background: Hsla) -> Self {
        self.hover_background = Some(background);
        self
    }

    pub(crate) fn open_background(mut self, background: Hsla) -> Self {
        self.active_background = Some(background);
        self
    }

    pub(super) fn text_colors(mut self, colors: ButtonTextColors) -> Self {
        self.text_colors = Some(colors);
        self
    }

    pub(super) fn rest_background(mut self, background: Hsla) -> Self {
        self.rest_background = Some(background);
        self
    }

    pub(crate) fn corner_radius(mut self, radius: Pixels) -> Self {
        self.corner_radius = Some(radius);
        self
    }

    pub fn on_right_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_right_click = Some(Box::new(handler));
        self
    }

    pub fn hoverable_tooltip(
        mut self,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.hoverable_tooltip = Some(Box::new(tooltip));
        self
    }

    /// Sets the label announced by assistive technology for this button.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Sets the keyboard shortcut announced by assistive technology for this
    /// button. Use a human-friendly display string (the accelerator shown to
    /// sighted users), e.g. `"Ctrl-S"` - see
    /// [`KeyBinding::keyboard_shortcut_text`](crate::KeyBinding::keyboard_shortcut_text).
    /// [`Button`](crate::Button) sets this automatically from its displayed
    /// keybinding.
    pub fn aria_keyshortcuts(mut self, keyshortcuts: impl Into<SharedString>) -> Self {
        self.aria_keyshortcuts = Some(keyshortcuts.into());
        self
    }

    /// Sets the supplementary description announced by assistive technology
    /// after the button's name, role, and value.
    pub fn aria_description(mut self, description: impl Into<SharedString>) -> Self {
        self.aria_description = Some(description.into());
        self
    }

    /// Sets the current value reported to assistive technology. Use this when
    /// the button represents a control with a value, such as a combobox
    /// trigger whose value is the current selection.
    pub fn aria_value(mut self, value: impl Into<SharedString>) -> Self {
        self.aria_value = Some(value.into());
        self
    }

    /// Overrides the role reported to assistive technology.
    /// Defaults to [`Role::Button`].
    pub fn aria_role(mut self, role: Role) -> Self {
        self.aria_role = Some(role);
        self
    }

    /// Sets the expanded state reported to assistive technology, for buttons
    /// that control a popup (e.g. dropdown or disclosure triggers).
    pub fn aria_expanded(mut self, expanded: bool) -> Self {
        self.aria_expanded = Some(expanded);
        self
    }

    /// Registers a handler for an accessibility action (e.g.
    /// [`accesskit::Action::Expand`]) dispatched by assistive technology to
    /// this button. Also advertises the action to assistive technology.
    pub fn on_a11y_action(
        mut self,
        action: gpui::accesskit::Action,
        listener: impl FnMut(Option<&gpui::accesskit::ActionData>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.a11y_actions.push((action, Box::new(listener)));
        self
    }
}

impl Disableable for ButtonLike {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Toggleable for ButtonLike {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self.toggled = Some(selected);
        if self.aria_expanded.is_some() {
            self.aria_expanded = Some(selected);
        }
        self
    }
}

impl SelectableButton for ButtonLike {
    fn selected_style(mut self, style: ButtonStyle) -> Self {
        self.selected_style = Some(style);
        self
    }
}

impl Clickable for ButtonLike {
    #[inline(always)]
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    fn cursor_style(mut self, cursor_style: CursorStyle) -> Self {
        self.cursor_style = cursor_style;
        self
    }
}

impl FixedWidth for ButtonLike {
    fn width(mut self, width: impl Into<DefiniteLength>) -> Self {
        self.width = Some(width.into());
        self
    }

    fn full_width(mut self) -> Self {
        self.width = Some(relative(1.));
        self
    }
}

impl ButtonCommon for ButtonLike {
    fn id(&self) -> &ElementId {
        &self.id
    }

    fn style(mut self, style: ButtonStyle) -> Self {
        self.style = style;
        self
    }

    fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    #[inline(always)]
    fn tooltip(mut self, tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }

    fn tab_index(mut self, tab_index: impl Into<isize>) -> Self {
        self.tab_index = Some(tab_index.into());
        self
    }

    fn layer(self, _elevation: ElevationIndex) -> Self {
        self
    }

    fn track_focus(mut self, focus_handle: &gpui::FocusHandle) -> Self {
        self.focus_handle = Some(focus_handle.clone());
        self
    }
}

impl VisibleOnHover for ButtonLike {
    fn visible_on_hover(mut self, group_name: impl Into<SharedString>) -> Self {
        self.base = self.base.visible_on_hover(group_name);
        self
    }
}

impl ParentElement for ButtonLike {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

pub(crate) fn focus_ring_color(style: ButtonStyle, cx: &App) -> Hsla {
    match style {
        // Blue on blue would not show.
        ButtonStyle::Primary if cx.theme().appearance().is_light() => {
            gpui::black().opacity(PRIMARY_FOCUS_SHADE)
        }
        ButtonStyle::Primary => gpui::white().opacity(PRIMARY_FOCUS_LIGHT),
        _ => cx.theme().colors().border_focused,
    }
}

fn with_right_click<E: InteractiveElement>(
    this: E,
    on_right_click: Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
) -> E {
    this.on_mouse_down(MouseButton::Right, |_event, window, cx| {
        window.prevent_default();
        cx.stop_propagation();
    })
    .on_mouse_up(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        let click_event = ClickEvent::Mouse(MouseClickEvent {
            down: MouseDownEvent {
                button: MouseButton::Right,
                position: event.position,
                modifiers: event.modifiers,
                click_count: 1,
                first_mouse: false,
            },
            up: MouseUpEvent {
                button: MouseButton::Right,
                position: event.position,
                modifiers: event.modifiers,
                click_count: 1,
            },
        });
        (on_right_click)(&click_event, window, cx)
    })
}

struct ButtonAppearance {
    style: ButtonStyle,
    background: Hsla,
    hover_background: Hsla,
    pressed_background: Hsla,
    text_colors: Option<ButtonTextColors>,
    height: DefiniteLength,
    gap: DefiniteLength,
    corner_radius: Pixels,
    horizontal_padding: Option<Pixels>,
}

impl ButtonLike {
    fn appearance(&self, cx: &App) -> ButtonAppearance {
        let style = self
            .selected_style
            .filter(|_| self.selected)
            .unwrap_or(self.style);
        let fills = style.fills(cx);
        // What is open or chosen has a light fill of its own, which the mouse doesn't change.
        let is_open = self.selected
            && self.selected_style.is_none()
            && (style == ButtonStyle::Field || !style.has_rest_fill());
        let open_background = self
            .active_background
            .unwrap_or_else(|| light_fill(OPEN_FILL_OPACITY, cx));
        let pressed_background = self.active_background.unwrap_or(fills.pressed);
        let background = if self.disabled && style.has_rest_fill() {
            light_fill(DISABLED_FILL_OPACITY, cx)
        } else if is_open && style != ButtonStyle::Transparent {
            open_background
        } else {
            self.rest_background.unwrap_or(fills.rest)
        };
        let hover_background = if is_open && style != ButtonStyle::Transparent {
            open_background
        } else {
            self.hover_background.unwrap_or(fills.hover)
        };
        let metrics = ButtonMetrics::for_size(self.size, ui_density(cx));
        let chrome_height = self
            .chrome_region
            .filter(|_| self.height.is_none())
            .and_then(|region| crate::chrome_button_height(region, self.size, cx));
        let height = match chrome_height {
            Some(height) => DefiniteLength::from(height),
            None => self.height.unwrap_or(metrics.height.into()),
        };
        let gap = match metrics.icon_gap {
            Some(gap) => DefiniteLength::from(gap),
            None => DefiniteLength::from(DynamicSpacing::Base04.rems(cx)),
        };
        ButtonAppearance {
            style,
            background,
            hover_background,
            pressed_background,
            text_colors: self.text_colors,
            height,
            gap,
            corner_radius: self.corner_radius.unwrap_or(metrics.corner_radius),
            horizontal_padding: metrics.horizontal_padding,
        }
    }
}

impl RenderOnce for ButtonLike {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ButtonAppearance {
            style,
            background,
            hover_background,
            pressed_background,
            text_colors,
            height,
            gap,
            corner_radius,
            horizontal_padding,
        } = self.appearance(cx);

        self.base
            .h_flex()
            .id(self.id.clone())
            .role(self.aria_role.unwrap_or(Role::Button))
            .when_some(self.aria_label, |this, label| this.aria_label(label))
            .when_some(self.aria_keyshortcuts, |this, keyshortcuts| {
                this.aria_keyshortcuts(keyshortcuts)
            })
            .when_some(self.aria_description, |this, description| {
                this.aria_description(description)
            })
            .when_some(self.aria_value, |this, value| this.aria_value(value))
            .when_some(self.aria_expanded, |this, expanded| {
                this.aria_expanded(expanded)
            })
            .when_some(self.toggled, |this, toggled| {
                this.aria_toggled(if toggled {
                    Toggled::True
                } else {
                    Toggled::False
                })
            })
            .when_some(self.tab_index, |this, tab_index| {
                // Keep an already-focused button registered so disabling it does not
                // move focus outside the view.
                this.tab_index(tab_index).tab_stop(!self.disabled)
            })
            .when_some(self.focus_handle, |this, focus_handle| {
                this.track_focus(&focus_handle)
            })
            .font_ui(cx)
            .when_some(text_colors.map(|colors| colors.rest), |this, color| {
                this.text_color(color)
            })
            .group("")
            .map(|this| match self.shrinkable {
                true => this.flex_initial().min_w_0().overflow_hidden(),
                false => this.flex_none(),
            })
            .h(height)
            .when_some(self.width, |this, width| {
                this.w(width).justify_center().text_center()
            })
            .when_some(self.fixed_side, |this, side| {
                this.w(side).h(side).justify_center()
            })
            .map(|this| match style {
                ButtonStyle::OutlinedCustom(color) => this.border_1().border_color(color),
                _ => this,
            })
            .when_some(self.rounding, |this, rounding| {
                this.when(rounding.top_left, |this| this.rounded_tl(corner_radius))
                    .when(rounding.top_right, |this| this.rounded_tr(corner_radius))
                    .when(rounding.bottom_right, |this| this.rounded_br(corner_radius))
                    .when(rounding.bottom_left, |this| this.rounded_bl(corner_radius))
            })
            .gap(gap)
            .map(
                |this| match (self.fixed_side, self.padding_override, horizontal_padding) {
                    (Some(_), _, _) => this.px_0(),
                    (None, Some((left, right)), _) => this.pl(left).pr(right),
                    (None, None, Some(padding)) => this.px(padding),
                    (None, None, None) => this.px(DynamicSpacing::Base08.rems(cx)),
                },
            )
            .bg(background)
            // A theme may have a surface in the colour of a button, which glass clears.
            .when(style.has_rest_fill(), |this| this.keep_glass_fill())
            .when(self.disabled, |this| {
                if self.cursor_style == CursorStyle::PointingHand {
                    this.cursor_not_allowed()
                } else {
                    this.cursor(self.cursor_style)
                }
            })
            .when(!self.disabled, |this| {
                let focus_ring = keyboard_focus_ring(focus_ring_color(style, cx));
                this.cursor(self.cursor_style)
                    .hover(move |hovered| {
                        let hovered = hovered.bg(hover_background);
                        match text_colors {
                            Some(colors) => hovered.text_color(colors.hover),
                            None => hovered,
                        }
                    })
                    .focus_visible(move |focused| {
                        let focused = focused.shadow(vec![focus_ring]);
                        match text_colors {
                            Some(colors) => focused.text_color(colors.focus),
                            None => focused,
                        }
                    })
                    .active(move |active| {
                        let active = active.bg(pressed_background);
                        match text_colors {
                            Some(colors) => active.text_color(colors.pressed),
                            None => active,
                        }
                    })
            })
            .when_some(
                self.on_right_click.filter(|_| !self.disabled),
                with_right_click,
            )
            .when_some(
                self.on_click.filter(|_| !self.disabled),
                |this, on_click| {
                    this.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            (on_click)(event, window, cx)
                        })
                },
            )
            .when_some(self.tooltip, |this, tooltip| {
                this.tooltip(move |window, cx| tooltip(window, cx))
            })
            .when_some(self.hoverable_tooltip, |this, tooltip| {
                this.hoverable_tooltip(move |window, cx| tooltip(window, cx))
            })
            .map(|mut this| {
                for (action, listener) in self.a11y_actions {
                    this = this.on_a11y_action(action, listener);
                }
                this
            })
            .map(|this| match self.fades_selection {
                true => crate::transition_control(this, cx),
                false => this,
            })
            .children(self.children)
    }
}

impl Component for ButtonLike {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn sort_name() -> &'static str {
        // ButtonLike should be at the bottom of the button list
        "ButtonZ"
    }

    fn description() -> &'static str {
        ButtonLike::DOCS
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let file = |id: &'static str| {
            ButtonLike::new(id)
                .size(ButtonSize::Medium)
                .tab_index(0isize)
                .child(
                    h_flex()
                        .gap_1p5()
                        .child(Icon::new(IconName::File).color(Color::Muted))
                        .child(Label::new("button.tsx"))
                        .child(
                            Label::new("ui/src")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                )
        };
        example_group_with_title(
            "Content of its own",
            vec![
                single_example("Rest", file("rest").into_any_element()),
                single_example("Mouse over it", file("hovered").into_any_element())
                    .state(ExampleState::Hovered),
                single_example("Pressed", file("pressed").into_any_element())
                    .state(ExampleState::Pressed),
                single_example("Keyboard focus", file("focused").into_any_element())
                    .state(ExampleState::Focused),
                single_example("Open", file("open").toggle_state(true).into_any_element()),
            ],
        )
        .into_any_element()
    }
}
