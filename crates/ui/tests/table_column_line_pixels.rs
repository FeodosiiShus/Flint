#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use std::sync::Arc;

use gpui::{
    AppContext as _, Context, Modifiers, Pixels, Render, TestAppContext, VisualTestContext, Window,
    div, point, px,
};
use settings::SettingsStore;
use ui::TableInteractionState;
use ui::{ColumnWidthConfig, RedistributableColumnsState, Table, TableResizeBehavior, prelude::*};

const WIDTH: Pixels = px(400.);

struct TableView(
    gpui::Entity<RedistributableColumnsState>,
    gpui::Entity<TableInteractionState>,
);

impl Render for TableView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let cell = |selector: &'static str| div().size_4().debug_selector(|| selector.into());
        div().size_full().child(
            Table::new(2)
                .interactable(&self.1)
                .width_config(ColumnWidthConfig::Redistributable {
                    columns_state: self.0.clone(),
                    table_width: Some(WIDTH.into()),
                })
                .row(vec![cell("CELL-0"), cell("CELL-1")]),
        )
    }
}

/// The colour on the line between the columns and 4 px left of it.
fn line_and_ground(cx: &mut VisualTestContext) -> ([u8; 4], [u8; 4]) {
    let cell = cx.debug_bounds("CELL-1").expect("the cell is painted");
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let image = window
            .render_to_image()
            .expect("the headless renderer captures the window");
        let scale = window.scale_factor();
        let pixel = |x: Pixels| {
            let x = (f32::from(x) * scale) as u32;
            let y = (f32::from(cell.center().y) * scale) as u32;
            image.get_pixel(x, y).0
        };
        let line = cell.left() - px(8.);
        (pixel(line), pixel(line - px(4.)))
    })
}

#[test]
fn a_table_shows_a_column_line_only_under_the_mouse() {
    let mut cx = TestAppContext::build_with_headless_renderer(
        gpui::TestDispatcher::new(0),
        None,
        Arc::new(gpui::NoopTextSystem::new()),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let columns = cx.new(|_| {
        RedistributableColumnsState::new(
            2,
            vec![gpui::relative(0.5), gpui::relative(0.5)],
            vec![TableResizeBehavior::Resizable; 2],
        )
    });
    let interaction = cx.new(|cx| TableInteractionState::new(cx));
    let (_, cx) = cx.add_window_view(|_, _| TableView(columns, interaction));
    cx.run_until_parked();

    let (line, ground) = line_and_ground(cx);
    assert_eq!(line, ground, "no line while nobody points at it");

    let cell = cx.debug_bounds("CELL-1").expect("the cell is painted");
    cx.simulate_mouse_move(
        point(cell.left() - px(8.), cell.center().y),
        None,
        Modifiers::none(),
    );
    cx.run_until_parked();
    let (line, ground) = line_and_ground(cx);
    assert_ne!(line, ground, "the line shows under the mouse");
}
