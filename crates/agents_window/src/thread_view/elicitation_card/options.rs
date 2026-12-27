use gpui::{App, MouseButton, Role, SharedString, Stateful, Toggled};
use ui::{Checkbox, GLASS_RADIUS_SMALL, Radio, ToggleState, prelude::*};

#[derive(Clone, Copy)]
pub(super) enum OptionMark {
    Radio,
    Checkbox,
}

fn option_mark(selector: &str, mark: OptionMark, selected: bool) -> AnyElement {
    let id = SharedString::from(format!("{selector}-mark"));
    match mark {
        OptionMark::Radio => Radio::new(id, selected).into_any_element(),
        OptionMark::Checkbox => Checkbox::new(
            id,
            if selected {
                ToggleState::Selected
            } else {
                ToggleState::Unselected
            },
        )
        .into_any_element(),
    }
}

pub(super) fn option_row(
    selector: String,
    number: Option<(String, String)>,
    mark: OptionMark,
    selected: bool,
    title: SharedString,
    description: Option<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let fills = ui::window_fills(cx);
    let role = match mark {
        OptionMark::Radio => Role::RadioButton,
        OptionMark::Checkbox => Role::CheckBox,
    };
    let mark = option_mark(&selector, mark, selected);
    let description_selector = format!("{selector}-description");
    h_flex()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .role(role)
        .aria_label(title.clone())
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .w_full()
        .min_w_0()
        .min_h(px(28.))
        .items_start()
        .gap(px(8.))
        .px(px(8.))
        .when(description.is_some(), |row| row.py(px(6.)))
        .when(description.is_none(), |row| row.py(px(4.)))
        .rounded(GLASS_RADIUS_SMALL)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .when(selected, |row| row.bg(fills.open))
        .when(!selected, move |row| {
            row.hover(move |style| style.bg(fills.hover))
        })
        .child(mark)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(Label::new(title).color(if selected {
                    Color::Custom(ui::strong_text(cx))
                } else {
                    Color::Default
                }))
                .children(description.map(|description| {
                    div()
                        .w_full()
                        .min_w_0()
                        .debug_selector(move || description_selector)
                        .child(
                            Label::new(description)
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                })),
        )
        .when_some(number, |row, (selector, number)| {
            row.child(
                div().flex_none().debug_selector(move || selector).child(
                    Label::new(number)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                ),
            )
        })
}
