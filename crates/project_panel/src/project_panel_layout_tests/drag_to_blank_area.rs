use gpui::{TestAppContext, VisualTestContext, point, px};
use project::FakeFs;
use serde_json::json;
use workspace::MultiWorkspace;

use super::*;
use crate::project_panel_tests::init_test;

#[gpui::test]
async fn blank_area_shows_that_a_dragged_file_lands_in_the_root(cx: &mut TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", json!({ "dir": { "nested.txt": "" } }))
        .await;
    let project = Project::test(fs, ["/root".as_ref()], cx).await;
    let window = cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
    let workspace = window
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window is open");
    let cx = &mut VisualTestContext::from_window(window.into(), cx);
    let panel = workspace.update_in(cx, |workspace, window, cx| {
        let panel = ProjectPanel::new(workspace, window, cx);
        workspace.add_panel(panel.clone(), window, cx);
        workspace.open_panel::<ProjectPanel>(window, cx);
        panel
    });
    cx.run_until_parked();
    crate::project_panel_tests::toggle_expand_dir(&panel, "root/dir", cx);
    cx.run_until_parked();

    let blank = cx
        .debug_bounds("project_panel_blank_area")
        .expect("there is space under the tree");
    let viewport = panel.read_with(cx, |panel, _| panel.scroll_handle.viewport());
    let row_height = px(24.);
    // The rows are "root", "dir" and "nested.txt".
    let file = point(
        viewport.center().x,
        viewport.top() + row_height * 2. + row_height / 2.,
    );
    let is_filled = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let fill = gpui::Background::from(row::accent_soft(cx));
            let scale = window.scale_factor();
            window.painted_quads().into_iter().any(|quad| {
                quad.background == fill
                    && quad.bounds.size.height.as_f32() / scale >= blank.size.height.as_f32() - 1.
            })
        })
    };

    cx.simulate_mouse_down(file, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(
        blank.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    cx.simulate_mouse_move(
        blank.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    assert!(is_filled(cx), "the blank area does not show the target");

    let outside = point(blank.left() - px(100.), blank.center().y);
    cx.simulate_mouse_move(outside, gpui::MouseButton::Left, gpui::Modifiers::none());
    assert!(!is_filled(cx), "the fill stays after the file left");

    cx.simulate_mouse_move(
        blank.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    assert!(is_filled(cx));
    cx.simulate_mouse_up(
        blank.center(),
        gpui::MouseButton::Left,
        gpui::Modifiers::none(),
    );
    assert!(!is_filled(cx), "the fill stays after the drop");
}
