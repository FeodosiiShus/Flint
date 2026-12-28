use crate::thread::diff_place::SourcePlace;
use std::{path::PathBuf, rc::Rc, sync::Arc};

use gpui::{
    Bounds, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase,
    VisualTestContext, point, size,
};
use ui::prelude::*;

use super::{OUTPUT_VISIBLE_LINES, PreparedDiff, output::OutputScrollArea, render_diff_card};
use crate::thread::{DiffLine, FileDiff};

fn init_theme(cx: &mut TestAppContext) {
    cx.update(|cx| {
        workspace::AppState::test(cx);
    });
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn changed_file(tag: &str, change: &str) -> FileDiff {
    let mut old = String::new();
    let mut new = String::new();
    for number in 0..40 {
        let line = format!("{tag} line {number}");
        old.push_str(&line);
        old.push('\n');
        if number == 2 || number == 34 {
            new.push_str(change);
        } else {
            new.push_str(&line);
        }
        new.push('\n');
    }
    FileDiff {
        path: PathBuf::from("/code/app/file.rs"),
        old_text: Some(old),
        new_text: new,
    }
}

fn prepared(file: FileDiff) -> Rc<PreparedDiff> {
    let lines: Arc<[DiffLine]> = file.lines().into();
    let place = SourcePlace::of(&file, Some(0));
    PreparedDiff::with_file(lines, Arc::new(file), place)
}

struct DiffHarness {
    diff: Rc<PreparedDiff>,
}

impl Render for DiffHarness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(render_diff_card("diff", &self.diff, window, cx))
    }
}

#[gpui::test]
async fn an_expanded_diff_follows_a_new_source(cx: &mut TestAppContext) {
    init_theme(cx);
    let diff = prepared(changed_file("one", "one changed"));
    let (view, cx) = cx.add_window_view(|_, _| DiffHarness { diff });
    draw(cx);

    let gaps = cx.debug_bounds_with_prefix("diff-gap-");
    assert_eq!(gaps.len(), 1, "one gap between the hunks");
    cx.simulate_click(gaps[0].1.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds_with_prefix("diff-gap-").is_empty());
    draw(cx);
    assert!(
        cx.debug_bounds_with_prefix("diff-gap-").is_empty(),
        "the gap stays open while the source is the same"
    );

    let next = prepared(changed_file("two", "two changed"));
    view.update(cx, |this, cx| {
        this.diff = next;
        cx.notify();
    });
    draw(cx);
    assert_eq!(
        cx.debug_bounds_with_prefix("diff-gap-").len(),
        1,
        "a new source starts with its gaps closed"
    );
}

fn three_hunks_file() -> FileDiff {
    let line = |number: usize| format!("line {number}\n");
    let old: String = (0..90).map(line).collect();
    let new: String = (0..90)
        .map(|number| {
            if matches!(number, 5 | 45 | 85) {
                format!("changed {number}\n")
            } else {
                line(number)
            }
        })
        .collect();
    FileDiff {
        path: PathBuf::from("/code/app/file.rs"),
        old_text: Some(old),
        new_text: new,
    }
}

#[gpui::test]
async fn opening_each_gap_of_a_diff_works_in_turn(cx: &mut TestAppContext) {
    init_theme(cx);
    let diff = prepared(three_hunks_file());
    let (_, cx) = cx.add_window_view(|_, _| DiffHarness { diff });
    cx.simulate_resize(size(px(1000.), px(2000.)));
    draw(cx);

    let mut gaps = cx.debug_bounds_with_prefix("diff-gap-");
    assert_eq!(gaps.len(), 2, "two gaps between three hunks");
    gaps.sort_by_key(|(_, bounds)| bounds.top());
    cx.simulate_click(gaps[0].1.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    let remaining = cx.debug_bounds_with_prefix("diff-gap-");
    assert_eq!(remaining.len(), 1, "the upper gap opens");

    cx.simulate_click(remaining[0].1.center(), Modifiers::none());
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds_with_prefix("diff-gap-").is_empty(),
        "the lower gap opens after the upper one"
    );
}

#[gpui::test]
async fn a_hunk_without_a_place_shows_an_ellipsis(cx: &mut TestAppContext) {
    init_theme(cx);
    let lines: Arc<[DiffLine]> = vec![
        DiffLine::Hunk("@@".into()),
        DiffLine::Context("one".into()),
        DiffLine::Hunk("@@".into()),
        DiffLine::Context("two".into()),
    ]
    .into();
    let diff = PreparedDiff::new(lines);
    let (_, cx) = cx.add_window_view(|_, _| DiffHarness { diff });
    draw(cx);
    let ellipsis = cx
        .debug_bounds("diff-ellipsis")
        .expect("a hunk without a place shows ⋯");
    assert!(ellipsis.size.width > px(0.) && ellipsis.size.height > px(0.));
}

struct OutputHarness {
    id: &'static str,
    version: usize,
    running: bool,
    lines: usize,
}

impl Render for OutputHarness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row_height = px(14.);
        let content = v_flex()
            .w_full()
            .min_w_0()
            .children((0..self.lines).map(|index| {
                div()
                    .debug_selector(move || format!("output-line-{index}"))
                    .w_full()
                    .h(row_height)
                    .child(format!("line {index}"))
            }))
            .into_any_element();
        div().size_full().child(OutputScrollArea {
            id: SharedString::new_static(self.id),
            version: self.version,
            running: self.running,
            content,
        })
    }
}

fn output_line(cx: &mut VisualTestContext, index: usize) -> Bounds<Pixels> {
    let selector = format!("output-line-{index}");
    cx.debug_bounds_with_prefix(&selector)
        .into_iter()
        .find(|(name, _)| *name == selector)
        .map(|(_, bounds)| bounds)
        .unwrap_or_else(|| panic!("line {index} is painted"))
}

#[gpui::test]
async fn a_long_output_scrolls_with_the_wheel(cx: &mut TestAppContext) {
    init_theme(cx);
    let (_, cx) = cx.add_window_view(|_, _| OutputHarness {
        id: "wheel",
        version: 1,
        running: false,
        lines: OUTPUT_VISIBLE_LINES * 3,
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-wheel")
        .expect("the output area");
    let before = output_line(cx, 0);
    assert!(
        before.top() >= area.top() - px(1.) && before.top() < area.bottom(),
        "{before:?} in {area:?}"
    );

    cx.simulate_event(ScrollWheelEvent {
        position: area.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-200.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw(cx);
    let after = output_line(cx, 0);
    assert!(
        after.top() < before.top() - px(50.),
        "the wheel scrolls the output: {before:?} -> {after:?}"
    );
}

#[gpui::test]
async fn an_output_that_runs_follows_its_end(cx: &mut TestAppContext) {
    init_theme(cx);
    let lines = OUTPUT_VISIBLE_LINES * 3;
    let (view, cx) = cx.add_window_view(|_, _| OutputHarness {
        id: "running",
        version: 1,
        running: true,
        lines,
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-running")
        .expect("the output area");
    let last = output_line(cx, lines - 1);
    assert!(
        last.top() >= area.top() && last.bottom() <= area.bottom() + px(1.),
        "the end shows while it runs: {last:?} in {area:?}"
    );

    let lines = lines + 2;
    view.update(cx, |this, cx| {
        this.version = 2;
        this.lines = lines;
        cx.notify();
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-running")
        .expect("the output area");
    let last = output_line(cx, lines - 1);
    assert!(
        last.top() >= area.top() && last.bottom() <= area.bottom() + px(1.),
        "the end still shows as it grows: {last:?} in {area:?}"
    );
}

struct OuterWheelHarness {
    lines: usize,
}

impl Render for OuterWheelHarness {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row_height = px(14.);
        let content = v_flex()
            .w_full()
            .min_w_0()
            .children((0..self.lines).map(|index| {
                div()
                    .debug_selector(move || format!("output-line-{index}"))
                    .w_full()
                    .h(row_height)
                    .child(format!("line {index}"))
            }))
            .into_any_element();
        div().size_full().child(
            div()
                .id("wheel-outer")
                .w_full()
                .h(px(120.))
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .child(OutputScrollArea {
                            id: SharedString::new_static("outer-wheel"),
                            version: 1,
                            running: false,
                            content,
                        })
                        .child(
                            div()
                                .debug_selector(|| "wheel-after".into())
                                .h(px(80.))
                                .child("after"),
                        ),
                ),
        )
    }
}

#[gpui::test]
async fn a_wheel_over_output_scrolls_only_it_until_its_end(cx: &mut TestAppContext) {
    init_theme(cx);
    let (_, cx) = cx.add_window_view(|_, _| OuterWheelHarness {
        lines: OUTPUT_VISIBLE_LINES * 3,
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-outer-wheel")
        .expect("the output");
    let before_line = output_line(cx, 0);
    let before_after = cx.debug_bounds("wheel-after").expect("what follows");
    let wheel = point(area.left() + px(40.), area.top() + px(20.));
    cx.simulate_event(ScrollWheelEvent {
        position: wheel,
        delta: ScrollDelta::Pixels(point(px(0.), px(-50.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw(cx);
    assert!(output_line(cx, 0).top() < before_line.top() - px(20.));
    assert_eq!(
        cx.debug_bounds("wheel-after").expect("what follows").top(),
        before_after.top()
    );
    cx.simulate_event(ScrollWheelEvent {
        position: wheel,
        delta: ScrollDelta::Pixels(point(px(0.), px(-5000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("wheel-after").expect("what follows").top() < before_after.top(),
        "at the end the wheel goes on to the conversation"
    );
}

#[gpui::test]
async fn a_running_output_leaves_the_reader_scrolled_up(cx: &mut TestAppContext) {
    init_theme(cx);
    let lines = OUTPUT_VISIBLE_LINES * 3;
    let (view, cx) = cx.add_window_view(|_, _| OutputHarness {
        id: "running-up",
        version: 1,
        running: true,
        lines,
    });
    draw(cx);
    let area = cx
        .debug_bounds("output-scroll-running-up")
        .expect("the output area");
    cx.simulate_event(ScrollWheelEvent {
        position: area.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(20.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw(cx);
    let before = output_line(cx, 0);
    assert!(
        before.top() < area.top(),
        "the reader scrolled up: {before:?} in {area:?}"
    );

    let lines = lines + 2;
    view.update(cx, |this, cx| {
        this.version = 2;
        this.lines = lines;
        cx.notify();
    });
    draw(cx);
    let after = output_line(cx, 0);
    assert!(
        (after.top() - before.top()).abs() <= px(1.),
        "the output stays where the reader left it: {before:?} -> {after:?}"
    );
}
