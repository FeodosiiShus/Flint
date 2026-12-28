//! Checks tables and the row of tabs against `design/elements.md`.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, DefiniteLength, Div, IntoElement, Modifiers,
    ParentElement, Pixels, Quad, Render, Styled, TestAppContext, VisualTestContext, Window, div,
    px,
};
use settings::SettingsStore;
use ui::{
    ColumnWidthConfig, PillTab, RedistributableColumnsState, TabBar, Table, TableResizeBehavior,
    prelude::*,
};

const SCALE: f32 = 2.;
const WIDTH: Pixels = px(300.);
const ROW_HEIGHT: Pixels = px(28.);

type Build = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct View(Build);

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child((self.0)(window, cx))
    }
}

fn open(
    cx: &mut TestAppContext,
    build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_, cx) = cx.add_window_view(move |_, _| View(Box::new(build)));
    cx.simulate_scale_factor_change(SCALE);
    redraw(cx);
    cx
}

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn tagged(selector: &'static str) -> Div {
    div().size_4().debug_selector(|| selector.into())
}

#[track_caller]
fn bounds_of(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"))
}

fn snapped_to_device_pixel(value: f32) -> f32 {
    (value * SCALE).round() / SCALE
}

fn has_line(quad: &Quad) -> bool {
    let widths = &quad.border_widths;
    let is_wide = [widths.top, widths.right, widths.bottom, widths.left]
        .iter()
        .any(|width| width.0 > 0.);
    is_wide && !quad.border_color.is_transparent()
}

/// GPUI may paint the outline of one element in several clipped parts.
fn lines(cx: &mut VisualTestContext) -> Vec<Quad> {
    let mut quads = cx.update(|window, _| window.painted_quads());
    quads.retain(has_line);
    quads.dedup_by_key(|quad| quad.bounds);
    quads
}

fn table(_: &mut Window, _: &mut App) -> AnyElement {
    Table::new(2)
        .width(WIDTH)
        .header(vec![tagged("HEADING"), div()])
        .row(vec![tagged("FIRST"), div()])
        .row(vec![tagged("SECOND"), div()])
        .row(vec![tagged("THIRD"), div()])
        .into_any_element()
}

#[gpui::test]
fn the_rows_of_a_table_are_28_px_high(cx: &mut TestAppContext) {
    let cx = open(cx, table);
    let mut middle = bounds_of(cx, "HEADING").center().y;
    for selector in ["FIRST", "SECOND", "THIRD"] {
        let next = bounds_of(cx, selector).center().y;
        // The line under the heading moves its content up by half a pixel.
        assert!(
            (next - middle - ROW_HEIGHT).abs() <= px(0.5),
            "{selector} is {:?} below the row before it",
            next - middle
        );
        middle = next;
    }
}

#[gpui::test]
fn a_table_has_one_line_and_it_is_under_the_heading(cx: &mut TestAppContext) {
    let cx = open(cx, table);
    let separator = cx.update(|_, cx| ui::separator_color(cx));
    let painted = lines(cx);
    assert_eq!(painted.len(), 1, "{painted:?}");
    assert_eq!(painted[0].border_color, separator);
    let line = painted[0].bounds.bottom();
    assert!(line > bounds_of(cx, "HEADING").bottom().scale(SCALE));
    assert!(line < bounds_of(cx, "FIRST").top().scale(SCALE));
}

#[gpui::test]
fn the_mouse_fills_a_row_of_a_table_and_moves_nothing(cx: &mut TestAppContext) {
    let cx = open(cx, table);
    let hover = cx.update(|_, cx| ui::window_fills(cx).hover);
    let second = bounds_of(cx, "SECOND");
    let fills = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.painted_quads())
            .into_iter()
            .filter(|quad| quad.background == hover.into())
            .collect::<Vec<_>>()
    };
    assert_eq!(fills(cx).len(), 0);
    cx.simulate_mouse_move(second.center(), None, Modifiers::none());
    redraw(cx);
    let painted = fills(cx);
    assert_eq!(painted.len(), 1, "{painted:?}");
    assert_eq!(painted[0].bounds.size.height, ROW_HEIGHT.scale(SCALE));
    assert!(painted[0].bounds.contains(&second.center().scale(SCALE)));
    assert_eq!(bounds_of(cx, "SECOND"), second);
}

#[gpui::test]
fn fractions_of_redistributable_columns_share_what_fixed_widths_leave(cx: &mut TestAppContext) {
    const FIXED: [f32; 3] = [112., 80., 38.];
    let cell = |index: usize| {
        let selector = match index {
            0 => "CELL-0",
            1 => "CELL-1",
            2 => "CELL-2",
            3 => "CELL-3",
            4 => "CELL-4",
            _ => "CELL-5",
        };
        div()
            .w_full()
            .h(px(16.))
            .debug_selector(move || selector.into())
    };
    for width in [640., 1000., 1600.] {
        {
            let view = open(cx, move |_, cx| {
                let state = cx.new(|_| {
                    RedistributableColumnsState::new(
                        6,
                        vec![
                            DefiniteLength::Fraction(1. / 3.),
                            DefiniteLength::Fraction(1. / 3.),
                            DefiniteLength::Absolute(AbsoluteLength::Pixels(px(FIXED[0]))),
                            DefiniteLength::Fraction(1. / 3.),
                            DefiniteLength::Absolute(AbsoluteLength::Pixels(px(FIXED[1]))),
                            DefiniteLength::Absolute(AbsoluteLength::Pixels(px(FIXED[2]))),
                        ],
                        vec![TableResizeBehavior::Resizable; 6],
                    )
                });
                Table::new(6)
                    .width_config(ColumnWidthConfig::Redistributable {
                        columns_state: state,
                        table_width: Some(px(width).into()),
                    })
                    .header((0..6).map(cell).collect::<Vec<_>>())
                    .into_any_element()
            });
            let remaining = width - FIXED[0] - FIXED[1] - FIXED[2];
            let fraction = remaining / 3.;
            let expected = [fraction, fraction, FIXED[0], fraction, FIXED[1], FIXED[2]];
            let mut column_left = 0.;
            for (index, expected_width) in expected.into_iter().enumerate() {
                let selector = match index {
                    0 => "CELL-0",
                    1 => "CELL-1",
                    2 => "CELL-2",
                    3 => "CELL-3",
                    4 => "CELL-4",
                    _ => "CELL-5",
                };
                let content_left = snapped_to_device_pixel(column_left + 8.);
                let content_right = snapped_to_device_pixel(column_left + expected_width - 8.);
                let measured = bounds_of(view, selector).size.width;
                let expected = px(content_right - content_left);
                assert!(
                    (measured - expected).abs() <= px(0.05),
                    "column {index} at {width} px: {measured:?}, expected {expected:?}"
                );
                column_left += expected_width;
            }
            assert_eq!(
                bounds_of(view, "CELL-5").right(),
                px(width - 8.),
                "the last column ends one cell padding before the edge of the table"
            );
        }
    }
}

#[gpui::test]
fn the_row_of_tabs_is_40_px_high_without_a_line(cx: &mut TestAppContext) {
    let cx = open(cx, |_, _| {
        div()
            .w(WIDTH)
            .debug_selector(|| "BAR".into())
            .child(
                TabBar::new("tabs")
                    .start_child(tagged("START"))
                    .child(PillTab::new("open").toggle_state(true).child(tagged("TAB")))
                    .end_child(tagged("END")),
            )
            .into_any_element()
    });
    let bar = bounds_of(cx, "BAR");
    assert_eq!(bar.size.height, px(40.));
    for selector in ["START", "TAB", "END"] {
        assert_eq!(
            bounds_of(cx, selector).center().y,
            bar.center().y,
            "{selector}"
        );
    }
    let painted = lines(cx);
    assert_eq!(painted.len(), 0, "{painted:?}");
}
