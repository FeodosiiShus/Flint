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
    SharedString, StyleRefinement, TextStyleRefinement, Window, div, prelude::*,
};
use markdown::{
    CodeBlockRenderer, CopyButtonVisibility, Markdown, MarkdownElement, MarkdownStyle,
    WrapButtonVisibility,
};
use settings::{Settings, SettingsStore};
use theme::ClientDecorationsExt;
use theme_settings::ThemeSettings;
use ui::{
    ButtonCommon, ButtonSize, ButtonStyle, DIALOG_METRICS, DialogWidth, FluentBuilder,
    GLASS_RADIUS_MEDIUM, IconSize, Modal, ModalFooter, ModalHeader, SurfaceMotion, WithScrollbar,
    danger_color, flat_card_fill, link_color, prelude::*, raised_fill, scrim_color, strong_text,
    waiting_color,
};
use util::markdown::{MarkdownEscaped, strip_markdown_detail};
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
    let message_source = MarkdownEscaped(message).to_string();
    let detail_source = detail
        .map(prompt_detail_source)
        .filter(|text| !text.is_empty());
    let renderer = cx.new({
        |cx| {
            let actions: Vec<PromptButton> = actions.to_vec();
            let buttons = arrange_prompt_buttons(&actions);
            let active_action_id = buttons.default_index;
            let action_focus_handles = actions.iter().map(|_| cx.focus_handle()).collect();
            ZedPromptRenderer {
                level,
                message: cx.new(|cx| {
                    Markdown::new(SharedString::new(message_source.as_str()), None, None, cx)
                }),
                actions,
                buttons,
                focus: cx.focus_handle(),
                action_focus_handles,
                active_action_id,
                detail: detail_source.map(|source| {
                    cx.new(|cx| Markdown::new(SharedString::new(source.as_str()), None, None, cx))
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

fn prompt_detail_source(text: &str) -> String {
    match strip_markdown_detail(text) {
        Some(markdown) => markdown.to_string(),
        None => MarkdownEscaped(text).to_string(),
    }
}

pub struct ZedPromptRenderer {
    level: PromptLevel,
    message: Entity<Markdown>,
    actions: Vec<PromptButton>,
    buttons: PromptFooterButtons,
    focus: FocusHandle,
    action_focus_handles: Vec<FocusHandle>,
    active_action_id: usize,
    detail: Option<Entity<Markdown>>,
    detail_scroll: ScrollHandle,
}

struct PromptFooterButtons {
    left: Vec<(usize, ButtonStyle)>,
    right: Vec<(usize, ButtonStyle)>,
    order: Vec<usize>,
    default_index: usize,
}

fn is_cancel_button(button: &PromptButton) -> bool {
    let label = button.label().as_str();
    matches!(button, PromptButton::Cancel(_))
        || label.eq_ignore_ascii_case("cancel")
        || label
            .split_whitespace()
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("keep"))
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
        "delete"
            | "drop"
            | "discard"
            | "reset"
            | "abort"
            | "uncommit"
            | "revert"
            | "close"
            | "restore"
    ) {
        return true;
    }
    if first == "remove" && second != Some("from") {
        return true;
    }
    if first == "force" && matches!(second, Some("delete" | "push")) {
        return true;
    }
    if first == "rebase" && second == Some("anyway") {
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

fn is_destructive_action(action: &PromptButton) -> bool {
    !matches!(action, PromptButton::Cancel(_)) && is_destructive_label(action.label().as_str())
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

fn main_action_index(
    actions: &[PromptButton],
    cancel_indices: &[usize],
    ok_index: Option<usize>,
) -> Option<usize> {
    if let Some(index) = ok_index
        && !is_destructive_action(&actions[index])
    {
        return Some(index);
    }
    let non_cancel: Vec<usize> = (0..actions.len())
        .filter(|index| !cancel_indices.contains(index))
        .collect();
    let safe: Vec<usize> = non_cancel
        .iter()
        .copied()
        .filter(|index| !is_destructive_action(&actions[*index]))
        .collect();
    if !safe.is_empty() {
        return if cancel_indices.is_empty() {
            safe.last().copied()
        } else {
            safe.first().copied()
        };
    }
    if let Some(index) = ok_index {
        return Some(index);
    }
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

fn default_action_index(
    actions: &[PromptButton],
    cancel_indices: &[usize],
    main_index: Option<usize>,
    order: &[usize],
) -> usize {
    if actions.is_empty() {
        return 0;
    }
    if cancel_indices.contains(&0) && ok_action_index(actions).is_none() {
        return 0;
    }
    if let Some(index) = main_index
        && !is_destructive_action(&actions[index])
    {
        return index;
    }
    if let Some(index) = cancel_indices.first() {
        return *index;
    }
    order
        .iter()
        .copied()
        .find(|index| !is_destructive_action(&actions[*index]))
        .unwrap_or(0)
}

fn arrange_prompt_buttons(actions: &[PromptButton]) -> PromptFooterButtons {
    let cancel_indices = cancel_action_indices(actions);
    let ok_index = ok_action_index(actions);
    let main_index = main_action_index(actions, &cancel_indices, ok_index);
    let split_extras = !cancel_indices.is_empty() || ok_index.is_some();
    let cancel_leads = cancel_indices.contains(&0) && ok_index.is_none();
    let mut left = Vec::new();
    let mut right = Vec::new();

    for index in 0..actions.len() {
        if Some(index) == main_index || cancel_indices.contains(&index) {
            continue;
        }
        let destructive = is_destructive_action(&actions[index]);
        if destructive || split_extras {
            let style = if destructive {
                ButtonStyle::Danger
            } else {
                ButtonStyle::Secondary
            };
            left.push((index, style));
        }
    }

    for &index in &cancel_indices {
        right.push((index, ButtonStyle::Secondary));
    }
    if !split_extras {
        for index in 0..actions.len() {
            if Some(index) == main_index
                || cancel_indices.contains(&index)
                || is_destructive_action(&actions[index])
            {
                continue;
            }
            right.push((index, ButtonStyle::Secondary));
        }
    }
    if let Some(index) = main_index {
        let style = if is_destructive_action(&actions[index]) {
            ButtonStyle::Danger
        } else if cancel_leads {
            ButtonStyle::Secondary
        } else {
            ButtonStyle::Primary
        };
        right.push((index, style));
    }

    let order = left
        .iter()
        .chain(right.iter())
        .map(|(index, _)| *index)
        .collect::<Vec<_>>();
    let default_index = default_action_index(actions, &cancel_indices, main_index, &order);
    PromptFooterButtons {
        left,
        right,
        order,
        default_index,
    }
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
        self.select_display_position(0, window, cx);
    }

    fn select_last(&mut self, _: &menu::SelectLast, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.buttons.order.len().saturating_sub(1);
        self.select_display_position(last, window, cx);
    }

    fn select_next(&mut self, _: &menu::SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        let Some(position) = self
            .buttons
            .order
            .iter()
            .position(|index| *index == self.active_action_id)
        else {
            self.select_display_position(0, window, cx);
            return;
        };
        let next = (position + 1) % self.buttons.order.len();
        self.select_display_position(next, window, cx);
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(position) = self
            .buttons
            .order
            .iter()
            .position(|index| *index == self.active_action_id)
        else {
            return;
        };
        let previous = if position == 0 {
            self.buttons.order.len().saturating_sub(1)
        } else {
            position - 1
        };
        self.select_display_position(previous, window, cx);
    }

    fn select_display_position(
        &mut self,
        position: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(&index) = self.buttons.order.get(position) else {
            return;
        };
        self.active_action_id = index;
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
                .color(Color::Custom(link_color(cx))),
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
        let mut footer = ModalFooter::new();
        if !self.buttons.left.is_empty() {
            footer = footer.start_slot(
                h_flex().gap(px(8.)).children(
                    self.buttons
                        .left
                        .iter()
                        .map(|(index, style)| self.action_button(*index, *style, cx)),
                ),
            );
        }
        for (index, style) in &self.buttons.right {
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
                div()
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
                            .child(
                                MarkdownElement::new(detail, markdown_style(false, window, cx))
                                    .code_block_renderer(CodeBlockRenderer::Default {
                                        copy_button_visibility: CopyButtonVisibility::AlwaysVisible,
                                        wrap_button_visibility: WrapButtonVisibility::Hidden,
                                        border: false,
                                    }),
                            ),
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
            div().absolute().size_full().inset_0().bg(scrim_color(cx)),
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
    let colors = cx.theme().colors();
    let font_size = TextSize::Default.pixels(cx).into();

    base_text_style.refine(&TextStyleRefinement {
        font_family: Some(settings.ui_font.family.clone()),
        font_fallbacks: settings.ui_font.fallbacks.clone(),
        font_features: Some(settings.ui_font.features.clone()),
        font_size: Some(font_size),
        line_height: Some(px(20.).into()),
        font_weight: main_message.then_some(FontWeight::SEMIBOLD),
        color: Some(if main_message {
            strong_text(cx)
        } else {
            colors.text_muted
        }),
        ..Default::default()
    });

    let mut code_block = StyleRefinement::default()
        .mt(px(0.))
        .mb(px(12.))
        .px(px(12.))
        .py(px(8.))
        .rounded(GLASS_RADIUS_MEDIUM)
        .bg(flat_card_fill(cx))
        .font_buffer(cx)
        .font_features(settings.buffer_font.features.clone())
        .font_weight(settings.buffer_font.weight)
        .text_size(TextSize::Default.pixels(cx))
        .line_height(px(20.))
        .text_color(colors.editor_foreground);
    code_block.text.font_fallbacks = settings.buffer_font.fallbacks.clone();

    MarkdownStyle {
        base_text_style,
        soft_break_as_hard_break: true,
        selection_background_color: colors.element_selection_background,
        paragraph_line_height: px(20.).into(),
        paragraph_spacing: if main_message { px(0.) } else { px(12.) },
        code_block,
        code_block_overflow_x_scroll: false,
        inline_code: TextStyleRefinement {
            font_family: Some(settings.buffer_font.family.clone()),
            font_fallbacks: settings.buffer_font.fallbacks.clone(),
            font_features: Some(settings.buffer_font.features.clone()),
            font_weight: Some(settings.buffer_font.weight),
            background_color: Some(raised_fill(cx)),
            ..Default::default()
        },
        syntax: cx.theme().syntax().clone(),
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
#[path = "ui_prompt_tests.rs"]
mod tests;
