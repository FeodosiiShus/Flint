use gpui::{
    AnyElement, ElementId, Hsla, IntoElement, KeybindingKeystroke, Keystroke, Role, Stateful,
    Styled, Toggled, Window, div, prelude::*, white,
};
use std::rc::Rc;

use super::mark::{TOGGLE_GROUP, ToggleFills, toggle_focus_color};
use crate::{
    Color, ExampleState, HOVER_FILL_OPACITY, KeyBinding, PRESSED_FILL_OPACITY, SWITCH_HEIGHT,
    SWITCH_OFF_KNOB_INSET, SWITCH_OFF_KNOB_SIDE, SWITCH_ON_KNOB_INSET, SWITCH_ON_KNOB_SIDE,
    SWITCH_SLOT_HEIGHT, SWITCH_SLOT_WIDTH, SWITCH_WIDTH, ToggleState, keyboard_focus_ring,
    light_fill, prelude::*, toggle_motion,
};

const OFF_OPACITY_DARK: f32 = 59. / 255.;
const OFF_OPACITY_LIGHT: f32 = 48. / 255.;

/// Creates a new switch.
pub fn switch(id: impl Into<ElementId>, toggle_state: ToggleState) -> Switch {
    Switch::new(id, toggle_state)
}

/// The side of a switch that its label is on.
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
    grouped: bool,
    key_binding: Option<KeyBinding>,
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
            label_size: LabelSize::Default,
            label_color: Color::Default,
            full_width: false,
            grouped: true,
            key_binding: None,
            tab_index: None,
            aria_label: None,
            aria_description: None,
        }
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

    pub(crate) fn without_group(mut self) -> Self {
        self.grouped = false;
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

fn off_fills(cx: &App) -> ToggleFills {
    let opacity = if cx.theme().appearance().is_light() {
        OFF_OPACITY_LIGHT
    } else {
        OFF_OPACITY_DARK
    };
    ToggleFills {
        rest: light_fill(opacity, cx),
        hover: light_fill(opacity + HOVER_FILL_OPACITY, cx),
        pressed: light_fill(opacity + PRESSED_FILL_OPACITY, cx),
    }
}

/// The knob, which is a ring while the switch is off. In between one fades into the other.
fn knobs(position: f32, off_color: Hsla, on_color: Hsla) -> [Option<Div>; 2] {
    let on_left = SWITCH_WIDTH - SWITCH_ON_KNOB_INSET - SWITCH_ON_KNOB_SIDE;
    let travel = on_left - SWITCH_OFF_KNOB_INSET;
    let on = (position > 0.).then(|| {
        div()
            .absolute()
            .left(on_left - travel * (1. - position))
            .top(SWITCH_ON_KNOB_INSET)
            .size(SWITCH_ON_KNOB_SIDE)
            .rounded_full()
            .bg(on_color)
            .opacity(position)
    });
    let off = (position < 1.).then(|| {
        div()
            .absolute()
            .left(SWITCH_OFF_KNOB_INSET + travel * position)
            .top(SWITCH_OFF_KNOB_INSET)
            .size(SWITCH_OFF_KNOB_SIDE)
            .rounded_full()
            .border_2()
            .border_color(off_color)
            .opacity(1. - position)
    });
    [on, off]
}

impl Switch {
    fn track(&self, window: &Window, cx: &App) -> Stateful<Div> {
        let aria_label = self.aria_label.clone().or_else(|| self.label.clone());
        let aria_keyshortcuts = self
            .key_binding
            .as_ref()
            .and_then(|key_binding| key_binding.keyboard_shortcut_text(window, cx));
        let is_on = self.toggle_state == ToggleState::Selected;
        let next_state = self.toggle_state.inverse();
        let focus_ring = keyboard_focus_ring(toggle_focus_color(is_on, cx));
        div()
            .id((self.id.clone(), "switch"))
            .role(Role::Switch)
            .when_some(aria_label, |this, label| this.aria_label(label))
            .when_some(aria_keyshortcuts, |this, keyshortcuts| {
                this.aria_keyshortcuts(keyshortcuts)
            })
            .when_some(self.aria_description.clone(), |this, description| {
                this.aria_description(description)
            })
            .aria_toggled(match self.toggle_state {
                ToggleState::Selected => Toggled::True,
                ToggleState::Indeterminate => Toggled::Mixed,
                ToggleState::Unselected => Toggled::False,
            })
            .relative()
            .flex_none()
            .w(SWITCH_WIDTH)
            .h(SWITCH_HEIGHT)
            .rounded_full()
            .when_some(
                self.tab_index.filter(|_| !self.disabled),
                |this, tab_index| {
                    this.tab_index(tab_index)
                        .focus_visible(move |style| style.shadow(vec![focus_ring]))
                        .when_some(self.on_click.clone(), |this, on_click| {
                            this.on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                on_click(&next_state, window, cx)
                            })
                        })
                },
            )
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let disabled = self.disabled;
        let theme_colors = cx.theme().colors();
        let (off, on, off_knob, on_knob) = if disabled {
            let fills = ToggleFills::disabled(cx);
            let knob = theme_colors.text_disabled;
            (fills, fills, knob, knob)
        } else {
            let off_knob = if cx.theme().appearance().is_light() {
                white()
            } else {
                theme_colors.text
            };
            (off_fills(cx), ToggleFills::on(cx), off_knob, white())
        };
        let track = toggle_motion(
            (self.id.clone(), "switch-motion"),
            self.toggle_state == ToggleState::Selected,
            self.track(window, cx),
            move |this, position| {
                let fills = ToggleFills::between(off, on, position);
                let [on, off] = knobs(position, off_knob, on_knob);
                this.bg(fills.rest)
                    .when(!disabled, |this| {
                        this.group_hover(TOGGLE_GROUP, move |style| style.bg(fills.hover))
                            .group_active(TOGGLE_GROUP, move |style| style.bg(fills.pressed))
                    })
                    .children(on)
                    .children(off)
            },
            cx,
        );
        let switch = h_flex()
            .flex_none()
            .justify_center()
            .w(SWITCH_SLOT_WIDTH)
            .h(SWITCH_SLOT_HEIGHT)
            .child(track);

        let label_color = if disabled {
            Color::Disabled
        } else {
            self.label_color
        };
        let label = self
            .label
            .map(|label| Label::new(label).size(self.label_size).color(label_color));
        let (start_label, end_label) = match self.label_position {
            Some(SwitchLabelPosition::Start) => (label, None),
            Some(SwitchLabelPosition::End) => (None, label),
            None => (None, None),
        };
        let next_state = self.toggle_state.inverse();

        h_flex()
            .id(self.id)
            .when(self.grouped, |this| this.group(TOGGLE_GROUP))
            .map(|this| {
                if disabled {
                    this.cursor_not_allowed()
                } else {
                    this.cursor_pointer()
                }
            })
            .gap(DynamicSpacing::Base06.rems(cx))
            .when(self.full_width, |this| this.w_full().justify_between())
            .children(start_label)
            .child(switch)
            .children(end_label)
            .children(self.key_binding)
            .when_some(self.on_click.filter(|_| !disabled), |this, on_click| {
                this.on_click(move |_, window, cx| on_click(&next_state, window, cx))
            })
    }
}

impl Component for Switch {
    fn scope() -> ComponentScope {
        ComponentScope::Input
    }

    fn description() -> &'static str {
        "Yes or no that takes effect at once."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let example = |id: &'static str, state: ToggleState| {
            Switch::new(id, state)
                .tab_index(0isize)
                .on_click(|_, _, _| {})
        };
        let (off, on) = (ToggleState::Unselected, ToggleState::Selected);
        let states = |title: &'static str, ids: [&'static str; 5], state: ToggleState| {
            let [rest, hovered, pressed, focused, disabled] = ids;
            example_group_with_title(
                title,
                vec![
                    single_example("Rest", example(rest, state).into_any_element()),
                    single_example("Mouse over it", example(hovered, state).into_any_element())
                        .state(ExampleState::Hovered),
                    single_example("Pressed", example(pressed, state).into_any_element())
                        .state(ExampleState::Pressed),
                    single_example("Keyboard focus", example(focused, state).into_any_element())
                        .state(ExampleState::Focused),
                    single_example(
                        "Disabled",
                        example(disabled, state).disabled(true).into_any_element(),
                    ),
                ],
            )
        };
        let save_keys = Keystroke::parse("cmd-s")
            .map(|keystroke| {
                let keystrokes = vec![KeybindingKeystroke::from_keystroke(keystroke)];
                KeyBinding::from_keystrokes(keystrokes.into(), false)
            })
            .ok();
        v_flex()
            .gap_6()
            .children(vec![
                states(
                    "Off",
                    [
                        "off",
                        "off-hover",
                        "off-pressed",
                        "off-focus",
                        "off-disabled",
                    ],
                    off,
                ),
                states(
                    "On",
                    ["on", "on-hover", "on-pressed", "on-focus", "on-disabled"],
                    on,
                ),
                example_group_with_title(
                    "With a label",
                    vec![
                        single_example(
                            "Before it",
                            example("label-start", on)
                                .label("Always save on quit")
                                .label_position(SwitchLabelPosition::Start)
                                .into_any_element(),
                        ),
                        single_example(
                            "After it",
                            example("label-end", on)
                                .label("Always save on quit")
                                .label_position(SwitchLabelPosition::End)
                                .into_any_element(),
                        ),
                        single_example(
                            "Disabled",
                            example("label-disabled", off)
                                .label("Always save on quit")
                                .label_position(SwitchLabelPosition::End)
                                .disabled(true)
                                .into_any_element(),
                        ),
                        single_example(
                            "With its keys",
                            example("keys", on)
                                .key_binding(save_keys)
                                .into_any_element(),
                        ),
                    ],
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
