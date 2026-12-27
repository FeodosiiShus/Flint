use std::time::Duration;

use crate::SurfaceKind;
use gpui::{Background, Modifiers, TestAppContext, VisualTestContext, point};

use super::*;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = settings::SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

#[gpui::test]
fn test_thread_action_padding_preserves_row_background(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, _| ThreadItemTestView { clicks: 0 });
    let action_bounds = cx.debug_bounds("ACTION_SLOT").expect("action bounds");
    let position = point(action_bounds.left() + px(2.), action_bounds.center().y);
    cx.simulate_mouse_move(position, None, Modifiers::default());
    let before = painted_backgrounds(cx);
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    assert_eq!(painted_backgrounds(cx), before);
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    assert_eq!(view.read_with(cx, |view, _| view.clicks), 0);

    let position = point(px(25.), action_bounds.center().y);
    cx.simulate_mouse_move(position, None, Modifiers::default());
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    let active = cx.update(|_, cx| Background::from(cx.theme().colors().ghost_element_active));
    assert_eq!(painted_backgrounds(cx).first(), Some(&active));
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    assert_eq!(view.read_with(cx, |view, _| view.clicks), 1);
}

struct ThreadItemTestView {
    clicks: usize,
}

impl Render for ThreadItemTestView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p(px(20.)).child(
            div().w(px(400.)).child(
                ThreadItem::new("thread", "Thread")
                    .hovered(true)
                    .action_slot(
                        div()
                            .debug_selector(|| "ACTION_SLOT".to_owned())
                            .pl(px(16.))
                            .child(
                                IconButton::new("action", IconName::Archive).on_click(|_, _, _| {}),
                            ),
                    )
                    .on_click(cx.listener(|view, _, _, _| view.clicks += 1)),
            ),
        )
    }
}

fn painted_backgrounds(cx: &mut VisualTestContext) -> Vec<Background> {
    cx.update(|window, _| {
        window
            .painted_quads()
            .into_iter()
            .map(|quad| quad.background)
            .collect()
    })
}

struct RowHeightView;

impl Render for RowHeightView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row = |selector: &'static str, item: ThreadItem| {
            div()
                .debug_selector(move || selector.into())
                .w(px(244.))
                .child(item)
        };
        v_flex()
            .gap(px(8.))
            .child(row(
                "ROW-TWO-LINE",
                ThreadItem::new("two-line", "A title")
                    .timestamp("1h")
                    .project_name("project"),
            ))
            .child(row(
                "ROW-HOVER",
                ThreadItem::new("two-line-hover", "A title")
                    .timestamp("1h")
                    .hovered(true)
                    .action_slot(IconButton::new("archive", IconName::Archive)),
            ))
            .child(row(
                "ROW-FOCUSED",
                ThreadItem::new("two-line-focused", "A title")
                    .timestamp("1h")
                    .focused(true),
            ))
            .child(row(
                "ROW-EXCERPT",
                ThreadItem::new("two-line-excerpt", "A title")
                    .timestamp("1h")
                    .excerpt("Found text", Vec::new()),
            ))
            .child(row(
                "ROW-ONE-LINE",
                ThreadItem::new("one-line", "A title")
                    .one_line(true)
                    .timestamp("1h"),
            ))
            .child(row(
                "ROW-ONE-LINE-HOVER",
                ThreadItem::new("one-line-hover", "A title")
                    .one_line(true)
                    .timestamp("1h")
                    .hovered(true)
                    .action_slot(IconButton::new("archive-one", IconName::Archive)),
            ))
    }
}

#[gpui::test]
fn rows_have_the_designed_heights_and_hover_or_focus_does_not_change_them(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| RowHeightView);
    for (selector, height) in [
        ("ROW-TWO-LINE", 44.),
        ("ROW-HOVER", 44.),
        ("ROW-FOCUSED", 44.),
        ("ROW-EXCERPT", 62.),
        ("ROW-ONE-LINE", 32.),
        ("ROW-ONE-LINE-HOVER", 32.),
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is painted"));
        assert_eq!(bounds.size.height, px(height), "{selector}");
    }
}

struct TooltipRowView;

impl Render for TooltipRowView {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(15.));
        div().size_full().p(px(20.)).child(
            div()
                .debug_selector(|| "TOOLTIP-ROW".into())
                .w(px(244.))
                .child(
                    ThreadItem::new("tooltip-row", "Bump cocoa and mach2")
                        .worktrees(vec![ThreadItemWorktreeInfo {
                            worktree_name: Some("update-deps".into()),
                            branch_name: Some("chore/deps".into()),
                            full_path: "update-deps".into(),
                            highlight_positions: Vec::new(),
                            kind: WorktreeKind::Linked,
                        }])
                        .added(73)
                        .removed(46),
                ),
        )
    }
}

#[gpui::test]
fn the_tooltip_of_a_row_has_the_designed_insets_and_its_facts(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| TooltipRowView);
    let row = cx.debug_bounds("TOOLTIP-ROW").expect("the row is painted");
    cx.simulate_mouse_move(row.center(), None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let tooltip = cx
        .debug_bounds(SurfaceKind::Tooltip.debug_selector())
        .expect("the tooltip is painted");
    let meta = cx
        .debug_bounds("thread-item-tooltip-meta")
        .expect("the facts are painted");
    let diff = cx
        .debug_bounds("thread-item-tooltip-diff")
        .expect("the diff stat is painted");
    assert_eq!(tooltip.size.height, px(56.));
    assert!(tooltip.contains(&meta.center()), "{meta:?} in {tooltip:?}");
    assert!(tooltip.contains(&diff.center()), "{diff:?} in {tooltip:?}");
}
