use gpui::{
    AnyElement, ElementId, Hsla, IntoElement, KeybindingKeystroke, Keystroke, Role, Styled,
    Toggled, Window, black, div, hsla, prelude::*, transparent_black, white,
};
use std::rc::Rc;

use super::mix;
use crate::utils::is_light;
use crate::{Color, KeyBinding, ToggleState, prelude::*, toggle_motion};

const SWITCH_WIDTH: Pixels = px(32.);
const SWITCH_HEIGHT: Pixels = px(22.);
const SWITCH_FOCUS_RING_WIDTH: Pixels = px(2.);
const SWITCH_TRACK_INSET: Pixels = px(3.);
const SWITCH_TRACK_WIDTH: Pixels = px(26.);
const SWITCH_TRACK_HEIGHT: Pixels = px(16.);
const SWITCH_ON_NOTCH_DIAMETER: Pixels = px(10.);
const SWITCH_ON_NOTCH_LEFT: Pixels = px(16.);
const SWITCH_ON_NOTCH_TOP: Pixels = px(6.);
const SWITCH_OFF_NOTCH_DIAMETER: Pixels = px(8.);
const SWITCH_OFF_NOTCH_LEFT: Pixels = px(7.);
const SWITCH_OFF_NOTCH_TOP: Pixels = px(7.);
const SWITCH_OFF_TRACK_ALPHA_DARK: f32 = 59. / 255.;
const SWITCH_OFF_TRACK_ALPHA_LIGHT: f32 = 48. / 255.;

/// Creates a new switch.
pub fn switch(id: impl Into<ElementId>, toggle_state: ToggleState) -> Switch {
    Switch::new(id, toggle_state)
}

/// Defines the color for a switch component.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy, Default)]
pub enum SwitchColor {
    #[default]
    Accent,
    Custom(Hsla),
}

impl SwitchColor {
    fn track_color(&self, cx: &App) -> Hsla {
        match self {
            SwitchColor::Accent => cx.theme().colors().text_accent,
            SwitchColor::Custom(color) => *color,
        }
    }
}

impl From<SwitchColor> for Color {
    fn from(color: SwitchColor) -> Self {
        match color {
            SwitchColor::Accent => Color::Accent,
            SwitchColor::Custom(_) => Color::Default,
        }
    }
}

/// Defines the color for a switch component.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy, Default)]
pub enum SwitchLabelPosition {
    Start,
    #[default]
    End,
}

/// # Switch
///
/// Switches are used to represent opposite states, such as enabled or disabled.
#[derive(IntoElement, RegisterComponent)]
pub struct Switch {
    id: ElementId,
    toggle_state: ToggleState,
    disabled: bool,
    on_click: Option<Rc<dyn Fn(&ToggleState, &mut Window, &mut App) + 'static>>,
    label: Option<SharedString>,
    label_position: Option<SwitchLabelPosition>,
    label_size: LabelSize,
    label_color: Color,
    full_width: bool,
    key_binding: Option<KeyBinding>,
    color: SwitchColor,
    tab_index: Option<isize>,
    aria_label: Option<SharedString>,
    aria_description: Option<SharedString>,
}

impl Switch {
    /// Creates a new [`Switch`].
    pub fn new(id: impl Into<ElementId>, state: ToggleState) -> Self {
        Self {
            id: id.into(),
            toggle_state: state,
            disabled: false,
            on_click: None,
            label: None,
            label_position: None,
            label_size: LabelSize::Small,
            label_color: Color::Default,
            full_width: false,
            key_binding: None,
            color: SwitchColor::default(),
            tab_index: None,
            aria_label: None,
            aria_description: None,
        }
    }

    /// Sets the color of the switch using the specified [`SwitchColor`].
    pub fn color(mut self, color: SwitchColor) -> Self {
        self.color = color;
        self
    }

    /// Sets the disabled state of the [`Switch`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Binds a handler to the [`Switch`] that will be called when clicked.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ToggleState, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Sets the label of the [`Switch`].
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn label_position(
        mut self,
        label_position: impl Into<Option<SwitchLabelPosition>>,
    ) -> Self {
        self.label_position = label_position.into();
        self
    }

    pub fn label_size(mut self, size: LabelSize) -> Self {
        self.label_size = size;
        self
    }

    pub fn label_color(mut self, color: Color) -> Self {
        self.label_color = color;
        self
    }

    pub fn full_width(mut self, full_width: bool) -> Self {
        self.full_width = full_width;
        self
    }

    /// Display the keybinding that triggers the switch action.
    pub fn key_binding(mut self, key_binding: impl Into<Option<KeyBinding>>) -> Self {
        self.key_binding = key_binding.into();
        self
    }

    pub fn tab_index(mut self, tab_index: impl Into<isize>) -> Self {
        self.tab_index = Some(tab_index.into());
        self
    }

    /// Sets the label announced by assistive technology.
    /// Defaults to the switch's visible label, if any.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    /// Sets the supplementary description announced by assistive technology
    /// after the switch's name, role, and state.
    pub fn aria_description(mut self, description: impl Into<SharedString>) -> Self {
        self.aria_description = Some(description.into());
        self
    }
}

impl RenderOnce for Switch {
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_on = self.toggle_state == ToggleState::Selected;
        let is_light_theme = is_light(cx);
        let theme_colors = cx.theme().colors();

        let (track_background, track_border, notch_color) = if self.disabled {
            (
                transparent_black(),
                theme_colors.border_disabled,
                theme_colors.icon_disabled,
            )
        } else if is_on {
            let on_color = self.color.track_color(cx);
            (on_color, on_color, white())
        } else if is_light_theme {
            (
                black().opacity(SWITCH_OFF_TRACK_ALPHA_LIGHT),
                transparent_black(),
                white(),
            )
        } else {
            (
                white().opacity(SWITCH_OFF_TRACK_ALPHA_DARK),
                transparent_black(),
                theme_colors.text,
            )
        };
        let focus_ring_color = theme_colors.border_focused;

        let label = self.label;
        let aria_label = self.aria_label.or_else(|| label.clone());
        let aria_description = self.aria_description;
        let aria_keyshortcuts = self
            .key_binding
            .as_ref()
            .and_then(|key_binding| key_binding.keyboard_shortcut_text(window, cx));

        let (off_background, off_border, off_notch) = if is_light_theme {
            (
                black().opacity(SWITCH_OFF_TRACK_ALPHA_LIGHT),
                transparent_black(),
                white(),
            )
        } else {
            (
                white().opacity(SWITCH_OFF_TRACK_ALPHA_DARK),
                transparent_black(),
                theme_colors.text,
            )
        };
        let on_color = self.color.track_color(cx);
        let disabled = self.disabled;
        let parts = move |container: Div, position: f32| {
            let between = |off: Hsla, on: Hsla| {
                if disabled {
                    track_background
                } else {
                    mix(off, on, position)
                }
            };
            let track = div()
                .absolute()
                .left(SWITCH_TRACK_INSET - SWITCH_FOCUS_RING_WIDTH)
                .top(SWITCH_TRACK_INSET - SWITCH_FOCUS_RING_WIDTH)
                .w(SWITCH_TRACK_WIDTH)
                .h(SWITCH_TRACK_HEIGHT)
                .rounded_full()
                .bg(between(off_background, on_color))
                .border_1()
                .border_color(if disabled {
                    track_border
                } else {
                    between(off_border, on_color)
                });
            // How far the notch of one state still is from its place.
            let travel = SWITCH_ON_NOTCH_LEFT - SWITCH_OFF_NOTCH_LEFT;
            let on_notch = (position > 0.).then(|| {
                div()
                    .absolute()
                    .left(SWITCH_ON_NOTCH_LEFT - SWITCH_FOCUS_RING_WIDTH - travel * (1. - position))
                    .top(SWITCH_ON_NOTCH_TOP - SWITCH_FOCUS_RING_WIDTH)
                    .size(SWITCH_ON_NOTCH_DIAMETER)
                    .rounded_full()
                    .bg(if disabled { notch_color } else { white() })
                    .opacity(position)
            });
            let off_notch = (position < 1.).then(|| {
                div()
                    .absolute()
                    .left(SWITCH_OFF_NOTCH_LEFT - SWITCH_FOCUS_RING_WIDTH + travel * position)
                    .top(SWITCH_OFF_NOTCH_TOP - SWITCH_FOCUS_RING_WIDTH)
                    .size(SWITCH_OFF_NOTCH_DIAMETER)
                    .rounded_full()
                    .border_2()
                    .border_color(if disabled { notch_color } else { off_notch })
                    .opacity(1. - position)
            });
            container
                .child(track)
                .children(on_notch)
                .children(off_notch)
        };
        let parts = toggle_motion(
            (self.id.clone(), "switch-motion"),
            is_on,
            div().relative().size_full(),
            parts,
            cx,
        );

        let switch = div()
            .id((self.id.clone(), "switch"))
            .role(Role::Switch)
            .when_some(aria_label, |this, label| this.aria_label(label))
            .when_some(aria_keyshortcuts, |this, keyshortcuts| {
                this.aria_keyshortcuts(keyshortcuts)
            })
            .when_some(aria_description, |this, description| {
                this.aria_description(description)
            })
            .aria_toggled(match self.toggle_state {
                ToggleState::Selected => Toggled::True,
                ToggleState::Indeterminate => Toggled::Mixed,
                ToggleState::Unselected => Toggled::False,
            })
            .flex_none()
            .w(SWITCH_WIDTH)
            .h(SWITCH_HEIGHT)
            .border(SWITCH_FOCUS_RING_WIDTH)
            .border_color(transparent_black())
            .rounded(SWITCH_HEIGHT * 0.5)
            .when_some(
                self.tab_index.filter(|_| !self.disabled),
                |this, tab_index| {
                    this.tab_index(tab_index)
                        .focus_visible(move |mut style| {
                            style.border_color = Some(focus_ring_color);
                            style
                        })
                        .when_some(self.on_click.clone(), |this, on_click| {
                            this.on_click(move |_, window, cx| {
                                on_click(&self.toggle_state.inverse(), window, cx)
                            })
                        })
                },
            )
            .child(parts);

        h_flex()
            .id(self.id)
            .cursor_pointer()
            .gap(DynamicSpacing::Base06.rems(cx))
            .when(self.full_width, |this| this.w_full().justify_between())
            .when(
                self.label_position == Some(SwitchLabelPosition::Start),
                |this| {
                    this.when_some(label.clone(), |this, label| {
                        this.child(
                            Label::new(label)
                                .size(self.label_size)
                                .color(self.label_color),
                        )
                    })
                },
            )
            .child(switch)
            .when(
                self.label_position == Some(SwitchLabelPosition::End),
                |this| {
                    this.when_some(label, |this, label| {
                        this.child(
                            Label::new(label)
                                .size(self.label_size)
                                .color(self.label_color),
                        )
                    })
                },
            )
            .children(self.key_binding)
            .when_some(
                self.on_click.filter(|_| !self.disabled),
                |this, on_click| {
                    this.on_click(move |_, window, cx| {
                        on_click(&self.toggle_state.inverse(), window, cx)
                    })
                },
            )
    }
}

impl Component for Switch {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn description() -> &'static str {
        "A switch component that represents binary states like on/off"
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        v_flex()
            .gap_6()
            .children(vec![
                example_group_with_title(
                    "States",
                    vec![
                        single_example(
                            "Off",
                            Switch::new("switch_off", ToggleState::Unselected)
                                .on_click(|_, _, _cx| {})
                                .into_any_element(),
                        ),
                        single_example(
                            "On",
                            Switch::new("switch_on", ToggleState::Selected)
                                .on_click(|_, _, _cx| {})
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "Colors",
                    vec![
                        single_example(
                            "Accent (Default)",
                            Switch::new("switch_accent_style", ToggleState::Selected)
                                .on_click(|_, _, _cx| {})
                                .into_any_element(),
                        ),
                        single_example(
                            "Custom",
                            Switch::new("switch_custom_style", ToggleState::Selected)
                                .color(SwitchColor::Custom(hsla(300.0 / 360.0, 0.6, 0.6, 1.0)))
                                .on_click(|_, _, _cx| {})
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "Disabled",
                    vec![
                        single_example(
                            "Off",
                            Switch::new("switch_disabled_off", ToggleState::Unselected)
                                .disabled(true)
                                .into_any_element(),
                        ),
                        single_example(
                            "On",
                            Switch::new("switch_disabled_on", ToggleState::Selected)
                                .disabled(true)
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "With Label",
                    vec![
                        single_example(
                            "Start Label",
                            Switch::new("switch_with_label_start", ToggleState::Selected)
                                .label("Always save on quit")
                                .label_position(SwitchLabelPosition::Start)
                                .into_any_element(),
                        ),
                        single_example(
                            "End Label",
                            Switch::new("switch_with_label_end", ToggleState::Selected)
                                .label("Always save on quit")
                                .label_position(SwitchLabelPosition::End)
                                .into_any_element(),
                        ),
                        single_example(
                            "Default Size Label",
                            Switch::new("switch_with_label_default_size", ToggleState::Selected)
                                .label("Always save on quit")
                                .label_size(LabelSize::Default)
                                .into_any_element(),
                        ),
                        single_example(
                            "Small Size Label",
                            Switch::new("switch_with_label_small_size", ToggleState::Selected)
                                .label("Always save on quit")
                                .label_size(LabelSize::Small)
                                .into_any_element(),
                        ),
                    ],
                ),
                example_group_with_title(
                    "With Keybinding",
                    vec![single_example(
                        "Keybinding",
                        Switch::new("switch_with_keybinding", ToggleState::Selected)
                            .key_binding(Some(KeyBinding::from_keystrokes(
                                vec![KeybindingKeystroke::from_keystroke(
                                    Keystroke::parse("cmd-s").unwrap(),
                                )]
                                .into(),
                                false,
                            )))
                            .into_any_element(),
                    )],
                ),
            ])
            .into_any_element()
    }
}

#[cfg(test)]
mod coverage_tests;

#[cfg(test)]
mod motion_tests {
    use super::*;
    use crate::enable_surface_motion;
    use gpui::{Context, Modifiers, TestAppContext, VisualTestContext};
    use std::time::Duration;

    struct Toggles(bool);

    impl Render for Toggles {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(Switch::new("switch", self.0.into()).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.0 = !this.0;
                        cx.notify();
                    },
                )))
        }
    }

    fn painted(cx: &mut VisualTestContext) -> String {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            format!("{:?}", window.painted_quads())
        })
    }

    fn next_frame(cx: &mut VisualTestContext) -> usize {
        let requested = cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        requested
    }

    #[gpui::test]
    fn a_switch_acts_at_once_moves_over_and_stands_still(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings = settings::SettingsStore::test(cx);
            cx.set_global(settings);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            enable_surface_motion(true, cx);
        });
        let (view, cx) = cx.add_window_view(|_, _| Toggles(false));
        cx.run_until_parked();
        assert_eq!(next_frame(cx), 0, "a switch that appears does not move");

        cx.simulate_click(gpui::point(px(10.), px(10.)), Modifiers::none());
        assert!(view.read_with(cx, |view, _| view.0));
        cx.executor().advance_clock(Duration::from_millis(30));
        next_frame(cx);
        let entering = painted(cx);
        cx.executor().advance_clock(Duration::from_millis(400));
        next_frame(cx);
        let settled = painted(cx);
        assert_ne!(entering, settled, "it moves over");
        next_frame(cx);
        assert_eq!(next_frame(cx), 0, "it stands still");
    }
}
