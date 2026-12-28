use super::tests::{init_globals, init_multibuffer_test, init_test};
use super::*;
use gpui::{InteractiveElement as _, Modifiers, Render, TestAppContext, VisualTestContext};
use language::Buffer;
use unindent::Unindent as _;

struct HostedSearchBar {
    search_bar: Entity<BufferSearchBar>,
}

fn hosted_search_bar(
    host: &HostedSearchBar,
    _: &mut Window,
    _: &mut Context<'_, HostedSearchBar>,
) -> Option<Entity<BufferSearchBar>> {
    Some(host.search_bar.clone())
}

impl Render for HostedSearchBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut registrar = DivRegistrar::new(hosted_search_bar, cx);
        BufferSearchBar::register(&mut registrar);
        registrar
            .into_div()
            .id("hosted-search-bar")
            .size_full()
            .child(self.search_bar.clone())
    }
}

fn init_hosted_test(
    cx: &mut TestAppContext,
) -> (
    Entity<Editor>,
    Entity<BufferSearchBar>,
    &mut VisualTestContext,
) {
    init_globals(cx);
    let buffer = cx.new(|cx| {
        Buffer::local(
            r#"
            A regular expression (shortened as regex or regexp;[1] also referred to as
            rational expression[2][3]) is a sequence of characters that specifies a search
            pattern in text. Usually such patterns are used by string-searching algorithms
            for "find" or "find and replace" operations on strings, or for input validation.
            "#
            .unindent(),
            cx,
        )
    });
    let mut editor = None;
    let mut search_bar = None;
    let window = cx.add_window(|window, cx| {
        let default_key_bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/default-macos.json",
            cx,
        )
        .unwrap();
        cx.bind_keys(default_key_bindings);
        let editor_handle = cx.new(|cx| Editor::for_buffer(buffer.clone(), None, window, cx));
        let search_bar_handle = cx.new(|cx| {
            let mut search_bar = BufferSearchBar::new(None, window, cx);
            search_bar.set_active_pane_item(Some(&editor_handle), window, cx);
            search_bar.show(window, cx);
            search_bar
        });
        editor = Some(editor_handle);
        search_bar = Some(search_bar_handle.clone());
        HostedSearchBar {
            search_bar: search_bar_handle,
        }
    });
    let search_bar = search_bar.unwrap();
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    (editor.unwrap(), search_bar, cx)
}

fn draw_until_layout_settles(cx: &mut VisualTestContext) {
    for _ in 0..6 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        let scheduled = cx.update(|window, cx| window.simulate_next_frame(cx));
        if scheduled == 0 {
            break;
        }
    }
}

#[gpui::test]
async fn the_find_bar_uses_two_rows_below_560_px(cx: &mut TestAppContext) {
    let (_, search_bar, cx) = init_test(cx);
    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("us", None, true, window, cx)
        })
        .await
        .unwrap();
    search_bar.update_in(cx, |search_bar, window, cx| {
        search_bar.toggle_replace(&ToggleReplace, window, cx)
    });

    for width in [360., 559., 560., 1200.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(600.)));
        draw_until_layout_settles(cx);
        let field = cx
            .debug_bounds("buffer-search-query")
            .expect("query field is drawn");
        let nav = cx
            .debug_bounds("ICON-ChevronLeft")
            .expect("navigation is drawn");
        let close = cx.debug_bounds("ICON-Close").expect("close is drawn");
        let replace_field = cx
            .debug_bounds("INPUT_FIELD")
            .expect("replace field is drawn");
        if width < 560. {
            assert!(
                nav.top() >= field.bottom(),
                "at {width} px the other buttons and the count take a row of their own: field {field:?}, nav {nav:?}"
            );
            assert!(
                close.top() < nav.top(),
                "at {width} px replace and close stay beside the field"
            );
            assert_eq!(
                replace_field.size.width, field.size.width,
                "at {width} px both fields stay equally wide"
            );
        } else {
            assert!(
                nav.top() < field.bottom(),
                "from 560 px the buttons stay beside the field: at {width} px field {field:?}, nav {nav:?}"
            );
        }
        assert!(field.left() >= gpui::px(0.));
        assert!(
            close.right() <= gpui::px(width),
            "at {width} px the close button stays inside the bar"
        );
        assert!(
            replace_field.right() <= gpui::px(width),
            "at {width} px the replace field stays inside the bar"
        );
    }
}

#[gpui::test]
async fn select_all_matches_is_disabled_without_a_match(cx: &mut TestAppContext) {
    let (editor, search_bar, cx) = init_hosted_test(cx);
    draw_until_layout_settles(cx);
    cx.update(|window, cx| window.focus(&editor.focus_handle(cx), cx));

    let select_all = cx
        .debug_bounds("ICON-SelectAll")
        .expect("Select All Matches is drawn");
    cx.simulate_click(select_all.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.update(|window, cx| editor.read(cx).is_focused(window)),
        "a disabled Select All Matches leaves the focus where it was"
    );

    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("us", None, true, window, cx)
        })
        .await
        .unwrap();
    search_bar.update_in(cx, |search_bar, window, cx| {
        let handle = search_bar.query_editor.focus_handle(cx);
        window.focus(&handle, cx);
        search_bar.activate_current_match(window, cx);
    });
    draw_until_layout_settles(cx);
    cx.update(|window, cx| window.focus(&editor.focus_handle(cx), cx));
    let select_all = cx
        .debug_bounds("ICON-SelectAll")
        .expect("Select All Matches is drawn");
    cx.simulate_click(select_all.center(), Modifiers::none());
    cx.run_until_parked();
    let selection_count = cx.update(|_, cx| {
        editor.update(cx, |editor, cx| {
            editor
                .selections
                .display_ranges(&editor.display_snapshot(cx))
                .len()
        })
    });
    assert_eq!(
        selection_count, 2,
        "with matches the button is enabled and selects every match"
    );
}

#[gpui::test]
async fn a_wrong_expression_puts_its_reason_under_the_text_of_the_field(cx: &mut TestAppContext) {
    let (_, search_bar, cx) = init_test(cx);
    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("(", Some(SearchOptions::REGEX), true, window, cx)
        })
        .await
        .unwrap();
    draw_until_layout_settles(cx);
    let field = cx
        .debug_bounds("buffer-search-query")
        .expect("query field is drawn");
    let error = cx
        .debug_bounds("buffer-search-error")
        .expect("the reason is drawn");
    assert_eq!(
        error.left() - field.left(),
        gpui::px(8.),
        "without a button before the field the reason starts at its text"
    );
    assert!(
        error.top() >= field.bottom(),
        "the reason stands below the row"
    );
}

#[gpui::test]
async fn a_wrong_expression_with_a_collapse_button_starts_at_the_text(cx: &mut TestAppContext) {
    let (_, search_bar, cx) = init_multibuffer_test(cx);
    search_bar
        .update_in(cx, |search_bar, window, cx| {
            search_bar.search("(", Some(SearchOptions::REGEX), true, window, cx)
        })
        .await
        .unwrap();
    draw_until_layout_settles(cx);
    let field = cx
        .debug_bounds("buffer-search-query")
        .expect("query field is drawn");
    assert!(
        field.left() > gpui::px(0.),
        "the collapse button comes before the field"
    );
    let error = cx
        .debug_bounds("buffer-search-error")
        .expect("the reason is drawn");
    assert_eq!(
        error.left() - field.left(),
        gpui::px(8.),
        "the reason starts at the text of the field, not at the edge of the bar"
    );
}
