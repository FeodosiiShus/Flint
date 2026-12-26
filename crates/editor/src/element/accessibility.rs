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

#[cfg(test)]
mod tests {
    use crate::{Editor, editor_tests::init_test};
    use gpui::{Focusable as _, Role, TestAppContext};

    #[gpui::test]
    fn screen_readers_can_read_a_field_and_its_text(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        let (editor, cx) = cx.add_window_view(|window, cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Search files", window, cx);
            editor
        });
        let mut read = |text: &str| {
            editor.update_in(cx, |editor, window, cx| {
                editor.set_text(text, window, cx);
                window.focus(&editor.focus_handle(cx), cx);
            });
            cx.update(|window, cx| {
                let nodes = window.read_accessibility_tree(cx);
                let field = nodes
                    .iter()
                    .find(|node| node.role() == Role::TextInput)
                    .expect("the field is in the tree")
                    .clone();
                let texts = nodes
                    .iter()
                    .filter_map(|node| node.value().map(str::to_string))
                    .collect::<Vec<_>>();
                (field, texts)
            })
        };

        let (field, texts) = read("");
        assert_eq!(field.label(), Some("Search files"));
        assert_eq!(field.placeholder(), Some("Search files"));
        assert!(texts.is_empty(), "{texts:?}");

        let (_, texts) = read("main.rs");
        assert_eq!(texts, ["main.rs"]);
    }

    #[gpui::test]
    fn a_password_is_not_read_out(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        let (_, cx) = cx.add_window_view(|window, cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_masked(true, cx);
            editor.set_text("secret", window, cx);
            editor
        });
        cx.update(|window, cx| {
            let nodes = window.read_accessibility_tree(cx);
            assert!(nodes.iter().any(|node| node.role() == Role::TextInput));
            assert!(
                !nodes
                    .iter()
                    .filter_map(|node| node.value().or(node.label()))
                    .any(|text| text.contains("secret")),
                "the password is in the tree"
            );
        });
    }
}
