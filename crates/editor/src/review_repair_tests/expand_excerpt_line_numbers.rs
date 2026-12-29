use super::*;
use crate::{
    DisplayRow, Editor, EditorElement, EditorStyle,
    element::gutter_geometry::{
        PaintedLineNumbers, painted_line_number_bounds, painted_line_numbers,
    },
};
use gpui::{
    App, Bounds, Context, ElementId, Entity, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Render, VisualTestContext, Window, px, size,
};
use multi_buffer::MultiBufferRow;
use std::{cell::RefCell, panic::Location, rc::Rc};

struct CapturingEditorElement {
    editor: Entity<Editor>,
    element: EditorElement,
    line_numbers: Rc<RefCell<PaintedLineNumbers>>,
}

impl IntoElement for CapturingEditorElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl gpui::Element for CapturingEditorElement {
    type RequestLayoutState = <EditorElement as gpui::Element>::RequestLayoutState;
    type PrepaintState = <EditorElement as gpui::Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        <EditorElement as gpui::Element>::id(&self.element)
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        <EditorElement as gpui::Element>::source_location(&self.element)
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        <EditorElement as gpui::Element>::request_layout(
            &mut self.element,
            id,
            inspector_id,
            window,
            cx,
        )
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let layout = <EditorElement as gpui::Element>::prepaint(
            &mut self.element,
            id,
            inspector_id,
            bounds,
            request_layout,
            window,
            cx,
        );
        let right_padding = self.editor.read(cx).gutter_dimensions.right_padding;
        *self.line_numbers.borrow_mut() = painted_line_numbers(&layout, right_padding);
        layout
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        <EditorElement as gpui::Element>::paint(
            &mut self.element,
            id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        )
    }
}

struct CapturingEditorView {
    editor: Entity<Editor>,
    style: EditorStyle,
    line_numbers: Rc<RefCell<PaintedLineNumbers>>,
}

impl Render for CapturingEditorView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        CapturingEditorElement {
            editor: self.editor.clone(),
            element: EditorElement::new(&self.editor, self.style.clone()),
            line_numbers: self.line_numbers.clone(),
        }
    }
}

struct ExcerptEditor {
    editor: Entity<Editor>,
    cx: VisualTestContext,
    line_numbers: Rc<RefCell<PaintedLineNumbers>>,
}

impl ExcerptEditor {
    fn update_editor<R>(
        &mut self,
        update: impl FnOnce(&mut Editor, &mut Window, &mut Context<Editor>) -> R,
    ) -> R {
        self.editor.update_in(&mut self.cx, update)
    }
}

fn single_excerpt_editor(
    cx: &mut TestAppContext,
    first_line: u32,
    last_line: u32,
) -> ExcerptEditor {
    init_test(cx, |_| {});
    let mut marked_text = String::new();
    for line in 1..=250 {
        if line == first_line {
            marked_text.push('«');
        }
        if line == last_line {
            marked_text.push('»');
        }
        marked_text.push_str(&format!("line {line}\n"));
    }
    let (text, ranges) = marked_text_ranges(&marked_text, false);
    let buffer = cx.new(|cx| Buffer::local(text, cx));
    let multi_buffer = cx.new(|cx| {
        let snapshot = buffer.read(cx).snapshot();
        let point_ranges = ranges
            .iter()
            .map(|range| snapshot.offset_to_point(range.start)..snapshot.offset_to_point(range.end))
            .collect::<Vec<_>>();
        let mut multi_buffer = MultiBuffer::new(Capability::ReadWrite);
        multi_buffer.set_excerpts_for_path(
            PathKey::for_buffer(&buffer, cx),
            buffer.clone(),
            point_ranges,
            0,
            cx,
        );
        multi_buffer
    });
    let line_numbers = Rc::new(RefCell::new(PaintedLineNumbers::default()));
    let captured_line_numbers = line_numbers.clone();
    let editor_slot = Rc::new(RefCell::new(None::<Entity<Editor>>));
    let editor_slot_for_window = editor_slot.clone();
    let window = cx.add_window(move |window, cx| {
        let editor = cx.new(|cx| build_editor(multi_buffer, window, cx));
        window.focus(&editor.focus_handle(cx), cx);
        let style = editor.update(cx, |editor, cx| editor.style(cx).clone());
        *editor_slot_for_window.borrow_mut() = Some(editor.clone());
        CapturingEditorView {
            editor,
            style,
            line_numbers: captured_line_numbers,
        }
    });
    let editor = editor_slot
        .borrow_mut()
        .take()
        .expect("the editor was built");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.simulate_resize(size(px(900.), px(900.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    ExcerptEditor {
        editor,
        cx,
        line_numbers,
    }
}

fn assert_expand_arrows_leave_line_numbers_readable(
    cx: &mut ExcerptEditor,
    expected_lines: [u32; 2],
) {
    cx.cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let arrows = cx.cx.debug_bounds_with_prefix("ICON-Expand");
    assert_eq!(
        arrows.len(),
        2,
        "the first and last line of the excerpt draw expand arrows: {arrows:?}"
    );
    let captured = Rc::clone(&cx.line_numbers);
    let line_numbers = captured.borrow();
    let position_map = cx.update_editor(|editor, _, _| {
        editor
            .last_position_map
            .clone()
            .expect("the editor was laid out")
    });
    let line_height = position_map.line_height;
    let gutter_top = position_map.gutter_hitbox.top();
    let scroll_y = position_map.scroll_position.y;
    let mut arrow_lines = Vec::new();
    for (selector, arrow) in &arrows {
        let display_row = ((((arrow.center().y - gutter_top) / line_height) as f64 + scroll_y)
            .floor()
            .max(0.)) as u32;
        let row_info = position_map
            .snapshot
            .row_infos(DisplayRow(0))
            .nth(display_row as usize)
            .expect("the expand arrow is on a visible row");
        let Some(row) = row_info.multibuffer_row else {
            continue;
        };
        if row_info.expand_info.is_none() {
            continue;
        }
        let line_number = row_info
            .buffer_row
            .expect("an excerpt row has a buffer line")
            + 1;
        for bounds in painted_line_number_bounds(&line_numbers, row) {
            assert!(
                !arrow.intersects(&bounds),
                "{selector} at {arrow:?} covers line {line_number} at {bounds:?}"
            );
        }
        arrow_lines.push(line_number);
    }
    arrow_lines.sort_unstable();
    assert_eq!(arrow_lines, expected_lines.to_vec());
    assert!(
        !painted_line_number_bounds(&line_numbers, MultiBufferRow(1)).is_empty(),
        "the line after the first keeps its line number"
    );
}

#[gpui::test]
fn expand_arrows_leave_two_digit_section_edge_numbers_readable(cx: &mut TestAppContext) {
    let mut cx = single_excerpt_editor(cx, 31, 58);
    assert_expand_arrows_leave_line_numbers_readable(&mut cx, [31, 58]);
}

#[gpui::test]
fn expand_arrows_leave_three_digit_section_edge_numbers_readable(cx: &mut TestAppContext) {
    let mut cx = single_excerpt_editor(cx, 198, 203);
    assert_expand_arrows_leave_line_numbers_readable(&mut cx, [198, 203]);
}

#[gpui::test]
fn disabled_expand_arrows_keep_section_edge_line_numbers(cx: &mut TestAppContext) {
    let mut cx = single_excerpt_editor(cx, 198, 203);
    cx.update_editor(|editor, _, cx| {
        editor.disable_expand_excerpt_buttons(cx);
    });
    cx.cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let captured = Rc::clone(&cx.line_numbers);
    let line_numbers = captured.borrow();
    for row in [MultiBufferRow(0), MultiBufferRow(5)] {
        assert!(
            !painted_line_number_bounds(&line_numbers, row).is_empty(),
            "with the expand buttons disabled, {row:?} keeps its line number"
        );
    }
}
