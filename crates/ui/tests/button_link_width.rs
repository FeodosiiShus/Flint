#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use gpui::{Context, Render, TestAppContext, Window, div, px};
use settings::SettingsStore;
use ui::{ButtonLink, prelude::*};

struct Row {
    at_the_end: bool,
}

impl Render for Row {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let link = ButtonLink::action("details", "Show Details", |_, _, _| {});
        let row = h_flex()
            .w(px(400.))
            .px(px(8.))
            .debug_selector(|| "ROW".into())
            .child(div().child(Label::new("Merge")));
        let row = if self.at_the_end {
            row.child(h_flex().ml_auto().flex_none().child(link))
        } else {
            row.child(link)
        };
        div().size_full().child(row)
    }
}

fn the_link_has_the_width_of_its_words(at_the_end: bool, cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_, cx) = cx.add_window_view(move |_, _| Row { at_the_end });
    cx.run_until_parked();
    let row = cx.debug_bounds("ROW").expect("the row is painted");
    let link = cx.debug_bounds("BUTTON_LINK").expect("the link is painted");
    assert!(link.size.width > px(60.), "{link:?}");
    assert!(link.right() <= row.right() - px(8.), "{link:?} in {row:?}");
    assert!(link.left() >= row.left(), "{link:?} in {row:?}");
    if at_the_end {
        assert_eq!(link.right(), row.right() - px(8.));
    }
}

#[gpui::test]
fn a_link_in_a_row_is_as_wide_as_its_words(cx: &mut TestAppContext) {
    the_link_has_the_width_of_its_words(false, cx);
}

#[gpui::test]
fn a_link_at_the_end_of_a_row_is_as_wide_as_its_words(cx: &mut TestAppContext) {
    the_link_has_the_width_of_its_words(true, cx);
}
