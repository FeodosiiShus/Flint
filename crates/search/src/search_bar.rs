use std::sync::Arc;

use editor::{Editor, MultiBufferOffset, ToOffset};
use gpui::{Action, AnyElement, App, Div, Entity, FocusHandle, IntoElement, Pixels, Window};
use ui::{
    FIELD_HEIGHT, FIELD_PADDING_Y, IconButton, IconButtonShape, KeyBinding, ListItem,
    SurfaceMotion, Tooltip, danger_color, field, keyboard_focus_ring, prelude::*, strong_text,
};
use ui_input::{ErasedEditor, InputField};

pub(super) enum HistoryNavigationDirection {
    Previous,
    Next,
}

pub(super) fn should_navigate_history(
    editor: &Entity<Editor>,
    direction: HistoryNavigationDirection,
    cx: &App,
) -> bool {
    let editor_ref = editor.read(cx);
    let snapshot = editor_ref.buffer().read(cx).snapshot(cx);
    if snapshot.max_point().row == 0 {
        return true;
    }
    let selections = editor_ref.selections.disjoint_anchors();
    if let [selection] = selections {
        let offset = selection.end.to_offset(&snapshot);
        match direction {
            HistoryNavigationDirection::Previous => offset == MultiBufferOffset(0),
            HistoryNavigationDirection::Next => offset == snapshot.len(),
        }
    } else {
        true
    }
}

pub(super) enum ActionButtonState {
    Disabled,
    Toggled,
}

pub(super) fn render_action_button(
    id_prefix: &'static str,
    icon: ui::IconName,
    button_state: Option<ActionButtonState>,
    tooltip: &'static str,
    action: &'static dyn Action,
    focus_handle: FocusHandle,
) -> impl IntoElement {
    IconButton::new(
        SharedString::from(format!("{id_prefix}-{}", action.name())),
        icon,
    )
    .shape(IconButtonShape::Square)
    .chrome_region(ui::ChromeRegion::Toolbar)
    .on_click({
        let focus_handle = focus_handle.clone();
        move |_, window, cx| {
            if !focus_handle.is_focused(window) {
                window.focus(&focus_handle, cx);
            }
            window.dispatch_action(action.boxed_clone(), cx);
        }
    })
    .tooltip(move |_window, cx| Tooltip::for_action_in(tooltip, action, &focus_handle, cx))
    .when_some(button_state, |this, state| match state {
        ActionButtonState::Toggled => this.toggle_state(true),
        ActionButtonState::Disabled => this.disabled(true),
    })
}

pub(crate) fn input_field_editor(input: &InputField) -> Entity<Editor> {
    input
        .editor()
        .as_any()
        .downcast_ref::<Entity<Editor>>()
        .expect("an InputField wraps an Editor")
        .clone()
}

pub(crate) fn search_field(
    editor: &Arc<dyn ErasedEditor>,
    color_override: Option<Color>,
    leading: Option<AnyElement>,
    trailing: Option<AnyElement>,
    invalid: bool,
    window: &mut Window,
    cx: &App,
) -> Div {
    let focus_handle = editor.focus_handle(cx);
    let focused = focus_handle.is_focused(window);
    let focus_ring = keyboard_focus_ring(cx.theme().colors().border_focused);
    let color = color_override.map_or_else(|| strong_text(cx), |color| color.color(cx));
    let has_trailing = trailing.is_some();
    field(cx)
        .gap(px(8.))
        .h_auto()
        .min_h(FIELD_HEIGHT)
        .py(FIELD_PADDING_Y)
        .when(has_trailing, |this| this.pr(px(3.)))
        .when(invalid, |this| this.border_color(danger_color(cx)))
        .track_focus(&focus_handle)
        .when(focused, move |this| this.shadow(vec![focus_ring]))
        .children(leading)
        .child(div().flex_1().min_w_0().child(editor.render_with_style(
            color,
            ui_input::FieldTextStyle {
                code_font: true,
                font_size: None,
                syntax: color_override.is_none(),
            },
            window,
            cx,
        )))
        .children(trailing)
}

pub(crate) const NARROW_LAYOUT_MAX_WIDTH: Pixels = px(560.);

pub(crate) fn input_error_line(
    id: impl Into<ElementId>,
    error: &str,
    inset_x: Pixels,
    debug_selector: &'static str,
    cx: &App,
) -> AnyElement {
    let label = h_flex().w_full().pl(inset_x).child(
        div()
            .debug_selector(move || debug_selector.into())
            .flex_1()
            .min_w_0()
            .child(
                Label::new(error.to_string())
                    .size(LabelSize::Small)
                    .color(Color::Custom(danger_color(cx)))
                    .truncate(),
            ),
    );
    SurfaceMotion::ROW.present(id, label, cx)
}

/// This element makes all search inputs align as if they were in the same column
pub(crate) fn alignment_element() -> Div {
    div().w(px(22.)).flex_none()
}

pub(crate) fn landing_option(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    action: &'static dyn Action,
    focus_handle: &FocusHandle,
    cx: &App,
) -> ListItem {
    let key_binding = KeyBinding::for_action_in(action, focus_handle, cx);
    let boxed_action = action.boxed_clone();
    ListItem::new(id)
        .rounded()
        .horizontal_padding(px(8.), px(8.))
        .on_click(move |_, window, cx| {
            window.dispatch_action(boxed_action.boxed_clone(), cx);
        })
        .start_slot(Icon::new(icon).size(IconSize::Medium).color(Color::Muted))
        .child(Label::new(label).truncate())
        .end_slot(key_binding)
}

#[cfg(test)]
pub(crate) fn assert_field_fade_in(cx: &mut gpui::VisualTestContext) {
    let fill = cx.update(|_, cx| ui::raised_fill(cx));
    let alpha = |cx: &mut gpui::VisualTestContext| -> f32 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window
                .painted_quads()
                .into_iter()
                .filter_map(|quad| quad.background.as_solid())
                .filter(|color| (color.h, color.s, color.l) == (fill.h, fill.s, fill.l))
                .map(|color| color.a)
                .sum()
        })
    };
    let entering = alpha(cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    let settled = alpha(cx);
    assert!(
        settled - entering > fill.a * 0.5,
        "the field does not fade in: {entering} then {settled}"
    );
    ui::assert_stands_still(cx);
}
