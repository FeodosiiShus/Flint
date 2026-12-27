use std::sync::Arc;

use extension::ExtensionHostProxy;
use extension_host::RELOAD_DEBOUNCE_DURATION;
use fs::Fs as _;
use gpui::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, point};
use project::Project;
use serde_json::json;
use util::path;
use workspace::{AppState, Workspace};

use crate::ExtensionsPage;

const THEME_CARD: &str = "extension-card-Night Theme";
const LANGUAGE_CARD: &str = "extension-card-Pascal";
const DEV_CARD: &str = "extension-card-Workshop";

#[gpui::test]
async fn typing_in_the_search_field_filters_the_cards(cx: &mut TestAppContext) {
    let cx = open_extensions_page(cx).await;
    assert_cards(cx, &[THEME_CARD, LANGUAGE_CARD, DEV_CARD]);

    cx.simulate_input("pasc");
    cx.run_until_parked();
    assert_cards(cx, &[LANGUAGE_CARD]);

    cx.simulate_input("qqq");
    cx.run_until_parked();
    assert_cards(cx, &[]);
    assert!(cx.debug_bounds("extensions-empty-state").is_some());
}

#[gpui::test]
async fn the_installed_filter_hides_dev_extensions(cx: &mut TestAppContext) {
    let cx = open_extensions_page(cx).await;
    let toggle = bounds(cx, "extensions-filter-toggle");

    click_at_share(cx, toggle, 0.75);
    assert_cards(cx, &[THEME_CARD, LANGUAGE_CARD]);

    click_at_share(cx, toggle, 0.25);
    assert_cards(cx, &[THEME_CARD, LANGUAGE_CARD, DEV_CARD]);
}

#[gpui::test]
async fn a_category_shows_only_its_extensions(cx: &mut TestAppContext) {
    let cx = open_extensions_page(cx).await;

    click(cx, "extensions-category-Themes");
    assert_cards(cx, &[THEME_CARD]);

    click(cx, "extensions-category-All");
    assert_cards(cx, &[THEME_CARD, LANGUAGE_CARD, DEV_CARD]);
}

#[gpui::test]
async fn hovering_the_controls_moves_nothing(cx: &mut TestAppContext) {
    let cx = open_extensions_page(cx).await;
    let watched = [
        "extensions-search",
        "extensions-filter-toggle",
        "extensions-install-dev",
        "extensions-category-Themes",
        "extensions-category-Languages",
        THEME_CARD,
        LANGUAGE_CARD,
    ];
    let at_rest = watched.map(|selector| bounds(cx, selector));

    for hovered in at_rest {
        cx.simulate_mouse_move(hovered.center(), None, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(watched.map(|selector| bounds(cx, selector)), at_rest);
    }
}

fn assert_cards(cx: &mut VisualTestContext, shown: &[&str]) {
    for card in [THEME_CARD, LANGUAGE_CARD, DEV_CARD] {
        assert_eq!(
            cx.debug_bounds(selector(card)).is_some(),
            shown.contains(&card),
            "{card}"
        );
    }
}

fn selector(name: &str) -> &'static str {
    Box::leak(name.to_owned().into_boxed_str())
}

fn bounds(cx: &mut VisualTestContext, name: &str) -> Bounds<Pixels> {
    cx.debug_bounds(selector(name))
        .unwrap_or_else(|| panic!("{name} is not on the page"))
}

fn click(cx: &mut VisualTestContext, name: &str) {
    let target = bounds(cx, name);
    cx.simulate_click(target.center(), Modifiers::none());
    cx.run_until_parked();
}

fn click_at_share(cx: &mut VisualTestContext, target: Bounds<Pixels>, share: f32) {
    let position = point(
        target.origin.x + target.size.width * share,
        target.center().y,
    );
    cx.simulate_click(position, Modifiers::none());
    cx.run_until_parked();
}

async fn open_extensions_page(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let app_state = cx.update(|cx| {
        let app_state = AppState::test(cx);
        AppState::set_global(app_state.clone(), cx);
        cx.set_global(db::AppDatabase::test_new());
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        editor::init(cx);
        extension::init(cx);
        extension_host::init(
            Arc::new(ExtensionHostProxy::new()),
            app_state.fs.clone(),
            app_state.client.clone(),
            app_state.node_runtime.clone(),
            cx,
        );
        crate::init(cx);
        app_state
    });
    let fs = app_state.fs.as_fake();
    let installed = paths::extensions_dir().join("installed");
    fs.insert_tree(
        &installed,
        json!({
            "night": {
                "extension.toml": manifest("night", "Night Theme"),
                "themes": { "night.json": r#"{"name":"Night","author":"Sample","themes":[]}"# },
            },
            "pascal": {
                "extension.toml": manifest("pascal", "Pascal"),
                "languages": { "pascal": {
                    "config.toml": "name = \"Pascal\"\npath_suffixes = [\"pas\"]\n",
                } },
            },
        }),
    )
    .await;
    fs.insert_tree(
        path!("/workshop"),
        json!({ "extension.toml": manifest("workshop", "Workshop") }),
    )
    .await;
    fs.create_symlink(&installed.join("workshop"), path!("/workshop").into())
        .await
        .expect("the dev extension should be linked");
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    cx.run_until_parked();

    let project = Project::test(app_state.fs.clone(), [], cx).await;
    let (workspace, cx) = cx
        .add_window_view(|window, cx| Workspace::new(None, project, app_state.clone(), window, cx));
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        let page = ExtensionsPage::new(None, None, window, cx);
        workspace.add_item_to_active_pane(Box::new(page), None, true, window, cx);
    });
    cx.run_until_parked();
    cx
}

fn manifest(id: &str, name: &str) -> String {
    format!("id = \"{id}\"\nname = \"{name}\"\nversion = \"0.1.0\"\nschema_version = 1\n")
}
