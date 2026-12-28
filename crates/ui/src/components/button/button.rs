use crate::component_prelude::*;
use gpui::{AnyElement, AnyView, DefiniteLength};
use ui_macros::RegisterComponent;

use crate::{ButtonCommon, ButtonLike, ButtonSize, ButtonStyle, Icon};
use crate::{
    ButtonMetrics, Color, DynamicSpacing, ElevationIndex, KeyBinding, KeybindingPosition,
    SPINNER_SIZE, Spinner, prelude::*, ui_density,
};

use super::button_like::ButtonTextColors;

const KEYS_ON_FILL_OPACITY: f32 = 0.75;

/// An element that creates a button with a label and optional icons.
///
/// Common buttons:
/// - Label, Icon + Label: [`Button`] (this component)
/// - Icon only: [`IconButton`]
/// - Custom: [`ButtonLike`]
///
/// To create a more complex button than what the [`Button`] or [`IconButton`] components provide, use
/// [`ButtonLike`] directly.
///
/// # Examples
///
/// **A button with a label**, is typically used in scenarios such as a form, where the button's label
/// indicates what action will be performed when the button is clicked.
///
/// ```
/// use ui::prelude::*;
///
/// Button::new("button_id", "Click me!")
///     .on_click(|event, window, cx| {
///         // Handle click event
///     });
/// ```
///
/// **A toggleable button**, is typically used in scenarios such as a toolbar,
/// where the button's state indicates whether a feature is enabled or not, or
/// a trigger for a popover menu, where clicking the button toggles the visibility of the menu.
///
/// ```
/// use ui::prelude::*;
///
/// Button::new("button_id", "Click me!")
///     .start_icon(Icon::new(IconName::Check))
///     .toggle_state(true)
///     .on_click(|event, window, cx| {
///         // Handle click event
///     });
/// ```
///
/// To change the style of the button when it is selected use the [`selected_style`][Button::selected_style] method.
///
/// ```
/// use ui::prelude::*;
/// use ui::TintColor;
///
/// Button::new("button_id", "Click me!")
///     .toggle_state(true)
///     .selected_style(ButtonStyle::Tinted(TintColor::Accent))
///     .on_click(|event, window, cx| {
///         // Handle click event
///     });
/// ```
/// This will create a button with a blue tinted background when selected.
///
/// **A full-width button**, is typically used in scenarios such as the bottom of a modal or form, where it occupies the entire width of its container.
/// The button's content, including text and icons, is centered by default.
///
/// ```
/// use ui::prelude::*;
///
/// let button = Button::new("button_id", "Click me!")
///     .full_width()
///     .on_click(|event, window, cx| {
///         // Handle click event
///     });
/// ```
///
#[derive(IntoElement, Documented, RegisterComponent)]
pub struct Button {
    base: ButtonLike,
    label: SharedString,
    label_color: Option<Color>,
    label_size: Option<LabelSize>,
    selected_label: Option<SharedString>,
    selected_label_color: Option<Color>,
    start_icon: Option<Icon>,
    end_icon: Option<Icon>,
    key_binding: Option<KeyBinding>,
    key_binding_position: KeybindingPosition,
    alpha: Option<f32>,
    truncate: bool,
    natural_width: bool,
    loading: bool,
    leading: Option<AnyElement>,
    icon_gap: Option<Pixels>,
}

impl Button {
    /// Between the label and the icons beside it, where the design leaves more room than the
    /// size of the button gives.
    pub fn icon_gap(mut self, gap: Pixels) -> Self {
        self.icon_gap = Some(gap);
        self
    }

    /// Creates a new [`Button`] with a specified identifier and label.
    ///
    /// This is the primary constructor for a [`Button`] component. It initializes
    /// the button with the provided identifier and label text, setting all other
    /// properties to their default values, which can be customized using the
    /// builder pattern methods provided by this struct.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            base: ButtonLike::new(id),
            label: label.into(),
            label_color: None,
            label_size: None,
            selected_label: None,
            selected_label_color: None,
            start_icon: None,
            end_icon: None,
            key_binding: None,
            key_binding_position: KeybindingPosition::default(),
            alpha: None,
            truncate: false,
            natural_width: false,
            loading: false,
            leading: None,
            icon_gap: None,
        }
    }

    /// Sets the color of the button's label.
    pub fn color(mut self, label_color: impl Into<Option<Color>>) -> Self {
        self.label_color = label_color.into();
        self
    }

    /// Sets the label announced by assistive technology.
    /// Defaults to the button's visible label.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.base = self.base.aria_label(label);
        self
    }

    /// Sets the supplementary description announced by assistive technology
    /// after the button's name, role, and value.
    pub fn aria_description(mut self, description: impl Into<SharedString>) -> Self {
        self.base = self.base.aria_description(description);
        self
    }

    /// Sets the current value reported to assistive technology. Use this when
    /// the button represents a control with a value, such as a combobox
    /// trigger whose value is the current selection.
    pub fn aria_value(mut self, value: impl Into<SharedString>) -> Self {
        self.base = self.base.aria_value(value);
        self
    }

    /// Overrides the role reported to assistive technology.
    /// Defaults to [`gpui::Role::Button`].
    pub fn aria_role(mut self, role: gpui::Role) -> Self {
        self.base = self.base.aria_role(role);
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

    /// Defines the size of the button's label.
    pub fn label_size(mut self, label_size: impl Into<Option<LabelSize>>) -> Self {
        self.label_size = label_size.into();
        self
    }

    /// Sets the label used when the button is in a selected state.
    pub fn selected_label<L: Into<SharedString>>(mut self, label: impl Into<Option<L>>) -> Self {
        self.selected_label = label.into().map(Into::into);
        self
    }

    /// Sets the label color used when the button is in a selected state.
    pub fn selected_label_color(mut self, color: impl Into<Option<Color>>) -> Self {
        self.selected_label_color = color.into();
        self
    }

    /// Sets an icon to display at the start (left) of the button label.
    ///
    /// The icon's color will be overridden to `Color::Disabled` when the button is disabled.
    pub fn start_icon(mut self, icon: impl Into<Option<Icon>>) -> Self {
        self.start_icon = icon.into();
        self
    }

    /// Sets an icon to display at the end (right) of the button label.
    ///
    /// The icon's color will be overridden to `Color::Disabled` when the button is disabled.
    pub fn end_icon(mut self, icon: impl Into<Option<Icon>>) -> Self {
        self.end_icon = icon.into();
        self
    }

    /// Display the keybinding that triggers the button action.
    pub fn key_binding(mut self, key_binding: impl Into<Option<KeyBinding>>) -> Self {
        self.key_binding = key_binding.into();
        self
    }

    /// Sets the position of the keybinding relative to the button label.
    ///
    /// This method allows you to specify where the keybinding should be displayed
    /// in relation to the button's label.
    pub fn key_binding_position(mut self, position: KeybindingPosition) -> Self {
        self.key_binding_position = position;
        self
    }

    /// Sets the alpha property of the color of label.
    pub fn alpha(mut self, alpha: f32) -> Self {
        self.alpha = Some(alpha);
        self
    }

    /// Truncates overflowing labels with an ellipsis (`…`) if needed.
    ///
    /// Buttons with static labels should _never_ be truncated, ensure
    /// this is only used when the label is dynamic and may overflow.
    pub fn truncate(mut self, truncate: bool) -> Self {
        self.truncate = truncate;
        self
    }

    /// As wide as its text and padding, without the least width of a form button: for a plain
    /// word beside other buttons, which that width would set apart from them.
    pub fn natural_width(mut self) -> Self {
        self.natural_width = true;
        self
    }

    /// Shows a [`Spinner`] in place of the `start_icon`, or of the label if there is no icon. The
    /// button keeps its width, and its label stays its name for screen readers.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn chrome_region(mut self, region: crate::ChromeRegion) -> Self {
        self.base = self.base.chrome_region(region);
        self
    }

    pub(crate) fn leading(mut self, element: Option<AnyElement>) -> Self {
        self.leading = element;
        self
    }

    pub fn corner_radius(mut self, radius: Pixels) -> Self {
        self.base = self.base.corner_radius(radius);
        self
    }

    pub fn horizontal_padding(mut self, left: Pixels, right: Pixels) -> Self {
        self.base = self.base.horizontal_padding(left, right);
        self
    }

    /// Lets the button get narrower than its content, which then has to truncate itself.
    pub fn shrinkable(mut self) -> Self {
        self.base = self.base.shrinkable();
        self
    }
}

impl Toggleable for Button {
    /// Sets the selected state of the button.
    ///
    /// # Examples
    ///
    /// Create a toggleable button that changes appearance when selected:
    ///
    /// ```
    /// use ui::prelude::*;
    /// use ui::TintColor;
    ///
    /// let selected = true;
    ///
    /// Button::new("toggle_button", "Toggle Me")
    ///     .start_icon(Icon::new(IconName::Check))
    ///     .toggle_state(selected)
    ///     .selected_style(ButtonStyle::Tinted(TintColor::Accent))
    ///     .on_click(|event, window, cx| {
    ///         // Toggle the selected state
    ///     });
    /// ```
    fn toggle_state(mut self, selected: bool) -> Self {
        self.base = self.base.toggle_state(selected);
        self
    }
}

impl SelectableButton for Button {
    /// Sets the style for the button in a selected state.
    ///
    /// # Examples
    ///
    /// Customize the selected appearance of a button:
    ///
    /// ```
    /// use ui::prelude::*;
    /// use ui::TintColor;
    ///
    /// Button::new("styled_button", "Styled Button")
    ///     .toggle_state(true)
    ///     .selected_style(ButtonStyle::Tinted(TintColor::Accent));
    /// ```
    fn selected_style(mut self, style: ButtonStyle) -> Self {
        self.base = self.base.selected_style(style);
        self
    }
}

impl Disableable for Button {
    /// Disables the button, preventing interaction and changing its appearance.
    ///
    /// When disabled, the button's icon and label will use `Color::Disabled`.
    ///
    /// # Examples
    ///
    /// Create a disabled button:
    ///
    /// ```
    /// use ui::prelude::*;
    ///
    /// Button::new("disabled_button", "Can't Click Me")
    ///     .disabled(true);
    /// ```
    fn disabled(mut self, disabled: bool) -> Self {
        self.base = self.base.disabled(disabled);
        self
    }
}

impl Clickable for Button {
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

impl FixedWidth for Button {
    /// Sets a fixed width for the button.
    ///
    /// # Examples
    ///
    /// Create a button with a fixed width of 100 pixels:
    ///
    /// ```
    /// use ui::prelude::*;
    ///
    /// Button::new("fixed_width_button", "Fixed Width")
    ///     .width(px(100.0));
    /// ```
    fn width(mut self, width: impl Into<DefiniteLength>) -> Self {
        self.base = self.base.width(width);
        self
    }

    /// Makes the button take up the full width of its container.
    ///
    /// # Examples
    ///
    /// Create a button that takes up the full width of its container:
    ///
    /// ```
    /// use ui::prelude::*;
    ///
    /// Button::new("full_width_button", "Full Width")
    ///     .full_width();
    /// ```
    fn full_width(mut self) -> Self {
        self.base = self.base.full_width();
        self
    }
}

impl ButtonCommon for Button {
    fn id(&self) -> &ElementId {
        self.base.id()
    }

    /// Sets the visual style of the button.
    fn style(mut self, style: ButtonStyle) -> Self {
        self.base = self.base.style(style);
        self
    }

    /// Sets the size of the button.
    fn size(mut self, size: ButtonSize) -> Self {
        self.base = self.base.size(size);
        self
    }

    /// Sets a tooltip that appears on hover.
    ///
    /// # Examples
    ///
    /// Add a tooltip to a button:
    ///
    /// ```
    /// use ui::{Tooltip, prelude::*};
    ///
    /// Button::new("tooltip_button", "Hover Me")
    ///     .tooltip(Tooltip::text("This is a tooltip"));
    /// ```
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

impl RenderOnce for Button {
    #[allow(refining_impl_trait)]
    fn render(mut self, window: &mut Window, cx: &mut App) -> ButtonLike {
        let is_disabled = self.base.disabled;
        let is_selected = self.base.selected;

        let label = self
            .selected_label
            .filter(|_| is_selected)
            .unwrap_or(self.label);

        if self.base.aria_label.is_none() {
            self.base.aria_label = Some(label.clone());
        }

        // Announce the displayed keybinding to assistive technology via
        // `aria-keyshortcuts` so screen-reader users hear the same shortcut
        // sighted users see next to the button.
        if self.base.aria_keyshortcuts.is_none()
            && let Some(keyshortcuts) = self
                .key_binding
                .as_ref()
                .and_then(|key_binding| key_binding.keyboard_shortcut_text(window, cx))
        {
            self.base.aria_keyshortcuts = Some(keyshortcuts);
        }

        // A combobox's value is its visible text, so expose it as the
        // accessible value by default. This lets combobox triggers announce
        // their current selection without each caller wiring it up.
        if matches!(self.base.aria_role, Some(gpui::Role::ComboBox))
            && self.base.aria_value.is_none()
        {
            self.base.aria_value = Some(label.clone());
        }

        let style = self
            .base
            .selected_style
            .filter(|_| is_selected)
            .unwrap_or(self.base.style);
        let explicit_color = if is_disabled {
            Some(Color::Disabled)
        } else if is_selected && let Some(color) = self.selected_label_color {
            Some(color)
        } else {
            self.label_color
        };
        let (label_color, hover_label_color) = match explicit_color {
            Some(color) => (color, color),
            None => {
                let rest = style.text_color(cx);
                (rest, style.hover_text_color(cx).map_or(rest, Color::Custom))
            }
        };
        self.base = self.base.text_colors(ButtonTextColors {
            rest: label_color.color(cx),
            hover: hover_label_color.color(cx),
            pressed: hover_label_color.color(cx),
            focus: hover_label_color.color(cx),
        });
        // The grey of keys can't be read on the blue of a primary button.
        if style == ButtonStyle::Primary && !is_disabled {
            let on_fill = Color::Custom(label_color.color(cx).opacity(KEYS_ON_FILL_OPACITY));
            self.key_binding = self.key_binding.map(|keys| keys.default_color(on_fill));
        }
        let loading_icon_id = (self.base.id().clone(), "loading");
        let chrome_region = self.base.chrome_region;
        let loading_icon_size = match chrome_region {
            Some(region) => crate::chrome_icon_size(region, SPINNER_SIZE, cx),
            None => SPINNER_SIZE,
        };
        if let Some(region) = chrome_region {
            self.start_icon = scale_icon(self.start_icon, region, cx);
            self.end_icon = scale_icon(self.end_icon, region, cx);
        }

        let replaced_icon_width = self.start_icon.as_ref().map(Icon::size_rems);

        let metrics = ButtonMetrics::for_size(self.base.size, ui_density(cx));
        let icon_gap = match self.icon_gap.or(metrics.icon_gap) {
            Some(gap) => DefiniteLength::from(gap),
            None => DefiniteLength::from(DynamicSpacing::Base04.rems(cx)),
        };
        if let Some(minimum_width) = metrics.minimum_width.filter(|_| !self.natural_width) {
            self.base.base = self.base.base.min_w(minimum_width).justify_center();
        }

        let spinner = self.loading.then(|| {
            Spinner::new(loading_icon_id)
                .size(loading_icon_size)
                .color(label_color)
        });
        let (spinner_as_icon, spinner_as_label) = match replaced_icon_width {
            Some(width) => (spinner.map(|spinner| (width, spinner)), None),
            None => (None, spinner),
        };
        let label = match self.label_size.unwrap_or_default() {
            LabelSize::Large => div().text_ui_lg(cx),
            LabelSize::Default => div().text_ui(cx),
            LabelSize::Small => div().text_ui_sm(cx),
            LabelSize::XSmall => div().text_ui_xs(cx),
            LabelSize::Custom(size) => div().text_size(size),
        }
        .font_weight(theme::theme_settings(cx).ui_font(cx).weight)
        .when(self.truncate, |this| {
            this.min_w_0()
                .overflow_x_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
        })
        .when_some(self.alpha, |this, alpha| this.opacity(alpha))
        .child(label);

        self.base.child(
            h_flex()
                .when(self.truncate, |this| this.min_w_0().overflow_hidden())
                .gap(icon_gap)
                .map(|this| match spinner_as_icon {
                    Some((width, spinner)) => this.child(
                        h_flex()
                            .flex_none()
                            .justify_center()
                            .w(width)
                            .child(spinner),
                    ),
                    None => this.children(self.start_icon.map(|icon| {
                        if is_disabled {
                            icon.color(Color::Disabled)
                        } else {
                            icon
                        }
                    })),
                })
                .children(self.leading)
                .child(
                    h_flex()
                        .when(self.truncate, |this| this.min_w_0().overflow_hidden())
                        .when(
                            self.key_binding_position == KeybindingPosition::Start,
                            |this| this.flex_row_reverse(),
                        )
                        .gap(px(8.))
                        .justify_between()
                        .child(match spinner_as_label {
                            Some(spinner) => spinner_over_label(spinner, label.into_any_element()),
                            None => label.into_any_element(),
                        })
                        .children(self.key_binding),
                )
                .when_some(self.end_icon, |this, icon| {
                    this.child(if is_disabled {
                        icon.color(Color::Disabled)
                    } else {
                        icon
                    })
                }),
        )
    }
}

/// The label isn't painted but keeps its room, so the button keeps its width.
fn spinner_over_label(spinner: Spinner, label: AnyElement) -> AnyElement {
    div()
        .relative()
        .min_w_0()
        .child(div().min_w_0().invisible().child(label))
        .child(
            h_flex()
                .absolute()
                .inset_0()
                .justify_center()
                .child(spinner),
        )
        .into_any_element()
}

fn scale_icon(icon: Option<Icon>, region: crate::ChromeRegion, cx: &App) -> Option<Icon> {
    icon.map(|icon| {
        let default = IconSize::Custom(icon.size_rems());
        icon.size(crate::chrome_icon_size(region, default, cx))
    })
}

#[cfg(test)]
#[path = "button_coverage_tests.rs"]
mod button_coverage_tests;

impl Component for Button {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn sort_name() -> &'static str {
        "ButtonA"
    }

    fn description() -> &'static str {
        "Triggers an action. Its style says what the action means, its size where it stands."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let states = |style: ButtonStyle, name: &'static str| {
            let button = move |state: &'static str| {
                Button::new(example_id(name, state), name)
                    .style(style)
                    .size(ButtonSize::Medium)
                    .tab_index(0isize)
            };
            let example =
                move |state: &'static str| single_example(state, button(state).into_any_element());
            vec![
                example("Rest"),
                example("Mouse over it").state(ExampleState::Hovered),
                example("Pressed").state(ExampleState::Pressed),
                example("Keyboard focus").state(ExampleState::Focused),
                single_example(
                    "Can't be used",
                    button("Can't be used").disabled(true).into_any_element(),
                ),
            ]
        };
        let toolbar = |id: &'static str| Button::new(id, "Fetch");

        v_flex()
            .child(
                example_group_with_title("Primary", states(ButtonStyle::Primary, "Commit"))
                    .description("The main action, one per dialog or card. 28 px high."),
            )
            .child(
                example_group_with_title(
                    "Secondary",
                    states(ButtonStyle::Secondary, "Always allow"),
                )
                .description("Other actions beside it."),
            )
            .child(
                example_group_with_title("Danger", states(ButtonStyle::Danger, "Delete branch"))
                    .description("Deletes or discards something for good."),
            )
            .child(
                example_group_with_title("Ghost", states(ButtonStyle::Ghost, "Cancel"))
                    .description("Everything else. No fill until the mouse is over it."),
            )
            .child(
                example_group_with_title(
                    "In a toolbar or a row",
                    vec![
                        single_example("Rest", toolbar("rest").into_any_element()),
                        single_example("Mouse over it", toolbar("hovered").into_any_element())
                            .state(ExampleState::Hovered),
                        single_example("Pressed", toolbar("pressed").into_any_element())
                            .state(ExampleState::Pressed),
                        single_example(
                            "Keyboard focus",
                            toolbar("focused").tab_index(0isize).into_any_element(),
                        )
                        .state(ExampleState::Focused),
                        single_example(
                            "Its menu is open",
                            toolbar("open").toggle_state(true).into_any_element(),
                        ),
                        single_example(
                            "Can't be used",
                            toolbar("disabled").disabled(true).into_any_element(),
                        ),
                    ],
                )
                .description("22 px high. The default size."),
            )
            .child(example_group_with_title(
                "With icons and keys",
                vec![
                    single_example(
                        "Icon",
                        Button::new("icon", "Pull")
                            .style(ButtonStyle::Secondary)
                            .size(ButtonSize::Medium)
                            .start_icon(Icon::new(IconName::ArrowDown))
                            .into_any_element(),
                    ),
                    single_example(
                        "With keys",
                        Button::new("keys", "Allow once")
                            .style(ButtonStyle::Primary)
                            .size(ButtonSize::Medium)
                            .key_binding(KeyBinding::from_keystrokes(
                                std::rc::Rc::from([gpui::KeybindingKeystroke::from_keystroke(
                                    gpui::Keystroke {
                                        key: "y".into(),
                                        modifiers: gpui::Modifiers::command(),
                                        ..Default::default()
                                    },
                                )]),
                                false,
                            ))
                            .into_any_element(),
                    ),
                    single_example(
                        "Opens a menu",
                        Button::new("menu", "main")
                            .end_icon(
                                Icon::new(IconName::ChevronDown)
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            .into_any_element(),
                    ),
                    single_example(
                        "Works, with an icon",
                        Button::new("loading-icon", "Pull")
                            .style(ButtonStyle::Secondary)
                            .size(ButtonSize::Medium)
                            .start_icon(Icon::new(IconName::ArrowDown))
                            .loading(true)
                            .into_any_element(),
                    ),
                    single_example(
                        "Works, without an icon",
                        Button::new("loading", "Pushing")
                            .style(ButtonStyle::Primary)
                            .size(ButtonSize::Medium)
                            .loading(true)
                            .into_any_element(),
                    ),
                    single_example(
                        "Full width",
                        Button::new("wide", "Create branch")
                            .style(ButtonStyle::Primary)
                            .size(ButtonSize::Medium)
                            .full_width()
                            .into_any_element(),
                    )
                    .width(px(200.)),
                ],
            ))
            .into_any_element()
    }
}
