#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Focusable as _, IntoElement, Modifiers,
    ParentElement as _, Pixels, Quad, Render, Styled as _, TestAppContext, VisualTestContext,
    Window, div, px,
};
use settings::SettingsStore;
use theme::ActiveTheme as _;
use ui::GLASS_RADIUS_MEDIUM;
use ui_input::InputField;

struct Probe {
    field: Entity<InputField>,
}

impl Render for Probe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme_settings::setup_ui_font(window, cx);
        div().w(px(400.)).child(self.field.clone())
    }
}

fn open(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut App) -> InputField + 'static,
) -> (Entity<InputField>, &mut VisualTestContext) {
    cx.update(|cx| {
        let settings = SettingsStore::new(cx, &settings::default_settings());
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
    });
    let (probe, cx) = cx.add_window_view(|window, cx| Probe {
        field: cx.new(|cx| build(window, cx)),
    });
    let field = probe.read_with(cx, |probe, _| probe.field.clone());
    (field, cx)
}

fn render(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn field_quads(cx: &mut VisualTestContext, bounds: Bounds<Pixels>) -> (Vec<Quad>, f32) {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quads = window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.bounds == bounds.scale(scale))
            .collect();
        (quads, scale)
    })
}

fn set_text(cx: &mut VisualTestContext, field: &Entity<InputField>, text: &str) {
    cx.update(|window, cx| {
        field.update(cx, |field, cx| {
            field.set_text(text, window, cx);
            cx.notify();
        });
    });
    render(cx);
}

fn inset_rings(cx: &mut VisualTestContext) -> Vec<gpui::Shadow> {
    cx.update(|window, _| {
        window
            .painted_shadows()
            .into_iter()
            .filter(|shadow| shadow.inset == 1)
            .collect()
    })
}

fn assert_focus_ring(cx: &mut VisualTestContext) {
    let bounds = cx.debug_bounds("INPUT_FIELD").expect("the field");
    assert!(inset_rings(cx).is_empty(), "no ring at rest");

    cx.simulate_click(bounds.center(), Modifiers::none());
    render(cx);
    let rings = inset_rings(cx);
    assert_eq!(rings.len(), 1, "one ring after a click");
    let ring = rings[0];
    let scale = cx.update(|window, _| window.scale_factor());
    assert_eq!(ring.element_bounds.map(|value| px(value.0 / scale)), bounds);
    assert_eq!(
        ring.bounds.map(|value| px(value.0 / scale)),
        bounds.inset(px(2.))
    );
    assert_eq!(
        ring.color,
        cx.update(|_, cx| cx.theme().colors().border_focused)
    );

    cx.update(|window, cx| window.blur(cx));
    render(cx);
    assert!(inset_rings(cx).is_empty(), "no ring when blurred");
}

#[gpui::test]
fn a_field_is_28_px_high_with_radius_8_a_light_fill_and_no_outline(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, |window, cx| InputField::new(window, cx, "Name"));
    render(cx);
    let bounds = cx.debug_bounds("INPUT_FIELD").expect("the field");
    assert_eq!(bounds.size.height, px(28.));
    assert_eq!(bounds.size.width, px(400.));

    let text = cx.debug_bounds("INPUT_FIELD_TEXT").expect("the text");
    assert_eq!(text.left() - bounds.left(), px(8.));
    assert_eq!(text.top() - bounds.top(), px(4.));
    assert_eq!(text.size.height, px(20.));

    let fill = cx.update(|_, cx| ui::raised_fill(cx));
    let (quads, scale) = field_quads(cx, bounds);
    let fill_quad = quads
        .iter()
        .find(|quad| quad.background.as_solid() == Some(fill))
        .expect("the field paints its fill");
    assert_eq!(
        fill_quad.corner_radii.top_left.0 / scale,
        f32::from(GLASS_RADIUS_MEDIUM)
    );
    assert_eq!(fill_quad.background.as_solid(), Some(fill));
    assert!(
        quads
            .iter()
            .all(|quad| quad.border_widths.top.0 == 0. || quad.border_color.a == 0.),
        "the field has no visible outline at rest"
    );
}

#[gpui::test]
fn a_label_stands_4_px_above_and_an_error_4_px_below(cx: &mut TestAppContext) {
    let (field, cx) = open(cx, |window, cx| {
        InputField::new(window, cx, "Name").label("Name")
    });
    render(cx);
    let bounds = cx.debug_bounds("INPUT_FIELD").expect("the field");
    let label = cx.debug_bounds("INPUT_FIELD_LABEL").expect("the label");
    assert_eq!(bounds.top() - label.bottom(), px(4.));
    assert_eq!(bounds.size.height, px(28.));

    let error_color = cx.update(|_, cx| ui::danger_color(cx));
    field.update(cx, |field, cx| field.set_error(Some("Required"), cx));
    render(cx);
    let error = cx.debug_bounds("INPUT_FIELD_ERROR").expect("the error");
    assert_eq!(error.top() - bounds.bottom(), px(4.));
    let (quads, _) = field_quads(cx, bounds);
    let border_quad = quads
        .iter()
        .find(|quad| quad.border_widths.top.0 > 0. && quad.border_color.a > 0.)
        .expect("the field paints its error border");
    assert_eq!(border_quad.border_color, error_color.opacity(0.8));
}

#[gpui::test]
fn a_focused_field_paints_a_2_px_ring_inside_its_edge(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, |window, cx| InputField::new(window, cx, "Name"));
    render(cx);
    assert_focus_ring(cx);
}

#[gpui::test]
fn a_focused_multiline_field_paints_a_2_px_ring_inside_its_edge(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, |window, cx| {
        InputField::new(window, cx, "Message").lines(1..=3)
    });
    render(cx);
    assert_focus_ring(cx);
}

#[gpui::test]
fn the_placeholder_starts_2_px_after_the_caret(cx: &mut TestAppContext) {
    let (field, cx) = open(cx, |window, cx| InputField::new(window, cx, "Name"));
    render(cx);
    let editor = field.read_with(cx, |field, _| {
        field
            .editor()
            .as_any()
            .downcast_ref::<Entity<editor::Editor>>()
            .expect("the editor behind the field")
            .clone()
    });
    let placeholder_inset =
        cx.update(|_, cx| editor.update(cx, |editor, cx| editor.style(cx).placeholder_inset));
    assert_eq!(placeholder_inset, px(2.));
}

#[gpui::test]
fn a_multiline_field_grows_to_its_limit_and_then_scrolls(cx: &mut TestAppContext) {
    let (field, cx) = open(cx, |window, cx| {
        InputField::new(window, cx, "Message").lines(1..=3)
    });
    render(cx);
    let height = |cx: &mut VisualTestContext| {
        cx.debug_bounds("INPUT_FIELD")
            .expect("the field")
            .size
            .height
    };
    assert_eq!(height(cx), px(28.));
    let bounds = cx.debug_bounds("INPUT_FIELD").expect("the field");
    let text = cx.debug_bounds("INPUT_FIELD_TEXT").expect("the text");
    assert_eq!(text.left() - bounds.left(), px(8.));
    assert_eq!(text.top() - bounds.top(), px(4.));
    assert_eq!(text.size.height, px(20.));

    set_text(cx, &field, "one");
    assert_eq!(height(cx), px(28.));

    set_text(cx, &field, "one\ntwo");
    assert_eq!(height(cx), px(48.));

    set_text(cx, &field, "one\ntwo\nthree");
    assert_eq!(height(cx), px(68.));

    let overflow = "one\ntwo\nthree\nfour\nfive";
    set_text(cx, &field, overflow);
    assert_eq!(height(cx), px(68.));
    let text = cx.debug_bounds("INPUT_FIELD_TEXT").expect("the text");
    assert_eq!(text.size.height, px(60.));
    assert_eq!(field.read_with(cx, |field, cx| field.text(cx)), overflow);
}

#[gpui::test]
fn a_hint_stands_4_px_under_the_field_in_small_placeholder_text(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, |window, cx| {
        InputField::new(window, cx, "Optional")
            .label("Name")
            .hint("Shown in the title row.")
    });
    render(cx);
    let field = cx.debug_bounds("INPUT_FIELD").expect("the field");
    let hint = cx.debug_bounds("INPUT_FIELD_HINT").expect("the hint");
    assert_eq!(hint.top() - field.bottom(), px(4.));
    assert!(hint.size.height >= px(18.));
}

#[gpui::test]
fn the_line_range_can_change_after_creation(cx: &mut TestAppContext) {
    let (field, cx) = open(cx, |window, cx| {
        InputField::new(window, cx, "Message").lines(1..=3)
    });
    render(cx);
    let height = |cx: &mut VisualTestContext| {
        cx.debug_bounds("INPUT_FIELD")
            .expect("the field")
            .size
            .height
    };
    assert_eq!(height(cx), px(28.));
    field.update(cx, |field, cx| field.set_lines(3..=3, cx));
    render(cx);
    assert_eq!(height(cx), px(68.));
}

#[gpui::test]
fn a_light_field_paints_a_5_percent_light_fill(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, |window, cx| InputField::new(window, cx, "Name"));
    cx.update(|_, cx| {
        let mut theme = cx.theme().as_ref().clone();
        theme.appearance = theme::Appearance::Light;
        theme::GlobalTheme::update_theme(cx, std::sync::Arc::new(theme));
    });
    render(cx);
    let bounds = cx.debug_bounds("INPUT_FIELD").expect("the field");
    let fill = cx.update(|_, cx| ui::light_fill(0.05, cx));
    let (quads, _) = field_quads(cx, bounds);
    assert!(
        quads
            .iter()
            .any(|quad| quad.background.as_solid() == Some(fill)),
        "the field paints the 5 % fill in a light theme"
    );
}

#[gpui::test]
fn an_error_and_the_focus_ring_show_together(cx: &mut TestAppContext) {
    let (field, cx) = open(cx, |window, cx| InputField::new(window, cx, "Name"));
    render(cx);
    let bounds = cx.debug_bounds("INPUT_FIELD").expect("the field");
    cx.simulate_click(bounds.center(), Modifiers::none());
    render(cx);
    assert_eq!(inset_rings(cx).len(), 1, "one ring after a click");

    let error_color = cx.update(|_, cx| ui::danger_color(cx));
    field.update(cx, |field, cx| field.set_error(Some("Required"), cx));
    render(cx);
    assert_eq!(inset_rings(cx).len(), 1, "the error does not hide the ring");
    let (quads, _) = field_quads(cx, bounds);
    let border = quads
        .iter()
        .find(|quad| quad.border_widths.top.0 > 0. && quad.border_color.a > 0.)
        .expect("the error outline");
    assert_eq!(border.border_color, error_color.opacity(0.8));
}

#[gpui::test]
fn a_disabled_field_is_read_only_and_shows_disabled_text(cx: &mut TestAppContext) {
    let (field, cx) = open(cx, |window, cx| InputField::new(window, cx, "Name"));
    field.update(cx, |field, cx| field.set_disabled(true, cx));
    render(cx);
    let editor = field.read_with(cx, |field, _| {
        field
            .editor()
            .as_any()
            .downcast_ref::<Entity<editor::Editor>>()
            .expect("the editor behind the field")
            .clone()
    });
    assert!(editor.read_with(cx, |editor, cx| editor.read_only(cx)));
    let text_color = editor.update(cx, |editor, cx| editor.style(cx).text.color);
    assert_eq!(
        text_color,
        cx.update(|_, cx| cx.theme().colors().text_disabled)
    );

    let focus = field.read_with(cx, |field, cx| field.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    cx.simulate_input("x");
    assert_eq!(field.read_with(cx, |field, cx| field.text(cx)), "");
    assert!(inset_rings(cx).is_empty(), "no ring when disabled");
}
