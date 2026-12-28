use gpui::{App, ElementId, FocusHandle, MouseButton, Role, SharedString, Stateful, Toggled};
use ui::{
    GLASS_RADIUS_MEDIUM, PRESSED_FILL_OPACITY, ToggleMarkKind, keyboard_focus_ring, light_fill,
    prelude::*, toggle_mark,
};

const MARK_TOP_INSET: Pixels = px(2.);

#[derive(Clone, Copy)]
pub(super) enum OptionMark {
    Radio,
    Checkbox,
}

impl OptionMark {
    fn kind(self) -> ToggleMarkKind {
        match self {
            OptionMark::Radio => ToggleMarkKind::Radio,
            OptionMark::Checkbox => ToggleMarkKind::Checkbox,
        }
    }
}

pub(super) fn option_row(
    selector: String,
    number: Option<(String, String)>,
    mark: OptionMark,
    selected: bool,
    title: SharedString,
    description: Option<SharedString>,
    focus: Option<&FocusHandle>,
    cx: &App,
) -> Stateful<Div> {
    let fills = ui::window_fills(cx);
    let role = match mark {
        OptionMark::Radio => Role::RadioButton,
        OptionMark::Checkbox => Role::CheckBox,
    };
    let row_id = SharedString::from(selector.clone());
    let mark = div().mt(MARK_TOP_INSET).child(toggle_mark(
        (ElementId::from(row_id.clone()), "mark"),
        mark.kind(),
        selected,
        cx,
    ));
    let selected_fill = cx.theme().colors().text_accent.opacity(0.14);
    let pressed_fill = light_fill(PRESSED_FILL_OPACITY, cx);
    let focus_color = cx.theme().colors().border_focused;
    let description_selector = format!("{selector}-description");
    h_flex()
        .id(row_id)
        .debug_selector(move || selector)
        .role(role)
        .aria_label(title.clone())
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .tab_index(0isize)
        .when_some(focus, |row, focus| row.track_focus(focus))
        .w_full()
        .min_w_0()
        .min_h(px(28.))
        .items_start()
        .gap(px(8.))
        .px(px(8.))
        .when(description.is_some(), |row| row.py(px(6.)))
        .when(description.is_none(), |row| row.py(px(4.)))
        .rounded(GLASS_RADIUS_MEDIUM)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .when(selected, |row| row.bg(selected_fill))
        .when(!selected, move |row| {
            row.hover(move |style| style.bg(fills.hover))
        })
        .active(move |style| style.bg(pressed_fill))
        .focus_visible(move |style| style.shadow(vec![keyboard_focus_ring(focus_color)]))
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
