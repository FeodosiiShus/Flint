use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gpui::{
    App, Context, Empty, FocusHandle, Focusable, IntoElement, Modifiers, Render, ScrollDelta,
    ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, Window, div, point, px, size,
};

use super::*;

fn bind_prompt_keys(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        cx.bind_keys([
            gpui::KeyBinding::new("enter", menu::Confirm, Some("Prompt")),
            gpui::KeyBinding::new("escape", menu::Cancel, Some("Prompt")),
            gpui::KeyBinding::new("tab", menu::SelectNext, Some("Prompt")),
            gpui::KeyBinding::new("shift-tab", menu::SelectPrevious, Some("Prompt")),
            gpui::KeyBinding::new("left", menu::SelectPrevious, Some("Prompt")),
            gpui::KeyBinding::new("right", menu::SelectNext, Some("Prompt")),
            gpui::KeyBinding::new("home", menu::SelectFirst, Some("Prompt")),
            gpui::KeyBinding::new("end", menu::SelectLast, Some("Prompt")),
        ]);
        cx.set_prompt_builder(zed_prompt_renderer);
    });
}

fn draw_window(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

fn prompt_texts(
    cx: &mut VisualTestContext,
    message: &str,
    detail: Option<&str>,
) -> (String, Option<String>) {
    let renderers = Rc::new(RefCell::new(Vec::new()));
    {
        let renderers = renderers.clone();
        cx.update(|_, cx| {
            cx.observe_new(move |_: &mut ZedPromptRenderer, _, cx| {
                renderers.borrow_mut().push(cx.entity());
            })
            .detach();
        });
    }
    let _answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Info,
            message,
            detail,
            &[PromptButton::new("OK")],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);
    let renderer = renderers
        .borrow_mut()
        .pop()
        .expect("the prompt renderer is created");
    let (message_markdown, detail_markdown) = renderer.read_with(cx, |renderer, _| {
        (renderer.message.clone(), renderer.detail.clone())
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let message_text = MarkdownElement::rendered_text(message_markdown, cx, |window, cx| {
        markdown_style(true, window, cx)
    });
    let detail_text = detail_markdown.map(|detail_markdown| {
        MarkdownElement::rendered_text(detail_markdown, cx, |window, cx| {
            markdown_style(false, window, cx)
        })
    });
    (message_text, detail_text)
}

fn prompt_detail_bounds(
    cx: &mut VisualTestContext,
    detail: &str,
    answers: &[PromptButton],
) -> gpui::Bounds<gpui::Pixels> {
    let _answer = cx.update(|window, cx| {
        window.prompt(PromptLevel::Info, "Question?", Some(detail), answers, cx)
    });
    cx.run_until_parked();
    draw_window(cx);
    let bounds = cx
        .debug_bounds("prompt-detail")
        .expect("the detail is shown");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    bounds
}

async fn answer_with_keys(
    cx: &mut VisualTestContext,
    answers: &[PromptButton],
    keys: &str,
) -> Option<usize> {
    let mut answer = cx.update(|window, cx| {
        window.prompt(PromptLevel::Warning, "What happens?", None, answers, cx)
    });
    cx.run_until_parked();
    draw_window(cx);
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    answer.try_recv().ok().flatten()
}

struct Host {
    focus: FocusHandle,
    clicks: Rc<Cell<usize>>,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            clicks: Rc::new(Cell::new(0)),
        }
    }
}

impl Focusable for Host {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("host")
            .size_full()
            .track_focus(&self.focus)
            .on_click(cx.listener(|this, _, _, _| this.clicks.set(this.clicks.get() + 1)))
    }
}

#[gpui::test]
async fn a_prompt_fades_in_and_takes_keys_from_its_first_frame(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        cx.bind_keys([
            gpui::KeyBinding::new("enter", menu::Confirm, Some("Prompt")),
            gpui::KeyBinding::new("tab", menu::SelectNext, Some("Prompt")),
        ]);
        cx.set_prompt_builder(zed_prompt_renderer);
        ui::enable_surface_motion(true, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let mut answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Info,
            "Delete the file?",
            None,
            &["Delete", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();

    ui::assert_fades_in(cx, |cx| cx.simulate_keystrokes("tab"));
    ui::assert_stands_still(cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(answer.try_recv().ok().flatten(), Some(0));
}

#[gpui::test]
async fn enter_takes_the_main_answer_and_escape_the_cancel_answer(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        cx.bind_keys([
            gpui::KeyBinding::new("enter", menu::Confirm, Some("Prompt")),
            gpui::KeyBinding::new("escape", menu::Cancel, Some("Prompt")),
        ]);
        cx.set_prompt_builder(zed_prompt_renderer);
    });
    let (_, cx) = cx.add_window_view(|_, _| Empty);

    let mut answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Warning,
            "Delete the file?",
            None,
            &["Delete", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(
        answer.try_recv().ok().flatten(),
        Some(1),
        "a destructive answer is never the default"
    );

    let mut answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Info,
            "Save changes?",
            None,
            &["Save", "Don't Save", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(
        answer.try_recv().ok().flatten(),
        Some(0),
        "Enter takes the main answer"
    );

    let mut answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Warning,
            "Delete the file?",
            None,
            &["Delete", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(
        answer.try_recv().ok().flatten(),
        Some(1),
        "Escape takes the cancel answer"
    );
}

#[gpui::test]
async fn escape_does_nothing_without_a_cancel_and_answers_a_single_button(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        cx.bind_keys([
            gpui::KeyBinding::new("enter", menu::Confirm, Some("Prompt")),
            gpui::KeyBinding::new("escape", menu::Cancel, Some("Prompt")),
        ]);
        cx.set_prompt_builder(zed_prompt_renderer);
    });
    let (_, cx) = cx.add_window_view(|_, _| Empty);

    let mut answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Info,
            "Restart?",
            None,
            &["Restart", "Later"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(answer.try_recv().ok().flatten(), None);
    assert!(
        cx.update(|window, _| window.has_active_prompt()),
        "Escape does not answer without a cancel button"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(answer.try_recv().ok().flatten(), Some(1));

    let mut answer =
        cx.update(|window, cx| window.prompt(PromptLevel::Info, "Done?", None, &["OK"], cx));
    cx.run_until_parked();
    draw_window(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(
        answer.try_recv().ok().flatten(),
        Some(0),
        "Escape answers the only button"
    );
}

#[gpui::test]
async fn arrows_tab_home_and_end_follow_the_displayed_order(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let answers = [
        PromptButton::ok("Yes"),
        PromptButton::cancel("No"),
        PromptButton::new("Don't ask me again"),
    ];

    assert_eq!(answer_with_keys(cx, &answers, "enter").await, Some(0));
    assert_eq!(answer_with_keys(cx, &answers, "right enter").await, Some(2));
    assert_eq!(answer_with_keys(cx, &answers, "left enter").await, Some(1));
    assert_eq!(
        answer_with_keys(cx, &answers, "tab tab enter").await,
        Some(1)
    );
    assert_eq!(answer_with_keys(cx, &answers, "home enter").await, Some(2));
    assert_eq!(answer_with_keys(cx, &answers, "end enter").await, Some(0));
    assert_eq!(
        answer_with_keys(cx, &answers, "left left enter").await,
        Some(2)
    );
    assert_eq!(
        answer_with_keys(cx, &answers, "right right enter").await,
        Some(1)
    );
    assert_eq!(
        answer_with_keys(cx, &answers, "shift-tab enter").await,
        Some(1)
    );
}

#[gpui::test]
async fn focus_returns_to_the_window_after_an_answer(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let host_focus = host.read_with(cx, |host, _| host.focus.clone());
    cx.update(|window, cx| window.focus(&host_focus, cx));
    draw_window(cx);

    let mut answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Info,
            "Save changes?",
            None,
            &["Save", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(answer.try_recv().ok().flatten(), Some(0));
    assert!(!cx.update(|window, _| window.has_active_prompt()));
    assert_eq!(
        cx.update(|window, cx| window.focused(cx)),
        Some(host_focus),
        "focus goes back to where it was"
    );
}

#[gpui::test]
async fn a_click_outside_does_not_answer_or_reach_the_window_behind(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let clicks = host.read_with(cx, |host, _| host.clicks.clone());
    let mut answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Warning,
            "Delete the file?",
            None,
            &["Delete", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);

    let outside = point(px(4.), px(4.));
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    cx.simulate_click(outside, Modifiers::none());
    cx.run_until_parked();
    draw_window(cx);

    assert_eq!(clicks.get(), 0, "the question covers the window behind it");
    assert_eq!(answer.try_recv().ok().flatten(), None);
    assert!(cx.update(|window, _| window.has_active_prompt()));
    cx.simulate_keystrokes("escape");
    assert_eq!(
        answer.try_recv().ok().flatten(),
        Some(1),
        "Escape still cancels after a click outside"
    );
}

#[gpui::test]
async fn a_long_prompt_detail_scrolls_to_its_last_line_with_buttons_in_view(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        let settings = SettingsStore::test(cx);
        cx.set_global(settings);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        cx.set_prompt_builder(zed_prompt_renderer);
    });
    let renderers = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    cx.update(|_, cx| {
        let renderers = renderers.clone();
        cx.observe_new(move |_: &mut ZedPromptRenderer, _, cx| {
            renderers.borrow_mut().push(cx.entity());
        })
        .detach();
    });
    let detail = (0..120)
        .map(|line| format!("Line {line}\n\n"))
        .collect::<String>();
    let _answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Warning,
            "Delete the file?",
            Some(&detail),
            &["Delete", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);
    let renderer = {
        let renderers = renderers.borrow();
        assert_eq!(renderers.len(), 1, "one prompt renderer is shown");
        renderers[0].clone()
    };

    let detail_bounds = cx
        .debug_bounds("prompt-detail")
        .expect("the detail is shown");
    cx.simulate_event(ScrollWheelEvent {
        position: detail_bounds.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    cx.run_until_parked();
    draw_window(cx);
    let (offset, max_offset) = renderer.read_with(cx, |renderer, _| {
        (
            renderer.detail_scroll.offset(),
            renderer.detail_scroll.max_offset(),
        )
    });
    assert!(
        max_offset.y > px(0.),
        "the detail is higher than its cap, got {max_offset:?}"
    );
    assert_eq!(
        offset.y, -max_offset.y,
        "the wheel scrolls the detail to its last line"
    );

    let viewport =
        cx.update(|window, _| gpui::Bounds::new(gpui::Point::default(), window.viewport_size()));
    let actions = cx.debug_bounds_with_prefix("prompt-action-");
    assert_eq!(actions.len(), 2, "both answers are shown");
    for (selector, bounds) in actions {
        assert!(
            viewport.contains(&bounds.origin) && viewport.contains(&bounds.bottom_right()),
            "{selector} is inside the window: {bounds:?} in {viewport:?}"
        );
    }
}

#[gpui::test]
async fn narrow_windows_keep_every_answer_visible(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    cx.simulate_resize(size(px(260.), px(600.)));
    cx.run_until_parked();
    draw_window(cx);

    let _answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Warning,
            "Do you want to save changes to the following files?",
            None,
            &["Save all", "Discard all", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);

    let viewport =
        cx.update(|window, _| gpui::Bounds::new(gpui::Point::default(), window.viewport_size()));
    let actions = cx.debug_bounds_with_prefix("prompt-action-");
    assert_eq!(actions.len(), 3, "all three answers are drawn");
    for (selector, bounds) in actions {
        assert!(
            bounds.size.width > px(0.) && bounds.size.height > px(0.),
            "{selector} is drawn: {bounds:?}"
        );
        assert!(
            viewport.contains(&bounds.origin) && viewport.contains(&bounds.bottom_right()),
            "{selector} is inside the window: {bounds:?} in {viewport:?}"
        );
    }
}

#[gpui::test]
async fn destructive_answer_is_drawn_at_the_left(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let _answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Warning,
            "Save changes?",
            None,
            &["Save", "Don't Save", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);

    let discard = cx
        .debug_bounds("prompt-action-1")
        .expect("the destructive answer is drawn");
    let cancel = cx
        .debug_bounds("prompt-action-2")
        .expect("the cancel answer is drawn");
    let save = cx
        .debug_bounds("prompt-action-0")
        .expect("the main answer is drawn");
    assert!(
        discard.bottom_right().x < cancel.origin.x,
        "Don't Save stands apart at the left: {discard:?} {cancel:?}"
    );
    assert!(
        cancel.bottom_right().x < save.origin.x,
        "Cancel stands before Save: {cancel:?} {save:?}"
    );
}

#[gpui::test]
async fn clicking_an_answer_answers_its_action_index(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let mut answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Warning,
            "Save changes?",
            None,
            &["Save", "Don't Save", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);

    let discard = cx
        .debug_bounds("prompt-action-1")
        .expect("the destructive answer is drawn");
    cx.simulate_mouse_move(discard.center(), None, Modifiers::none());
    cx.simulate_click(discard.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(answer.try_recv().ok().flatten(), Some(1));
}

#[gpui::test]
async fn prompt_detail_boxes_match_the_reference(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let ok = [PromptButton::new("OK")];
    let plain = prompt_detail_bounds(cx, "No space left on device (os error 28).", &ok);
    assert_eq!(plain.size.height, px(20.), "one line of muted text");

    let two_paragraphs = prompt_detail_bounds(cx, "First sentence.\n\nSecond sentence.", &ok);
    assert_eq!(two_paragraphs.size.height, px(52.), "two lines 12 px apart");

    let command_detail =
        util::markdown::markdown_detail("```text\nsudo chown $(whoami):staff ~/.config\n```");
    let command = prompt_detail_bounds(cx, &command_detail, &ok);
    assert_eq!(
        command.size.height,
        px(36.),
        "a command is on a card with 8 px above and below"
    );
}

#[gpui::test]
async fn plain_titles_keep_names_as_written(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    for name in ["__init__.py", "a*b*.rs", "<x>.txt"] {
        let question = format!("Do you want to trash “{name}”?");
        let (shown, detail) = prompt_texts(cx, &question, None);
        assert_eq!(shown, question);
        assert_eq!(detail, None);
    }
}

#[gpui::test]
async fn a_marked_title_draws_the_file_name_as_code(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let question = util::markdown::markdown_detail("`__init__.py` contains unsaved edits.");
    let (shown, _) = prompt_texts(cx, &question, None);
    assert_eq!(shown, "__init__.py contains unsaved edits.");
}

#[gpui::test]
async fn a_plain_detail_keeps_each_name_on_its_line(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let list = "__init__.py\na*b*.rs\n<x>.txt\nnotes.rs\nreadme.md";
    let (_, detail) = prompt_texts(
        cx,
        "Do you want to save changes to the following files?",
        Some(list),
    );
    assert_eq!(detail.as_deref(), Some(list));
}

#[gpui::test]
async fn a_plain_error_detail_keeps_both_lines(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let error = "Failed to save /tmp/__init__.py\nPermission denied (os error 13)";
    let (_, detail) = prompt_texts(cx, "Unable to save file", Some(error));
    assert_eq!(detail.as_deref(), Some(error));
}

#[gpui::test]
async fn a_marked_detail_draws_fenced_code_as_a_sunken_card(cx: &mut TestAppContext) {
    bind_prompt_keys(cx);
    let (_, cx) = cx.add_window_view(|_, _| Empty);
    let detail =
        util::markdown::markdown_detail("```text\nsudo chown $(whoami):staff ~/.config\n```");
    let _answer = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Info,
            "Question?",
            Some(&detail),
            &[PromptButton::new("OK")],
            cx,
        )
    });
    cx.run_until_parked();
    draw_window(cx);
    let bounds = cx
        .debug_bounds("prompt-detail")
        .expect("the detail is shown");
    assert_eq!(
        bounds.size.height,
        px(36.),
        "a command is on a card with 8 px above and below"
    );
    let card = cx.update(|window, cx| {
        let fill = flat_card_fill(cx);
        let scale = window.scale_factor();
        let area = bounds.scale(scale);
        window.painted_quads().into_iter().any(|quad| {
            quad.background.as_solid() == Some(fill) && area.contains(&quad.bounds.center())
        })
    });
    assert!(card, "the fenced command is drawn on a sunken card");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[test]
fn a_cancel_role_answer_is_chosen_by_escape() {
    assert!(is_cancel_button(&PromptButton::cancel("Discard")));
    assert!(is_cancel_button(&PromptButton::new("Keep")));
    assert!(is_cancel_button(&PromptButton::new("Keep My Edits")));
    assert!(is_cancel_button(&PromptButton::new("cancel")));
    assert!(!is_cancel_button(&PromptButton::new("Open")));
}

#[test]
fn cancel_first_actions_leave_the_other_answers_secondary() {
    let buttons = arrange_prompt_buttons(&[
        PromptButton::cancel("Cancel"),
        PromptButton::new("Open"),
        PromptButton::new("Copy Address"),
    ]);
    assert_eq!(buttons.left, vec![(2, ButtonStyle::Secondary)]);
    assert_eq!(
        buttons.right,
        vec![(0, ButtonStyle::Secondary), (1, ButtonStyle::Secondary)]
    );
    assert_eq!(buttons.order, vec![2, 0, 1]);
    assert_eq!(buttons.default_index, 0);
}

#[test]
fn escape_answers_only_a_cancel_or_a_single_button() {
    let restart_or_later = [PromptButton::new("Restart"), PromptButton::new("Later")];
    assert_eq!(escape_action_index(&restart_or_later), None);
    let ok_only = [PromptButton::new("OK")];
    assert_eq!(escape_action_index(&ok_only), Some(0));
    let delete_or_cancel = [PromptButton::new("Delete"), PromptButton::cancel("Cancel")];
    assert_eq!(escape_action_index(&delete_or_cancel), Some(1));
}

#[test]
fn destructive_answers_are_never_the_default() {
    assert!(is_destructive_label("Delete"));
    assert!(is_destructive_label("Delete Worktree"));
    assert!(is_destructive_label("Force Delete"));
    assert!(is_destructive_label("Force Push"));
    assert!(is_destructive_label("Drop"));
    assert!(is_destructive_label("Drop Local Commits"));
    assert!(is_destructive_label("Discard all"));
    assert!(is_destructive_label("Discard Edits"));
    assert!(is_destructive_label("Reset"));
    assert!(is_destructive_label("Rebase Anyway"));
    assert!(is_destructive_label("Abort"));
    assert!(is_destructive_label("Abort Rebase"));
    assert!(is_destructive_label("Uncommit"));
    assert!(is_destructive_label("Revert"));
    assert!(is_destructive_label("Revert Commit"));
    assert!(is_destructive_label("Remove"));
    assert!(is_destructive_label("Remove Worktree"));
    assert!(is_destructive_label("Don't Save"));
    assert!(is_destructive_label("Don’t Save"));
    assert!(is_destructive_label("Close"));
    assert!(is_destructive_label("Close Without Saving"));
    assert!(is_destructive_label("Restore"));
    assert!(!is_destructive_label("Open"));
    assert!(!is_destructive_label("Save"));
    assert!(!is_destructive_label("Overwrite"));
    assert!(!is_destructive_label("Replace"));
    assert!(!is_destructive_label("Trash"));
    assert!(!is_destructive_label("Rebase"));
    assert!(!is_destructive_label("Rebase onto Remote"));
    assert!(!is_destructive_label("Remove from Recent Projects"));
    assert!(!is_destructive_label("Drop-in"));
    assert!(!is_destructive_label("Undelete"));

    let delete_or_cancel = [PromptButton::new("Delete"), PromptButton::cancel("Cancel")];
    assert_eq!(arrange_prompt_buttons(&delete_or_cancel).default_index, 1);

    let save = [
        PromptButton::ok("Save"),
        PromptButton::new("Don't Save"),
        PromptButton::cancel("Cancel"),
    ];
    assert_eq!(arrange_prompt_buttons(&save).default_index, 0);

    let cancel_first = [
        PromptButton::cancel("Cancel"),
        PromptButton::new("Open"),
        PromptButton::new("Copy Address"),
    ];
    assert_eq!(arrange_prompt_buttons(&cancel_first).default_index, 0);

    let overwrite = [
        PromptButton::new("Overwrite"),
        PromptButton::new("Discard Edits"),
        PromptButton::cancel("Cancel"),
    ];
    let buttons = arrange_prompt_buttons(&overwrite);
    assert_eq!(buttons.left, vec![(1, ButtonStyle::Danger)]);
    assert_eq!(
        buttons.right,
        vec![(2, ButtonStyle::Secondary), (0, ButtonStyle::Primary)]
    );
    assert_eq!(buttons.default_index, 0);
}

#[test]
fn destructive_answers_stand_at_the_left_and_never_become_primary() {
    let save = [
        PromptButton::new("Save"),
        PromptButton::new("Don't Save"),
        PromptButton::cancel("Cancel"),
    ];
    let buttons = arrange_prompt_buttons(&save);
    assert_eq!(buttons.left, vec![(1, ButtonStyle::Danger)]);
    assert_eq!(
        buttons.right,
        vec![(2, ButtonStyle::Secondary), (0, ButtonStyle::Primary)]
    );
    assert_eq!(buttons.order, vec![1, 2, 0]);
    assert_eq!(buttons.default_index, 0);

    let delete = [PromptButton::new("Delete"), PromptButton::cancel("Cancel")];
    let buttons = arrange_prompt_buttons(&delete);
    assert!(buttons.left.is_empty());
    assert_eq!(
        buttons.right,
        vec![(1, ButtonStyle::Secondary), (0, ButtonStyle::Danger)]
    );
    assert_eq!(buttons.order, vec![1, 0]);
    assert_eq!(buttons.default_index, 1);

    let restart = [
        PromptButton::new("Restart"),
        PromptButton::new("Delete"),
        PromptButton::new("Later"),
    ];
    let buttons = arrange_prompt_buttons(&restart);
    assert_eq!(buttons.left, vec![(1, ButtonStyle::Danger)]);
    assert_eq!(
        buttons.right,
        vec![(0, ButtonStyle::Secondary), (2, ButtonStyle::Primary)]
    );
    assert_eq!(buttons.order, vec![1, 0, 2]);
    assert_eq!(buttons.default_index, 2);

    let reopen = [
        PromptButton::new("Open repo in new project"),
        PromptButton::new("Add repo to project"),
    ];
    let buttons = arrange_prompt_buttons(&reopen);
    assert!(buttons.left.is_empty());
    assert_eq!(
        buttons.right,
        vec![(0, ButtonStyle::Secondary), (1, ButtonStyle::Primary)]
    );
    assert_eq!(buttons.order, vec![0, 1]);
    assert_eq!(buttons.default_index, 1);

    let hand_edits = [
        PromptButton::new("Discard Edits and Resolve"),
        PromptButton::new("Keep My Edits"),
    ];
    let buttons = arrange_prompt_buttons(&hand_edits);
    assert!(buttons.left.is_empty());
    assert_eq!(
        buttons.right,
        vec![(1, ButtonStyle::Secondary), (0, ButtonStyle::Danger)]
    );
    assert_eq!(buttons.order, vec![1, 0]);
    assert_eq!(buttons.default_index, 1);
    assert_eq!(escape_action_index(&hand_edits), Some(1));
}
