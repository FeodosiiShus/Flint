use super::*;
use ui::exact_icon_size;

/// Builds one gutter fold arrow: IntelliJ's 9 px chevron with a hit area that spans the
/// full line height (see IntelliJ's IDEA-296393).
pub fn crease_toggle(
    id: ElementId,
    icon: IconName,
    aria_label: &'static str,
    aria_expanded: bool,
    line_height: Pixels,
    editor: &Entity<Editor>,
    window: &mut Window,
    on_toggle: impl Fn(&mut Editor, &mut Window, &mut Context<Editor>) + 'static,
) -> AnyElement {
    let icon_size = exact_icon_size(px(8.), window.rem_size());
    h_flex()
        .id(id)
        .w(px(8.))
        .h(line_height)
        .flex_none()
        .justify_center()
        .cursor_pointer()
        .aria_label(aria_label)
        .aria_expanded(aria_expanded)
        .child(Icon::new(icon).size(icon_size).color(Color::Placeholder))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(window.listener_for(editor, move |editor, _e, window, cx| {
            on_toggle(editor, window, cx)
        }))
        .into_any_element()
}

impl EditorSnapshot {
    /// Renders the fold toggle of the region starting at `buffer_row`, or the bottom toggle
    /// of an expanded region when `expanded_crease_end` carries that region's first row.
    /// Mirrors IntelliJ's gutter arrows: a collapsed region always shows an unfold arrow,
    /// while an expanded region shows fold arrows (top and bottom) while the gutter or its
    /// row is hovered.
    pub fn render_crease_toggle(
        &self,
        buffer_row: MultiBufferRow,
        row_contains_cursor: bool,
        line_height: Pixels,
        expanded_crease_end: Option<MultiBufferRow>,
        editor: Entity<Editor>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let folded = self.is_line_folded(buffer_row);
        let mut is_foldable = false;

        if let Some(crease) = self
            .crease_snapshot
            .query_row(buffer_row, self.buffer_snapshot())
        {
            is_foldable = true;
            match crease {
                Crease::Inline { render_toggle, .. } | Crease::Block { render_toggle, .. } => {
                    if let Some(render_toggle) = render_toggle {
                        let toggle_callback =
                            Arc::new(move |folded, window: &mut Window, cx: &mut App| {
                                if folded {
                                    editor.update(cx, |editor, cx| {
                                        editor.fold_at(buffer_row, window, cx)
                                    });
                                } else {
                                    editor.update(cx, |editor, cx| {
                                        editor.unfold_at(buffer_row, window, cx)
                                    });
                                }
                            });
                        return Some((render_toggle)(
                            buffer_row,
                            folded,
                            toggle_callback,
                            window,
                            cx,
                        ));
                    }
                }
            }
        }

        is_foldable |= !self.use_lsp_folding_ranges && self.starts_indent(buffer_row);

        if folded || (is_foldable && (row_contains_cursor || self.gutter_hovered)) {
            return Some(crease_toggle(
                ("gutter_crease", buffer_row.0).into(),
                if folded {
                    IconName::GutterUnfold
                } else {
                    IconName::GutterFold
                },
                if folded { "Unfold" } else { "Fold" },
                !folded,
                line_height,
                &editor,
                window,
                move |editor, window, cx| {
                    if folded {
                        editor.unfold_at(buffer_row, window, cx);
                    } else {
                        editor.fold_at(buffer_row, window, cx);
                    }
                },
            ));
        }

        if let Some(crease_start_row) = expanded_crease_end
            && (row_contains_cursor || self.gutter_hovered)
        {
            return Some(crease_toggle(
                ("gutter_crease_end", buffer_row.0).into(),
                IconName::GutterFoldBottom,
                "Fold",
                true,
                line_height,
                &editor,
                window,
                move |editor, window, cx| editor.fold_at(crease_start_row, window, cx),
            ));
        }

        None
    }

    /// Maps the last buffer row of every expanded multi-line fold region to that region's
    /// first row, matching IntelliJ's bottom folding arrow: it keeps a region collapsible
    /// from the gutter even when the region's first line is scrolled out of view.
    pub fn expanded_crease_end_rows(&self) -> HashMap<MultiBufferRow, MultiBufferRow> {
        let buffer_snapshot = self.buffer_snapshot();
        let mut end_rows = HashMap::default();
        for (_, crease) in self.crease_snapshot.creases() {
            let Crease::Inline { range, .. } = crease else {
                continue;
            };
            if !range.start.is_valid(buffer_snapshot) || !range.end.is_valid(buffer_snapshot) {
                continue;
            }
            let start = range.start.to_point(buffer_snapshot);
            let end = range.end.to_point(buffer_snapshot);
            if end.row <= start.row || self.is_line_folded(MultiBufferRow(start.row)) {
                continue;
            }
            end_rows.insert(MultiBufferRow(end.row), MultiBufferRow(start.row));
        }
        end_rows
    }

    pub fn render_crease_trailer(
        &self,
        buffer_row: MultiBufferRow,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let folded = self.is_line_folded(buffer_row);
        if let Crease::Inline { render_trailer, .. } = self
            .crease_snapshot
            .query_row(buffer_row, self.buffer_snapshot())?
        {
            let render_trailer = render_trailer.as_ref()?;
            Some(render_trailer(buffer_row, folded, window, cx))
        } else {
            None
        }
    }
}
