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
use ui::{Banner, ButtonLink, prelude::*};

struct LinkBanner {
    width: Option<Pixels>,
}

impl Render for LinkBanner {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            h_flex().items_start().child(
                div()
                    .when_some(self.width, |this, width| this.w(width))
                    .debug_selector(|| "BANNER".into())
                    .child(
                        Banner::new()
                            .child(Label::new("Your settings are out of date"))
                            .action_slot(ButtonLink::action("update", "Update", |_, _, _| {})),
                    ),
            ),
        )
    }
}

fn the_link_stays_in_the_banner(width: Option<Pixels>, cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let (_, cx) = cx.add_window_view(move |_, _| LinkBanner { width });
    cx.run_until_parked();
    let banner = cx.debug_bounds("BANNER").expect("the banner is painted");
    let action = cx
        .debug_bounds("BANNER_ACTION")
        .expect("the action is painted");
    assert!(action.size.width > px(20.), "{action:?}");
    assert!(action.right() <= banner.right(), "{action:?} in {banner:?}");
}

#[gpui::test]
fn a_link_stays_inside_a_banner_of_a_given_width(cx: &mut TestAppContext) {
    the_link_stays_in_the_banner(Some(px(400.)), cx);
}

#[gpui::test]
fn a_link_stays_inside_a_banner_as_wide_as_its_content(cx: &mut TestAppContext) {
    the_link_stays_in_the_banner(None, cx);
}
