use gpui::{Background, Entity, Render, TestAppContext};

use super::*;

struct UnderOverlay {
    editor: Entity<Editor>,
}

impl Render for UnderOverlay {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(self.editor.clone())
            .child(div().absolute().inset_0().bg(gpui::red()))
    }
}

#[gpui::test]
async fn text_editor_with_preview_divider_stays_under_what_opens_above(
    cx: &mut TestAppContext,
) {
    let (editor, cx) = build_focused_editor(cx);
    attach_test_preview(&editor, cx);
    editor.update(cx, |editor, _| {
        assert_eq!(
            editor.preview_layout(),
            Some(PreviewLayout::EditorAndPreview)
        );
    });
    cx.replace_root_view(|_, _| UnderOverlay { editor });
    draw(cx);

    let (quads, line_fill) = cx.update(|window, cx| {
        (
            window.painted_quads(),
            Background::from(ui::separator_color(cx)),
        )
    });
    let overlay = quads
        .iter()
        .position(|quad| quad.background == Background::from(gpui::red()))
        .expect("the overlay is painted");
    let line = quads
        .iter()
        .position(|quad| {
            let size = quad.bounds.size;
            quad.background == line_fill && size.width != size.height
        })
        .expect("the divider line is painted");
    assert!(line < overlay, "the divider is painted over the overlay");
}
