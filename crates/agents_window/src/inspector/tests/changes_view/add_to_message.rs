use super::*;
use crate::sidebar::tests::TestWindow;
use crate::thread_view::ThreadView;

async fn open_diff_with_message_field(
    cx: &mut gpui::TestAppContext,
) -> (
    TestWindow,
    gpui::Entity<Inspector>,
    gpui::Entity<ThreadView>,
) {
    open_diff_in_style_with_message_field(DiffViewStyle::Unified, cx).await
}

async fn open_diff_in_style_with_message_field(
    style: DiffViewStyle,
    cx: &mut gpui::TestAppContext,
) -> (
    TestWindow,
    gpui::Entity<Inspector>,
    gpui::Entity<ThreadView>,
) {
    open_diff_with_message_field_files(
        style,
        cx,
        serde_json::json!({"src": {"main.rs": "alpha\nBETA\ngamma\ndelta\n"}}),
        &[(
            "/code/app/src/main.rs",
            Some("alpha\nbeta\ngamma\ndelta\n"),
            "alpha\nBETA\ngamma\ndelta\n",
        )],
    )
    .await
}

async fn open_diff_with_message_field_files(
    style: DiffViewStyle,
    cx: &mut gpui::TestAppContext,
    tree: serde_json::Value,
    changes: &[(&str, Option<&str>, &str)],
) -> (
    TestWindow,
    gpui::Entity<Inspector>,
    gpui::Entity<ThreadView>,
) {
    let mut window = TestWindow::new(cx);
    window.cx.update(|_, cx| {
        let mut settings = editor::EditorSettings::get_global(cx).clone();
        settings.diff_view_style = style;
        settings.minimum_split_diff_width = 100.;
        editor::EditorSettings::override_global(settings, cx);
    });
    let app_state = window.app_state.clone();
    let fs = app_state.fs.clone();
    window
        .cx
        .update(|_, cx| workspace::AppState::set_global(app_state, cx));
    fs.as_fake().insert_tree(ROOT, tree).await;
    window
        .cx
        .simulate_resize(gpui::size(gpui::px(1900.), gpui::px(900.)));
    let _session = window.add(ROOT, "one");
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    window.draw();
    window.click("browse-session-files");
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(400));
    window.draw();
    let view = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .view
            .clone()
    });
    let inspector = view
        .read_with(&window.cx, |view, _| view.review_panel().cloned())
        .expect("the review is open");
    let thread = window.view.read_with(&window.cx, |this, _| {
        this.active_session()
            .expect("the session is active")
            .thread
            .clone()
    });
    thread.update(&mut window.cx, |thread, cx| {
        thread.set_changed_texts(changes, cx);
    });
    window.cx.run_until_parked();
    draw(&mut window.cx);
    draw(&mut window.cx);
    (window, inspector, view)
}

fn diff_message_text(view: &gpui::Entity<ThreadView>, cx: &mut gpui::VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer().read(cx).text(cx))
}

#[gpui::test]
async fn add_to_message_sends_the_line_under_the_mouse(cx: &mut gpui::TestAppContext) {
    let (mut window, inspector, view) = open_diff_with_message_field(cx).await;
    let file = path("src/main.rs");
    click_at(&mut window.cx, "thread-composer");
    window.cx.simulate_input("please fix ");
    window.cx.run_until_parked();
    let position = position_of(&inspector, &file, 1, 1, &mut window.cx);
    draw(&mut window.cx);
    window
        .cx
        .simulate_mouse_down(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add to Message");
    click_at(&mut window.cx, "MENU_ITEM-Add to Message");
    window.cx.run_until_parked();
    let text = diff_message_text(&view, &mut window.cx);
    assert!(text.contains("please fix "), "{text}");
    assert!(text.contains("src/main.rs"), "{text}");
    assert!(text.contains('2'), "{text}");
    assert!(text.contains("BETA"), "{text}");
    assert!(!text.contains("alpha"), "{text}");
    assert!(!text.contains("gamma"), "{text}");
    assert!(!text.contains("delta"), "{text}");
}

#[gpui::test]
async fn add_to_message_sends_selected_lines_with_their_numbers(cx: &mut gpui::TestAppContext) {
    let (mut window, inspector, view) = open_diff_with_message_field(cx).await;
    let file = path("src/main.rs");
    drag_lines(&inspector, &file, 1, &file, 3, &mut window.cx);
    let position = position_of(&inspector, &file, 1, 2, &mut window.cx);
    draw(&mut window.cx);
    window
        .cx
        .simulate_mouse_down(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add to Message");
    click_at(&mut window.cx, "MENU_ITEM-Add to Message");
    window.cx.run_until_parked();
    let text = diff_message_text(&view, &mut window.cx);
    assert!(text.contains("src/main.rs"), "{text}");
    assert!(text.contains('2'), "{text}");
    assert!(text.contains('3'), "{text}");
    assert!(text.contains("BETA"), "{text}");
    assert!(text.contains("gamma"), "{text}");
    assert!(!text.contains("alpha"), "{text}");
    assert!(!text.contains("delta"), "{text}");
}

fn display_row_position(
    inspector: &gpui::Entity<Inspector>,
    text: &str,
    cx: &mut gpui::VisualTestContext,
) -> gpui::Point<gpui::Pixels> {
    let bounds = assert_bounds(cx, "inspector-changes-document");
    let rhs = rhs_editor(inspector, cx);
    rhs.update_in(cx, |rhs, window, cx| {
        let (font_id, line_height, font_size) = {
            let style = rhs.style(cx);
            (
                window.text_system().resolve_font(&style.text.font()),
                style.text.line_height_in_pixels(window.rem_size()),
                style.text.font_size.to_pixels(window.rem_size()),
            )
        };
        let snapshot = rhs.snapshot(window, cx);
        let row = (0..=snapshot.display_snapshot.max_point().row().0)
            .find(|row| {
                snapshot
                    .display_snapshot
                    .line(editor::display_map::DisplayRow(*row))
                    .as_str()
                    == text
            })
            .expect("the display line is shown");
        let display_point = editor::DisplayPoint::new(editor::display_map::DisplayRow(row), 1);
        let gutter = snapshot.gutter_dimensions(font_id, font_size, window, cx);
        let relative = rhs
            .display_to_pixel_point(display_point, &snapshot, window, cx)
            .expect("the line is visible");
        bounds.origin
            + gpui::point(gutter.width, gpui::Pixels::ZERO)
            + relative
            + gpui::point(gpui::Pixels::ZERO, line_height * 0.5)
    })
}

fn add_comment_at(
    window: &mut TestWindow,
    view: &gpui::Entity<ThreadView>,
    position: gpui::Point<gpui::Pixels>,
) -> String {
    draw(&mut window.cx);
    window
        .cx
        .simulate_mouse_down(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    window
        .cx
        .simulate_mouse_up(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    draw(&mut window.cx);
    assert_bounds(&mut window.cx, "MENU_ITEM-Add to Message");
    click_at(&mut window.cx, "MENU_ITEM-Add to Message");
    window.cx.run_until_parked();
    diff_message_text(view, &mut window.cx)
}

#[gpui::test]
async fn add_to_message_marks_a_removed_line(cx: &mut gpui::TestAppContext) {
    let (mut window, inspector, view) = open_diff_with_message_field(cx).await;
    let position = display_row_position(&inspector, "beta", &mut window.cx);
    let text = add_comment_at(&mut window, &view, position);
    assert_eq!(text, "src/main.rs:2 (removed)\nbeta");
}

#[gpui::test]
async fn add_to_message_marks_a_line_of_the_old_version_beside_the_new_one(
    cx: &mut gpui::TestAppContext,
) {
    let (mut window, inspector, view) =
        open_diff_in_style_with_message_field(DiffViewStyle::Split, cx).await;
    let position = lhs_position_of_line(&inspector, "beta", &mut window.cx);
    let text = add_comment_at(&mut window, &view, position);
    assert_eq!(text, "src/main.rs:2 (old version)\nbeta");
}

#[gpui::test]
async fn add_to_message_sends_a_selection_with_removed_and_new_lines(
    cx: &mut gpui::TestAppContext,
) {
    let (mut window, inspector, view) = open_diff_with_message_field(cx).await;
    let file = path("src/main.rs");
    drag_lines(&inspector, &file, 0, &file, 3, &mut window.cx);
    let position = position_of(&inspector, &file, 0, 1, &mut window.cx);
    let text = add_comment_at(&mut window, &view, position);
    assert!(text.contains("src/main.rs:1\nalpha"), "{text}");
    assert!(text.contains("src/main.rs:2 (removed)\nbeta"), "{text}");
    assert!(text.contains("src/main.rs:2-3\nBETA\ngamma"), "{text}");
    assert!(!text.contains("delta"), "{text}");
}

#[gpui::test]
async fn add_to_message_sends_a_selection_across_files(cx: &mut gpui::TestAppContext) {
    let (mut window, inspector, view) = open_diff_with_message_field_files(
        DiffViewStyle::Unified,
        cx,
        serde_json::json!({
            "src": {"main.rs": "alpha\nBETA\ngamma\ndelta\n"},
            "znotes.md": "# Notes\nnew\ntail\n",
        }),
        &[
            (
                "/code/app/src/main.rs",
                Some("alpha\nbeta\ngamma\ndelta\n"),
                "alpha\nBETA\ngamma\ndelta\n",
            ),
            ("/code/app/znotes.md", None, "# Notes\nnew\ntail\n"),
        ],
    )
    .await;
    let main = path("src/main.rs");
    let notes = path("znotes.md");
    drag_lines(&inspector, &main, 1, &notes, 1, &mut window.cx);
    let position = position_of(&inspector, &main, 1, 2, &mut window.cx);
    let text = add_comment_at(&mut window, &view, position);
    assert!(
        text.contains("src/main.rs:2-4\nBETA\ngamma\ndelta"),
        "{text}"
    );
    assert!(text.contains("znotes.md:1\n# Notes"), "{text}");
}
