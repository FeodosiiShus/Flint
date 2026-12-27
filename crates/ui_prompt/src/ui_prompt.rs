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
            let action_focus_handles = actions.iter().map(|_| cx.focus_handle()).collect();
            ZedPromptRenderer {
                level,
                message: cx.new(|cx| Markdown::new(SharedString::new(message), None, None, cx)),
                actions,
                focus: cx.focus_handle(),
                action_focus_handles,
                active_action_id: 0,
                detail: detail.filter(|text| !text.is_empty()).map(|text| {
                    cx.new(|cx| Markdown::new(SharedString::new(text), None, None, cx))
                }),
                detail_scroll: ScrollHandle::new(),
            }
        }
    });

    let initial_focus = renderer.read(cx).action_focus_handles.first().cloned();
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
    let label = label.to_ascii_lowercase();
    label.contains("discard")
        || label.contains("don't save")
        || label.contains("don’t save")
        || label.contains("without saving")
}

fn arrange_prompt_buttons(actions: &[PromptButton]) -> PromptFooterButtons {
    let cancel_indices: Vec<usize> = actions
        .iter()
        .enumerate()
        .filter_map(|(index, action)| is_cancel_button(action).then_some(index))
        .collect();
    let non_cancel: Vec<usize> = (0..actions.len())
        .filter(|index| !cancel_indices.contains(index))
        .collect();
    let ok_index = actions
        .iter()
        .position(|action| matches!(action, PromptButton::Ok(_)));
    let main_index = ok_index.or_else(|| match non_cancel.as_slice() {
        [] => None,
        [only] => Some(*only),
        _ if !cancel_indices.is_empty() => Some(non_cancel[0]),
        _ => non_cancel.last().copied(),
    });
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
        if let Some(ix) = self.actions.iter().position(is_cancel_button) {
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

    fn action_button(&self, index: usize, style: ButtonStyle, cx: &mut Context<Self>) -> Button {
        let label = self.actions[index].label().clone();
        Button::new(index, label)
            .size(ButtonSize::Medium)
            .style(style)
            .track_focus(&self.action_focus_handles[index])
            .on_click(cx.listener(move |_, _, _window, cx| {
                cx.emit(PromptResponse(index));
            }))
    }

    fn footer(&self, cx: &mut Context<Self>) -> ModalFooter {
        let buttons = arrange_prompt_buttons(&self.actions);
        let mut footer = ModalFooter::new().button_gap(px(8.));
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
                    .id("prompt-detail")
                    .w_full()
                    .max_h(vh(0.5, window))
                    .px(px(12.))
                    .py(px(8.))
                    .vertical_scrollbar_for(&self.detail_scroll, window, cx)
                    .child(div().w_full().min_w_0().child(MarkdownElement::new(
                        detail,
                        markdown_style(false, window, cx),
                    ))),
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
    use super::*;
    use gpui::{Empty, TestAppContext};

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
        assert_eq!(answer.try_recv().ok().flatten(), Some(1));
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
}
