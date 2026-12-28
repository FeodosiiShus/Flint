use super::*;

#[gpui::test]
async fn a_narrow_composer_cuts_the_model_name_before_the_short_options(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let option = |id: &str, category: &str, name: &str| {
        json!({"id": id, "name": id, "category": category, "type": "select",
            "currentValue": "first",
            "options": [{"value": "first", "name": name}, {"value": "other", "name": "Other"}]})
    };
    let options = json!([
        option("model", "model", "Default (recommended) with a long name"),
        option("mode", "mode", "Auto"),
        option("tier", "other", "Off"),
        option("effort", "thought_level", "Default"),
    ]);
    let launcher = agent(json!([]), options);
    let (_view, cx) = open(Harness::Codex, &launcher, &app_state, cx);
    let widths = |cx: &mut VisualTestContext| {
        draw(cx);
        draw(cx);
        [
            "thread-option-mode",
            "thread-option-tier",
            "thread-option-effort",
        ]
        .map(|selector| assert_bounds(cx, selector).size.width)
    };
    cx.simulate_resize(gpui::size(px(1100.), px(700.)));
    let wide = widths(cx);

    cx.simulate_resize(gpui::size(px(440.), px(700.)));
    assert_eq!(widths(cx), wide, "the short names are not cut");
    let composer = assert_bounds(cx, "thread-composer");
    for selector in ["thread-model-picker", "thread-option-effort"] {
        let option = assert_bounds(cx, selector);
        assert!(option.right() <= composer.right(), "{selector}: {option:?}");
    }
}
