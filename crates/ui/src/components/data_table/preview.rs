use component::{Component, ComponentScope, ExampleState, example_group, single_example};

use super::Table;
use crate::{Indicator, prelude::*};

fn status(color: Color, text: &'static str) -> AnyElement {
    h_flex()
        .gap_1p5()
        .child(Indicator::dot().color(color))
        .child(text)
        .into_any_element()
}

fn table() -> Table {
    Table::new(3)
        .width(px(400.))
        .header(vec!["Name", "Branch", "Status"])
        .row(vec![
            "web-app".into_any_element(),
            "main".into_any_element(),
            status(Color::Success, "Ready"),
        ])
        .row(vec![
            "http-servers".into_any_element(),
            "fix-login".into_any_element(),
            status(Color::Warning, "2 warnings"),
        ])
        .row(vec![
            "docs".into_any_element(),
            "css-modules".into_any_element(),
            status(Color::Error, "Failed"),
        ])
}

impl Component for Table {
    fn scope() -> ComponentScope {
        ComponentScope::Layout
    }

    fn description() -> &'static str {
        "Data in rows and columns. Rows of 28 px, a line only under the heading."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        example_group(vec![
            single_example("At rest", table().into_any_element()),
            // The mouse goes to the middle of the table, which is a row.
            single_example("Mouse over a row", table().into_any_element())
                .state(ExampleState::Hovered),
            single_example("Striped", table().striped().into_any_element()),
        ])
        .vertical()
        .into_any_element()
    }
}
