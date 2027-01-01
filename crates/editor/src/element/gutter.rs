use gpui::{AnyElement, App, Bounds, Context, Entity, MouseButton, MouseUpEvent, Pixels, Window};
use multi_buffer::MultiBufferRow;

use super::gutter_hover_button;
use super::{EditorElement, Gutter, GutterButtonPlacement, PositionMap, SplitSide};
use crate::{DisplayPoint, DisplayRow, Editor, RowExt as _};

impl EditorElement {
    pub(super) fn layout_gutter_hover_button(
        &self,
        gutter: &Gutter,
        position: multi_buffer::Anchor,
        row: DisplayRow,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(AnyElement, Option<Bounds<Pixels>>)> {
        if self.split_side == Some(SplitSide::Left)
            && !self.editor.read(cx).has_custom_gutter_button()
        {
            return None;
        }
        self.editor.update(cx, |editor, cx| {
            gutter_hover_button::layout_gutter_hover_button_in_element(
                gutter, editor, position, row, window, cx,
            )
        })
    }
}

impl Gutter<'_> {
    pub(super) fn layout_item_skipping_folds(
        &self,
        display_row: DisplayRow,
        placement: GutterButtonPlacement,
        render_item: impl Fn(&mut Context<'_, Editor>, &mut Window) -> AnyElement,
        window: &mut Window,
        cx: &mut Context<'_, Editor>,
    ) -> Option<AnyElement> {
        self.layout_item_skipping(display_row, placement, false, render_item, window, cx)
    }

    /// Like [`Self::layout_item_skipping_folds`], but also lays the item out
    /// on a deleted-hunk row. Only a host's custom gutter button may do
    /// that; the editor's own buttons stay off deleted rows.
    pub(super) fn layout_item_skipping_folds_including_deleted(
        &self,
        display_row: DisplayRow,
        placement: GutterButtonPlacement,
        render_item: impl Fn(&mut Context<'_, Editor>, &mut Window) -> AnyElement,
        window: &mut Window,
        cx: &mut Context<'_, Editor>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let row = MultiBufferRow(
            DisplayPoint::new(display_row, 0)
                .to_point(self.snapshot)
                .row,
        );
        if self.snapshot.is_line_folded(row) {
            return None;
        }
        self.layout_item_with_bounds(display_row, placement, true, render_item, window, cx)
    }

    fn layout_item_skipping(
        &self,
        display_row: DisplayRow,
        placement: GutterButtonPlacement,
        including_deleted: bool,
        render_item: impl Fn(&mut Context<'_, Editor>, &mut Window) -> AnyElement,
        window: &mut Window,
        cx: &mut Context<'_, Editor>,
    ) -> Option<AnyElement> {
        let row = MultiBufferRow(
            DisplayPoint::new(display_row, 0)
                .to_point(self.snapshot)
                .row,
        );
        if self.snapshot.is_line_folded(row) {
            return None;
        }

        self.layout_item(
            display_row,
            placement,
            including_deleted,
            render_item,
            window,
            cx,
        )
    }

    fn layout_item(
        &self,
        display_row: DisplayRow,
        placement: GutterButtonPlacement,
        including_deleted: bool,
        render_item: impl Fn(&mut Context<'_, Editor>, &mut Window) -> AnyElement,
        window: &mut Window,
        cx: &mut Context<'_, Editor>,
    ) -> Option<AnyElement> {
        self.layout_item_with_bounds(
            display_row,
            placement,
            including_deleted,
            render_item,
            window,
            cx,
        )
        .map(|(button, _)| button)
    }

    fn layout_item_with_bounds(
        &self,
        display_row: DisplayRow,
        placement: GutterButtonPlacement,
        including_deleted: bool,
        render_item: impl Fn(&mut Context<'_, Editor>, &mut Window) -> AnyElement,
        window: &mut Window,
        cx: &mut Context<'_, Editor>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        if !self.range.contains(&display_row) {
            return None;
        }

        if self
            .row_infos
            .get((display_row.0.saturating_sub(self.range.start.0)) as usize)
            .is_some_and(|row_info| {
                row_info.expand_info.is_some()
                    || (!including_deleted
                        && row_info
                            .diff_status
                            .is_some_and(|status| status.is_deleted()))
            })
        {
            return None;
        }

        Some(self.prepaint_button(render_item(cx, window), display_row, placement, window, cx))
    }

    fn prepaint_button(
        &self,
        mut button: AnyElement,
        row: DisplayRow,
        placement: GutterButtonPlacement,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, Bounds<Pixels>) {
        let available_space = gpui::size(
            gpui::AvailableSpace::MinContent,
            gpui::AvailableSpace::Definite(self.line_height),
        );
        let indicator_size = button.layout_as_root(available_space, window, cx);
        let x = match placement {
            GutterButtonPlacement::IconColumn => {
                super::gutter_button_x(self.dimensions.icon_area_x, indicator_size.width)
            }
            GutterButtonPlacement::LineNumbers => super::line_number_button_x(
                self.dimensions.width - self.dimensions.right_padding,
                indicator_size.width,
            ),
        };

        let mut y = Pixels::from(
            (row.as_f64() - self.scroll_position.y)
                * crate::scroll::ScrollPixelOffset::from(self.line_height),
        );
        y += (self.line_height - indicator_size.height) / 2.;

        let origin = self.hitbox.origin + gpui::point(x, y);
        button.prepaint_as_root(origin, available_space, window, cx);
        (button, Bounds::new(origin, indicator_size))
    }
}

/// Whether the mouse came up on this editor's custom gutter button, and the
/// row it is on. This editor is being updated by the mouse-up listener, so
/// the click itself is deferred: it re-updates the editor from `App`, where
/// the host's callback can read the editor and update other entities.
pub(super) fn custom_gutter_button_clicked(
    editor: &Editor,
    editor_entity: &Entity<Editor>,
    event: &MouseUpEvent,
    position_map: &PositionMap,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> bool {
    if event.button != MouseButton::Left
        || !editor.has_custom_gutter_button()
        || !position_map
            .gutter_hover_button_bounds
            .is_some_and(|bounds| bounds.contains(&event.position))
        || editor
            .pending_mouse_down
            .as_ref()
            .is_some_and(|pending| pending.borrow().is_some())
        || !editor
            .gutter_hover_button
            .0
            .is_some_and(|button| button.is_active)
    {
        return false;
    }
    let Some(button) = editor.gutter_hover_button.0 else {
        return false;
    };
    let row = button.display_row;
    let editor_entity = editor_entity.clone();
    window.defer(cx, move |window, cx| {
        gutter_hover_button::gutter_hover_button_clicked(editor_entity, row, window, cx);
    });
    true
}

impl Editor {
    pub(super) fn has_custom_gutter_button(&self) -> bool {
        self.custom_gutter_hover_button.is_some()
    }
}
