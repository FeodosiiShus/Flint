use super::*;
use crate::WindowTitleContext;
use gpui::{ResizeEdge, Tiling, point, px, size};

#[gpui::test]
async fn notifications_stay_inside_the_window_and_clear_all_dismisses_them(
    cx: &mut gpui::TestAppContext,
) {
    crate::tests::init_test(cx);
    let fs = fs::FakeFs::new(cx.executor());
    let project = project::Project::test(fs, ["root".as_ref()], cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| crate::Workspace::test_new(project, window, cx));
    workspace.update(cx, |workspace, cx| {
        for index in 0..40 {
            workspace.show_notification(
                NotificationId::named(format!("overflow-{index}").into()),
                cx,
                |cx| {
                    cx.new(|cx| {
                        crate::MessageNotification::new(
                            "A notification that takes room in the stack",
                            cx,
                        )
                    })
                },
            );
        }
    });
    cx.run_until_parked();
    cx.run_until_parked();
    let stack = cx
        .debug_bounds("notification_stack")
        .expect("the stack is drawn");
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(
        stack.top() >= gpui::px(0.),
        "the stack runs out at the top: {stack:?}"
    );
    assert!(
        stack.bottom() <= viewport.height,
        "the stack runs past the window: {stack:?}"
    );
    let clear_all = cx
        .debug_bounds("clear-all-notifications")
        .expect("Clear All is shown");
    cx.simulate_click(clear_all.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.notification_ids().is_empty());
    });
}

#[test]
fn a_window_title_keeps_what_is_not_a_variable() {
    let context = WindowTitleContext {
        project_name: "project".to_string(),
        branch: Some("${projectName}".to_string()),
        app_name: "Flint",
        ..Default::default()
    };
    for (template, separator, expected) in [
        ("price $5 a{b}c", " - ", "price $5 a{b}c"),
        ("literal ${", " - ", "literal ${"),
        ("${projectName}${", " - ", "project${"),
        ("app:${appName}!", " - ", "app:Flint!"),
        ("${branch}", " - ", "${projectName}"),
        ("x${separator}y", " / ", "x / y"),
        ("${projectName}${separator}${appName}", "", "projectFlint"),
    ] {
        assert_eq!(
            render_window_title_format(template, separator, &context),
            expected,
            "{template:?}"
        );
    }
}

#[test]
fn window_position_and_size_variables_take_two_whole_numbers() {
    for (value, expected) in [
        ("800,600", Some((800., 600.))),
        ("007,009", Some((7., 9.))),
        ("10,20,30", Some((10., 20.))),
        ("10,", None),
        (",10", None),
        ("10", None),
        ("", None),
        ("-1,2", None),
        ("1.5,2", None),
        ("1, 2", None),
        ("1;2", None),
    ] {
        assert_eq!(
            parse_pixel_position_env_var(value),
            expected.map(|(x, y)| point(px(x), px(y))),
            "{value:?}"
        );
        assert_eq!(
            parse_pixel_size_env_var(value),
            expected.map(|(width, height)| size(px(width), px(height))),
            "{value:?}"
        );
    }
}

#[test]
fn a_window_without_decorations_is_resized_at_its_edges_and_corners() {
    use ResizeEdge::*;
    let free = Tiling::default();
    let tiled = |top, bottom, left, right| Tiling {
        top,
        bottom,
        left,
        right,
    };
    for (x, y, tiling, expected) in [
        (200., 150., free, None),
        (15., 15., free, None),
        (0., 0., free, Some(TopLeft)),
        (399., 0., free, Some(TopRight)),
        (0., 299., free, Some(BottomLeft)),
        (399., 299., free, Some(BottomRight)),
        (200., 9., free, Some(Top)),
        (200., 10., free, None),
        (200., 291., free, Some(Bottom)),
        (200., 290., free, None),
        (9., 150., free, Some(Left)),
        (10., 150., free, None),
        (391., 150., free, Some(Right)),
        (390., 150., free, None),
        (200., 0., tiled(true, false, false, false), None),
        (0., 0., tiled(true, false, false, false), Some(Left)),
        (200., 299., tiled(false, true, false, false), None),
        (0., 150., tiled(false, false, true, false), None),
        (399., 150., tiled(false, false, false, true), None),
        (0., 0., Tiling::tiled(), None),
    ] {
        assert_eq!(
            resize_edge(
                point(px(x), px(y)),
                px(10.),
                size(px(400.), px(300.)),
                tiling
            ),
            expected,
            "({x}, {y}) {tiling:?}"
        );
    }
}
