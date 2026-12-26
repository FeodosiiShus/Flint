use super::EditorElement;
use crate::{DisplayPoint, DisplayRow, EditorMode, EditorSnapshot};
use gpui::{App, Bounds, Pixels, Point, Role, Window, accesskit, point, size};
use std::ops::Range;

const REDACTED: char = '•';

impl EditorElement {
    /// Shows the editor and its visible lines to assistive technology.
    pub(super) fn add_accessible_lines(
        &self,
        snapshot: &EditorSnapshot,
        rows: Range<DisplayRow>,
        redacted_ranges: &[Range<DisplayPoint>],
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
                let line = without_redacted(
                    snapshot.line(DisplayRow(row)),
                    DisplayRow(row),
                    redacted_ranges,
                );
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

/// Replaces what is blacked out on the screen, such as the values in a private file.
fn without_redacted(
    line: String,
    row: DisplayRow,
    redacted_ranges: &[Range<DisplayPoint>],
) -> String {
    let is_redacted = |column: usize| {
        redacted_ranges.iter().any(|range| {
            let point = DisplayPoint::new(row, column as u32);
            range.start <= point && point < range.end
        })
    };
    if redacted_ranges
        .iter()
        .all(|range| row < range.start.row() || range.end.row() < row)
    {
        return line;
    }
    line.char_indices()
        .map(|(column, character)| {
            if is_redacted(column) {
                REDACTED
            } else {
                character
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::without_redacted;
    use crate::{
        DisplayPoint, DisplayRow, Editor,
        editor_tests::{init_test, update_test_editor_settings},
    };
    use gpui::{Focusable as _, Role, TestAppContext};
    use language::{Language, LanguageConfig};
    use project::{FakeFs, Project};
    use serde_json::json;
    use std::sync::Arc;
    use util::path;

    #[test]
    fn redacted_values_are_replaced() {
        let point = |row, column| DisplayPoint::new(DisplayRow(row), column);
        let ranges = [point(1, 4)..point(1, 11), point(2, 5)..point(3, 2)];
        let redact = |line: &str, row| without_redacted(line.into(), DisplayRow(row), &ranges);
        assert_eq!(redact("KEY=secret", 0), "KEY=secret");
        assert_eq!(redact("KEY=sécret # note", 1), "KEY=•••••• # note");
        assert_eq!(redact("PEM=\"begin", 2), "PEM=\"•••••");
        assert_eq!(redact("ab\"", 3), "••\"");
    }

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

    #[gpui::test]
    async fn blacked_out_values_are_not_read_out(cx: &mut TestAppContext) {
        init_test(cx, |_| {});
        update_test_editor_settings(cx, &|settings| settings.redact_private_values = Some(true));
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/root"),
            json!({ ".env": "const KEY: &str = \"secret\";" }),
        )
        .await;
        let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
        cx.run_until_parked();
        let buffer = project
            .update(cx, |project, cx| {
                project.open_local_buffer(path!("/root/.env"), cx)
            })
            .await
            .unwrap();
        let language = Language::new(
            LanguageConfig::default(),
            Some(tree_sitter_rust::LANGUAGE.into()),
        )
        .with_redaction_query("(string_literal) @redact")
        .unwrap();
        buffer.update(cx, |buffer, cx| {
            buffer.set_language(Some(Arc::new(language)), cx)
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            Editor::for_buffer(buffer, Some(project.clone()), window, cx)
        });
        cx.run_until_parked();

        cx.update(|window, cx| {
            let texts = window
                .read_accessibility_tree(cx)
                .iter()
                .filter_map(|node| node.value().map(str::to_string))
                .collect::<Vec<_>>();
            assert!(
                texts.contains(&"const KEY: &str = ••••••••;".to_string()),
                "{texts:?}"
            );
            assert!(
                !texts.iter().any(|text| text.contains("secret")),
                "{texts:?}"
            );
        });
    }
}
