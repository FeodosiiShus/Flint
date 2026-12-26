use super::EditorElement;
use crate::{DisplayRow, EditorMode, EditorSnapshot};
use gpui::{App, Bounds, Pixels, Point, Role, Window, accesskit, point, size};
use std::ops::Range;

impl EditorElement {
    /// Shows the editor and its visible lines to assistive technology.
    pub(super) fn add_accessible_lines(
        &self,
        snapshot: &EditorSnapshot,
        rows: Range<DisplayRow>,
        first_line_origin: Point<Pixels>,
        line_height: Pixels,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !window.is_a11y_active() {
            return;
        }
        let (role, label, placeholder, focus_handle) = self.editor.update(cx, |editor, cx| {
            let placeholder = editor.placeholder_text(cx);
            let (role, label) = match editor.mode {
                EditorMode::SingleLine => (Role::TextInput, placeholder.clone()),
                EditorMode::AutoHeight { .. } => (Role::MultilineTextInput, placeholder.clone()),
                EditorMode::Full { .. } => {
                    (Role::MultilineTextInput, Some(editor.title(cx).to_string()))
                }
            };
            (role, label, placeholder, editor.focus_handle.clone())
        });
        let mut node = accesskit::Node::new(role);
        if let Some(label) = label {
            node.set_label(label);
        }
        if let Some(placeholder) = placeholder {
            node.set_placeholder(placeholder);
        }
        let id = ("editor", self.editor.entity_id());
        window.with_accessible_node(id, node, bounds, Some(&focus_handle), |window| {
            if snapshot.is_empty() {
                return;
            }
            for row in rows.start.0..rows.end.0 {
                let line = snapshot.line(DisplayRow(row));
                let top = line_height * (row - rows.start.0) as f32;
                let line_bounds = Bounds::new(
                    first_line_origin + point(Pixels::ZERO, top),
                    size(bounds.right() - first_line_origin.x, line_height),
                );
                window.add_accessible_text(&line, line_bounds.intersect(&bounds));
            }
        });
    }
}
