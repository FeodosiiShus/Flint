#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use gpui::{
    App, Decorations, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Point,
    PromptButton, PromptHandle, PromptLevel, PromptResponse, RenderablePromptHandle, ScrollHandle,
    SharedString, TextStyleRefinement, Window, div, prelude::*,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use settings::{Settings, SettingsStore};
use theme::ClientDecorationsExt;
use theme_settings::ThemeSettings;
use ui::{
    ButtonCommon, ButtonSize, ButtonStyle, DIALOG_METRICS, DialogWidth, FluentBuilder,
    GLASS_RADIUS_MEDIUM, IconSize, Modal, ModalFooter, ModalHeader, SurfaceMotion, WithScrollbar,
    danger_color, flat_card, prelude::*, raised_fill, strong_text, waiting_color,
};
use workspace::WorkspaceSettings;

pub fn init(cx: &mut App) {
    process_settings(cx);

    cx.observe_global::<SettingsStore>(process_settings)
        .detach();
}

fn process_settings(cx: &mut App) {
    let settings = WorkspaceSettings::get_global(cx);
    if settings.use_system_prompts && cfg!(not(any(target_os = "linux", target_os = "freebsd"))) {
        cx.reset_prompt_builder();
    } else {
        cx.set_prompt_builder(zed_prompt_renderer);
    }
}

/// Use this function in conjunction with [App::set_prompt_builder] to force
/// GPUI to use the internal prompt system.
fn zed_prompt_renderer(
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    actions: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let renderer = cx.new({
        |cx| {
            let actions: Vec<PromptButton> = actions.to_vec();
            let active_action_id = default_action_index(&actions);
            let action_focus_handles = actions.iter().map(|_| cx.focus_handle()).collect();
            ZedPromptRenderer {
                level,
                message: cx.new(|cx| Markdown::new(SharedString::new(message), None, None, cx)),
                actions,
                focus: cx.focus_handle(),
                action_focus_handles,
                active_action_id,
                detail: detail.filter(|text| !text.is_empty()).map(|text| {
                    cx.new(|cx| Markdown::new(SharedString::new(text), None, None, cx))
                }),
                detail_scroll: ScrollHandle::new(),
            }
        }
    });

    let initial_focus = {
        let renderer = renderer.read(cx);
        renderer
            .action_focus_handles
            .get(renderer.active_action_id)
            .cloned()
    };
    let renderable = handle.with_view(renderer, window, cx);
    if let Some(focus) = initial_focus {
        window.focus(&focus, cx);
    }
    renderable
}

pub struct ZedPromptRenderer {
    level: PromptLevel,
    message: Entity<Markdown>,
    actions: Vec<PromptButton>,
    focus: FocusHandle,
    action_focus_handles: Vec<FocusHandle>,
    active_action_id: usize,
    detail: Option<Entity<Markdown>>,
    detail_scroll: ScrollHandle,
}

struct PromptFooterButtons {
    left: Vec<(usize, ButtonStyle)>,
    right: Vec<(usize, ButtonStyle)>,
}

fn is_cancel_button(button: &PromptButton) -> bool {
    matches!(button, PromptButton::Cancel(_))
        || button.label().as_str().eq_ignore_ascii_case("cancel")
        || button.label().as_str().eq_ignore_ascii_case("keep")
}

fn is_destructive_label(label: &str) -> bool {
    let normalized = label.to_ascii_lowercase();
    let mut words = normalized
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’'))
        .filter(|word| !word.is_empty());
    let Some(first) = words.next() else {
        return false;
    };
    let second = words.next();
    if matches!(
        first,
        "delete" | "drop" | "discard" | "overwrite" | "replace"
    ) {
        return true;
    }
    if first == "remove" && second != Some("from") {
        return true;
    }
    if first == "force" && matches!(second, Some("delete" | "push")) {
        return true;
    }
    let mut previous = first;
    let mut current = second;
    while let Some(word) = current {
        if (previous == "without" && word == "saving")
            || ((previous == "don't" || previous == "don’t") && word == "save")
        {
            return true;
        }
        previous = word;
        current = words.next();
    }
    false
}

fn cancel_action_indices(actions: &[PromptButton]) -> Vec<usize> {
    actions
        .iter()
        .enumerate()
        .filter_map(|(index, action)| is_cancel_button(action).then_some(index))
        .collect()
}

fn ok_action_index(actions: &[PromptButton]) -> Option<usize> {
    actions
        .iter()
        .position(|action| matches!(action, PromptButton::Ok(_)))
}

fn main_action_index(actions: &[PromptButton], cancel_indices: &[usize]) -> Option<usize> {
    if let Some(index) = ok_action_index(actions) {
        return Some(index);
    }
    let non_cancel: Vec<usize> = (0..actions.len())
        .filter(|index| !cancel_indices.contains(index))
        .collect();
    match non_cancel.as_slice() {
        [] => None,
        [only] => Some(*only),
        _ if !cancel_indices.is_empty() => Some(non_cancel[0]),
        _ => non_cancel.last().copied(),
    }
}

fn escape_action_index(actions: &[PromptButton]) -> Option<usize> {
    if actions.len() == 1 {
        return Some(0);
    }
    actions.iter().position(is_cancel_button)
}

fn default_action_index(actions: &[PromptButton]) -> usize {
    if actions.is_empty() {
        return 0;
    }
    let cancel_indices = cancel_action_indices(actions);
    if cancel_indices.contains(&0) && ok_action_index(actions).is_none() {
        return 0;
    }
    if let Some(main_index) = main_action_index(actions, &cancel_indices)
        && !is_destructive_label(actions[main_index].label().as_str())
    {
        return main_index;
    }
    if let Some(index) = cancel_indices.first() {
        return *index;
    }
    actions
        .iter()
        .position(|action| !is_destructive_label(action.label().as_str()))
        .unwrap_or(0)
}

fn arrange_prompt_buttons(actions: &[PromptButton]) -> PromptFooterButtons {
    let cancel_indices = cancel_action_indices(actions);
    let non_cancel: Vec<usize> = (0..actions.len())
        .filter(|index| !cancel_indices.contains(index))
        .collect();
    let ok_index = ok_action_index(actions);
    let main_index = main_action_index(actions, &cancel_indices);
    let split_extras = !cancel_indices.is_empty() || ok_index.is_some();
    let cancel_leads = cancel_indices.contains(&0) && ok_index.is_none();
    let mut left = Vec::new();
    let mut right = Vec::new();

    for index in 0..actions.len() {
        if Some(index) == main_index || cancel_indices.contains(&index) {
            continue;
        }
        if split_extras {
            let style = if is_destructive_label(actions[index].label().as_str()) {
                ButtonStyle::Danger
            } else {
                ButtonStyle::Secondary
            };
            left.push((index, style));
        }
    }

    for index in cancel_indices {
        right.push((index, ButtonStyle::Secondary));
    }
    if !split_extras {
        for index in non_cancel {
            if Some(index) != main_index {
                right.push((index, ButtonStyle::Secondary));
            }
        }
    }
    if let Some(index) = main_index {
        let style = if is_destructive_label(actions[index].label().as_str()) {
            ButtonStyle::Danger
        } else if cancel_leads {
            ButtonStyle::Secondary
        } else {
            ButtonStyle::Primary
        };
        right.push((index, style));
    }

    PromptFooterButtons { left, right }
}

impl ZedPromptRenderer {
    fn confirm(&mut self, _: &menu::Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(self.active_action_id));
    }

    fn cancel(&mut self, _: &menu::Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = escape_action_index(&self.actions) {
            cx.emit(PromptResponse(ix));
        }
    }

    fn select_first(&mut self, _: &menu::SelectFirst, window: &mut Window, cx: &mut Context<Self>) {
        self.active_action_id = self.actions.len().saturating_sub(1);
        self.focus_active(window, cx);
        cx.notify();
    }

    fn select_last(&mut self, _: &menu::SelectLast, window: &mut Window, cx: &mut Context<Self>) {
        self.active_action_id = 0;
        self.focus_active(window, cx);
        cx.notify();
    }

    fn select_next(&mut self, _: &menu::SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        self.active_action_id = (self.active_action_id + 1) % self.actions.len();
        self.focus_active(window, cx);
        cx.notify();
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_action_id > 0 {
            self.active_action_id -= 1;
        } else {
            self.active_action_id = self.actions.len().saturating_sub(1);
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    fn focus_active(&self, window: &mut Window, cx: &mut App) {
        if let Some(focus) = self.action_focus_handles.get(self.active_action_id) {
            window.focus(focus, cx);
        }
    }

    fn prompt_icon(&self, cx: &App) -> Icon {
        match self.level {
            PromptLevel::Info => Icon::new(IconName::Info)
                .size(IconSize::Medium)
                .color(Color::Accent),
            PromptLevel::Warning => Icon::new(IconName::Warning)
                .size(IconSize::Medium)
                .color(waiting_color(cx)),
            PromptLevel::Critical => Icon::new(IconName::XCircle)
                .size(IconSize::Medium)
                .color(Color::Custom(danger_color(cx))),
        }
    }

    fn action_button(
        &self,
        index: usize,
        style: ButtonStyle,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let label = self.actions[index].label().clone();
        div()
            .debug_selector(move || format!("prompt-action-{index}"))
            .child(
                Button::new(index, label)
                    .size(ButtonSize::Medium)
                    .style(style)
                    .track_focus(&self.action_focus_handles[index])
                    .on_click(cx.listener(move |_, _, _window, cx| {
                        cx.emit(PromptResponse(index));
                    })),
            )
    }

    fn footer(&self, cx: &mut Context<Self>) -> ModalFooter {
        let buttons = arrange_prompt_buttons(&self.actions);
        let mut footer = ModalFooter::new();
        if !buttons.left.is_empty() {
            footer = footer.start_slot(
                h_flex().gap(px(8.)).children(
                    buttons
                        .left
                        .iter()
                        .map(|(index, style)| self.action_button(*index, *style, cx)),
                ),
            );
        }
        for (index, style) in &buttons.right {
            footer = footer.end_button(self.action_button(*index, *style, cx));
        }
        footer
    }

    fn header(&self, window: &mut Window, cx: &App) -> ModalHeader {
        let title = h_flex()
            .flex_1()
            .min_w_0()
            .items_start()
            .gap(px(8.))
            .child(h_flex().flex_none().pt(px(2.)).child(self.prompt_icon(cx)))
            .child(div().min_w_0().flex_1().child(MarkdownElement::new(
                self.message.clone(),
                markdown_style(true, window, cx),
            )));
        ModalHeader::new().child(title)
    }

    fn detail_section(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<impl IntoElement + use<>> {
        let detail = self.detail.clone()?;
        Some(
            v_flex().w_full().px(DIALOG_METRICS.padding_x).child(
                flat_card(GLASS_RADIUS_MEDIUM, cx)
                    .w_full()
                    .max_h(vh(0.5, window))
                    .vertical_scrollbar_for(&self.detail_scroll, window, cx)
                    .child(
                        div()
                            .id("prompt-detail")
                            .debug_selector(|| "prompt-detail".into())
                            .w_full()
                            .min_w_0()
                            .max_h(vh(0.5, window))
                            .overflow_y_scroll()
                            .track_scroll(&self.detail_scroll)
                            .px(px(12.))
                            .py(px(8.))
                            .child(MarkdownElement::new(
                                detail,
                                markdown_style(false, window, cx),
                            )),
                    ),
            ),
        )
    }
}

impl Render for ZedPromptRenderer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ui_font_family = ThemeSettings::get_global(cx).ui_font.family.clone();
        let header = self.header(window, cx);
        let footer = self.footer(cx);
        let detail = self.detail_section(window, cx);
        let mut modal = Modal::new("prompt", None).header(header).footer(footer);
        if let Some(detail) = detail {
            modal = modal.child(detail);
        }

        let dialog = v_flex()
            .key_context("Prompt")
            .cursor_default()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_first))
            .on_action(cx.listener(Self::select_last))
            .dialog_surface(DialogWidth::Small, window, cx)
            .font_family(ui_font_family)
            .child(modal);

        let decorations = window.window_decorations();
        let inset = window.client_inset().unwrap_or(Pixels::ZERO);

        // Every prompt is a view of its own, so the motion runs once each time one opens. The
        // wash covers the whole window, so it only fades.
        let motion = SurfaceMotion::DIALOG;
        let wash = SurfaceMotion {
            offset: Point::default(),
            ..motion
        }
        .present(
            ("prompt-wash", cx.entity_id()),
            div()
                .absolute()
                .size_full()
                .inset_0()
                .bg(
                    gpui::black().opacity(if cx.theme().appearance().is_light() {
                        0.16
                    } else {
                        0.28
                    }),
                ),
            cx,
        );
        let dialog = motion.present(("prompt", cx.entity_id()), dialog, cx);

        div().size_full().child(
            v_flex()
                .occlude()
                .absolute()
                .inset_0()
                .map(|this| match decorations {
                    Decorations::Server => this,
                    Decorations::Client { tiling } => this
                        .when(!tiling.top, |this| this.top(inset))
                        .when(!tiling.bottom, |this| this.bottom(inset))
                        .when(!tiling.left, |this| this.left(inset))
                        .when(!tiling.right, |this| this.right(inset))
                        .rounded_client_corners(tiling),
                })
                .items_center()
                .justify_center()
                .child(wash)
                .child(dialog),
        )
    }
}

fn markdown_style(main_message: bool, window: &Window, cx: &App) -> MarkdownStyle {
    let mut base_text_style = window.text_style();
    let settings = ThemeSettings::get_global(cx);
    let font_size = TextSize::Default.pixels(cx).into();
    let (font_family, font_fallbacks, color) = if main_message {
        (settings.ui_font.family.clone(), None, strong_text(cx))
    } else {
        (
            settings.buffer_font.family.clone(),
            settings.buffer_font.fallbacks.clone(),
            Color::Muted.color(cx),
        )
    };

    base_text_style.refine(&TextStyleRefinement {
        font_family: Some(font_family),
        font_fallbacks,
        font_size: Some(font_size),
        font_weight: main_message.then_some(FontWeight::SEMIBOLD),
        color: Some(color),
        ..Default::default()
    });

    MarkdownStyle {
        base_text_style,
        selection_background_color: cx.theme().colors().element_selection_background,
        inline_code: TextStyleRefinement {
            font_family: Some(settings.buffer_font.family.clone()),
            font_fallbacks: settings.buffer_font.fallbacks.clone(),
            background_color: Some(raised_fill(cx)),
            ..Default::default()
        },
        ..Default::default()
    }
}

impl EventEmitter<PromptResponse> for ZedPromptRenderer {}

impl Focusable for ZedPromptRenderer {
    fn focus_handle(&self, _: &crate::App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;
    use gpui::{
        Empty, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase,
        VisualTestContext, point, px,
    };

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
    async fn escape_does_nothing_without_a_cancel_and_answers_a_single_button(
        cx: &mut TestAppContext,
    ) {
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

        let viewport = cx
            .update(|window, _| gpui::Bounds::new(gpui::Point::default(), window.viewport_size()));
        let actions = cx.debug_bounds_with_prefix("prompt-action-");
        assert_eq!(actions.len(), 2, "both answers are shown");
        for (selector, bounds) in actions {
            assert!(
                viewport.contains(&bounds.origin) && viewport.contains(&bounds.bottom_right()),
                "{selector} is inside the window: {bounds:?} in {viewport:?}"
            );
        }
    }

    fn draw_window(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }

    #[test]
    fn a_cancel_role_answer_is_chosen_by_escape() {
        assert!(is_cancel_button(&PromptButton::cancel("Discard")));
        assert!(is_cancel_button(&PromptButton::new("Keep")));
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
        assert!(is_destructive_label("Overwrite"));
        assert!(is_destructive_label("Replace"));
        assert!(is_destructive_label("Remove"));
        assert!(is_destructive_label("Remove Worktree"));
        assert!(is_destructive_label("Don't Save"));
        assert!(is_destructive_label("Don’t Save"));
        assert!(is_destructive_label("Close Without Saving"));
        assert!(!is_destructive_label("Open"));
        assert!(!is_destructive_label("Save"));
        assert!(!is_destructive_label("Remove from Recent Projects"));
        assert!(!is_destructive_label("Drop-in"));
        assert!(!is_destructive_label("Undelete"));

        let delete_or_cancel = [PromptButton::new("Delete"), PromptButton::cancel("Cancel")];
        assert_eq!(default_action_index(&delete_or_cancel), 1);

        let save = [
            PromptButton::ok("Save"),
            PromptButton::new("Don't Save"),
            PromptButton::cancel("Cancel"),
        ];
        assert_eq!(default_action_index(&save), 0);

        let cancel_first = [
            PromptButton::cancel("Cancel"),
            PromptButton::new("Open"),
            PromptButton::new("Copy Address"),
        ];
        assert_eq!(default_action_index(&cancel_first), 0);
    }
}
