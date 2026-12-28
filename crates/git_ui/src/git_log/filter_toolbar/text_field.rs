use super::*;

impl LogFilterToolbar {
    pub(super) fn render_text_field(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let has_history = !self.text_history.is_empty();
        let bounds_cell = self.text_field_bounds.clone();
        h_flex()
            .id("git-log-text-filter")
            .key_context(TEXT_FIELD_KEY_CONTEXT)
            .flex_shrink(TEXT_FIELD_SHRINK)
            .min_w(TEXT_FIELD_MINIMUM_WIDTH)
            .on_action(cx.listener(Self::confirm_text))
            .on_action(cx.listener(Self::cancel_text))
            .on_action(cx.listener(|this, _: &ShowSearchHistory, window, cx| {
                this.show_history_popup(window, cx)
            }))
            .on_action(cx.listener(Self::previous_history_item))
            .child(
                div()
                    .id("git-log-text-filter-input")
                    .relative()
                    .w(TEXT_FIELD_WIDTH)
                    .min_w(TEXT_FIELD_MINIMUM_WIDTH)
                    .flex_shrink_1()
                    .tooltip(Tooltip::for_action_title(
                        TEXT_FILTER_TOOLTIP,
                        &FocusTextFilter,
                    ))
                    .child(self.text_input.clone())
                    .when(has_history, |this| {
                        this.child(
                            div()
                                .id("git-log-text-filter-history")
                                .absolute()
                                .top_0()
                                .left_0()
                                .w(HISTORY_ICON_HIT_WIDTH)
                                .h_full()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.show_history_popup(window, cx);
                                    }),
                                ),
                        )
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| bounds_cell.set(Some(bounds)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    ),
            )
    }
}
