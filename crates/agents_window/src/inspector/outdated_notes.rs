use super::*;

/// The most the outdated list takes above the diff: past this it scrolls, so
/// the diff and every Delete stay reachable.
const OUTDATED_NOTES_MAX_HEIGHT: Pixels = px(160.);

impl Inspector {
    /// The notes whose line or file is gone from the diff, listed above the
    /// diff: the place, the line the note was written for, the note, and
    /// Delete. They still count and are sent.
    pub(super) fn outdated_note_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = self.folder.view.read(cx);
        let outdated = view.outdated_notes(&view.directory);
        if outdated.is_empty() {
            return Vec::new();
        }
        let changes_view = self.folder.view.clone();
        let mut rows = Vec::new();
        for (index, place, first_line, note) in outdated {
            let delete_handle =
                changes_view.update(cx, |view, cx| view.outdated_delete_handle(index, cx));
            let selector = format!("inspector-outdated-note-{index}");
            let delete_selector = format!("inspector-outdated-note-delete-{index}");
            let view_for_delete = changes_view.clone();
            rows.push(
                h_flex()
                    .debug_selector(move || selector)
                    .w_full()
                    .min_w_0()
                    .flex_none()
                    .px(px(8.))
                    .py(px(2.))
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div().min_w_0().flex_1().overflow_hidden().child(
                            Label::new(format!("{place}: {first_line}"))
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .overflow_hidden()
                            .child(Label::new(note).size(LabelSize::Small).truncate()),
                    )
                    .child(
                        div().flex_none().child(crate::thread_view::named(
                            delete_selector,
                            Button::new(("inspector-outdated-note-delete", index), "Delete")
                                .track_focus(&delete_handle)
                                .style(ButtonStyle::Ghost)
                                .size(ButtonSize::Compact)
                                .tab_index(0isize)
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    view_for_delete.update(cx, |view, cx| {
                                        view.delete_diff_note(index, window, cx);
                                    });
                                })),
                        )),
                    )
                    .into_any_element(),
            );
        }
        vec![
            div()
                .debug_selector(|| "inspector-outdated-notes".into())
                .w_full()
                .flex_none()
                .px(px(8.))
                .pt(px(4.))
                .child(
                    Label::new("Outdated notes")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            v_flex()
                .id("inspector-outdated-notes-list")
                .debug_selector(|| "inspector-outdated-notes-list".into())
                .w_full()
                .min_w_0()
                .flex_none()
                .min_h_0()
                .max_h(OUTDATED_NOTES_MAX_HEIGHT)
                .overflow_y_scroll()
                .track_scroll(&self.placement.outdated_scroll)
                .children(rows)
                .into_any_element(),
        ]
    }
}
