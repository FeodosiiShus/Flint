#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{
    AnyElement, App, AppContext as _, Context, DefiniteLength, Div, Entity, IntoElement, Modifiers,
    MouseButton, ParentElement, Pixels, Render, Styled, TestAppContext, VisualTestContext, Window,
    div, point, px,
};
use settings::SettingsStore;
use ui::{
    ColumnWidthConfig, RedistributableColumnsState, Table, TableInteractionState,
    TableResizeBehavior, prelude::*,
};

const SCALE: f32 = 2.;
const WIDTH: Pixels = px(1000.);
const FIRST_COLUMN: f32 = 0.25;
const CELL_PADDING: Pixels = px(8.);
const DRAG_DISTANCE: Pixels = px(40.);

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
fn left_of(cx: &mut VisualTestContext, selector: &'static str) -> Pixels {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is painted"))
        .left()
}

fn columns_table(
    state: Entity<RedistributableColumnsState>,
    interaction_state: Entity<TableInteractionState>,
) -> AnyElement {
    Table::new(2)
        .interactable(&interaction_state)
        .width_config(ColumnWidthConfig::Redistributable {
            columns_state: state,
            table_width: Some(WIDTH.into()),
        })
        .header(vec![tagged("HEAD-0"), tagged("HEAD-1")])
        .row(vec![tagged("ROW-0"), tagged("ROW-1")])
        .into_any_element()
}

fn open_columns(cx: &mut TestAppContext) -> &mut VisualTestContext {
    // The states must outlive a frame: the ids of the table's elements come from them.
    let entities = std::cell::OnceCell::new();
    open(cx, move |_, cx| {
        let (state, interaction_state) = entities.get_or_init(|| {
            let state = cx.new(|_| {
                RedistributableColumnsState::new(
                    2,
                    vec![
                        DefiniteLength::Fraction(FIRST_COLUMN),
                        DefiniteLength::Fraction(1.0 - FIRST_COLUMN),
                    ],
                    vec![TableResizeBehavior::Resizable; 2],
                )
            });
            (state, cx.new(|cx| TableInteractionState::new(cx)))
        });
        columns_table(state.clone(), interaction_state.clone())
    })
}

fn line_start(cx: &mut VisualTestContext) -> (gpui::Point<Pixels>, Pixels) {
    let cell = cx
        .debug_bounds("ROW-1")
        .expect("the second column cell is painted");
    let line_x = cell.left() - CELL_PADDING;
    (point(line_x, cell.center().y), line_x)
}

#[gpui::test]
fn cell_content_stands_one_cell_padding_beside_the_edge_and_the_line(cx: &mut TestAppContext) {
    let cx = open_columns(cx);
    let line = WIDTH * FIRST_COLUMN;
    for row in ["HEAD", "ROW"] {
        let first = if row == "HEAD" { "HEAD-0" } else { "ROW-0" };
        let second = if row == "HEAD" { "HEAD-1" } else { "ROW-1" };
        assert_eq!(left_of(cx, first), CELL_PADDING);
        assert!((left_of(cx, second) - (line + CELL_PADDING)).abs() <= px(0.05));
    }
}

#[gpui::test]
fn grabbing_a_column_line_without_moving_keeps_the_column_in_place(cx: &mut TestAppContext) {
    let cx = open_columns(cx);
    let (start, line_x) = line_start(cx);
    let modifiers = Modifiers::none();

    cx.simulate_mouse_move(start, None, modifiers);
    cx.simulate_mouse_down(start, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(
        start + point(px(0.), px(3.)),
        Some(MouseButton::Left),
        modifiers,
    );
    cx.simulate_mouse_move(
        start + point(px(0.), px(6.)),
        Some(MouseButton::Left),
        modifiers,
    );
    redraw(cx);
    assert!(
        (left_of(cx, "ROW-1") - (line_x + CELL_PADDING)).abs() <= px(0.05),
        "grabbing the line without moving the pointer moved the column"
    );
    cx.simulate_mouse_up(start + point(px(0.), px(6.)), MouseButton::Left, modifiers);
}

#[gpui::test]
fn moving_a_column_line_by_40_px_moves_the_column_by_40_px(cx: &mut TestAppContext) {
    let cx = open_columns(cx);
    let (start, line_x) = line_start(cx);
    let modifiers = Modifiers::none();
    let moved = start + point(DRAG_DISTANCE, px(6.));

    cx.simulate_mouse_move(start, None, modifiers);
    cx.simulate_mouse_down(start, MouseButton::Left, modifiers);
    cx.simulate_mouse_move(
        start + point(px(0.), px(3.)),
        Some(MouseButton::Left),
        modifiers,
    );
    cx.simulate_mouse_move(
        start + point(px(0.), px(6.)),
        Some(MouseButton::Left),
        modifiers,
    );
    cx.simulate_mouse_move(moved, Some(MouseButton::Left), modifiers);
    redraw(cx);
    assert!(
        (left_of(cx, "ROW-1") - (line_x + CELL_PADDING + DRAG_DISTANCE)).abs() <= px(0.05),
        "moving the pointer 40 px did not move the column by 40 px"
    );
    cx.simulate_mouse_up(moved, MouseButton::Left, modifiers);
    redraw(cx);
    assert!(
        (left_of(cx, "ROW-1") - (line_x + CELL_PADDING + DRAG_DISTANCE)).abs() <= px(0.05),
        "releasing the pointer moved the column"
    );
}
