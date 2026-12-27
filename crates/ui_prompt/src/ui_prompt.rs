#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
use gpui::{
    App, Decorations, Entity, EventEmitter, FocusHandle, Focusable, Point, PromptButton,
    PromptHandle, PromptLevel, PromptResponse, RenderablePromptHandle, SharedString,
    TextStyleRefinement, Window, div, prelude::*,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use settings::{Settings, SettingsStore};
use theme::ClientDecorationsExt;
use theme_settings::ThemeSettings;
use ui::{
    DialogButton, DialogWidth, FluentBuilder, Modal, ModalFooter, ModalHeader, Section,
    SurfaceMotion, prelude::*,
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
        |cx| ZedPromptRenderer {
            _level: level,
            message: cx.new(|cx| Markdown::new(SharedString::new(message), None, None, cx)),
            actions: actions.iter().map(|a| a.label().to_string()).collect(),
            focus: cx.focus_handle(),
            active_action_id: 0,
            detail: detail
                .filter(|text| !text.is_empty())
                .map(|text| cx.new(|cx| Markdown::new(SharedString::new(text), None, None, cx))),
        }
    });

    handle.with_view(renderer, window, cx)
}

pub struct ZedPromptRenderer {
    _level: PromptLevel,
    message: Entity<Markdown>,
    actions: Vec<String>,
    focus: FocusHandle,
    active_action_id: usize,
    detail: Option<Entity<Markdown>>,
}

impl ZedPromptRenderer {
    fn confirm(&mut self, _: &menu::Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(self.active_action_id));
    }

    fn cancel(&mut self, _: &menu::Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.actions.iter().position(|a| a == "Cancel") {
            cx.emit(PromptResponse(ix));
        }
    }

    fn select_first(
        &mut self,
        _: &menu::SelectFirst,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_action_id = self.actions.len().saturating_sub(1);
        cx.notify();
    }

    fn select_last(&mut self, _: &menu::SelectLast, _window: &mut Window, cx: &mut Context<Self>) {
        self.active_action_id = 0;
        cx.notify();
    }

    fn select_next(&mut self, _: &menu::SelectNext, _window: &mut Window, cx: &mut Context<Self>) {
        self.active_action_id = (self.active_action_id + 1) % self.actions.len();
        cx.notify();
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_action_id > 0 {
            self.active_action_id -= 1;
        } else {
            self.active_action_id = self.actions.len().saturating_sub(1);
        }
        cx.notify();
    }
}

impl Render for ZedPromptRenderer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = ThemeSettings::get_global(cx);
        let has_cancel_action = self.actions.iter().any(|action| action == "Cancel");

        let footer = self.actions.iter().enumerate().rev().fold(
            ModalFooter::new(),
            |footer, (index, action)| {
                footer.end_button(
                    DialogButton::new(index, action.clone())
                        .default_button(index == self.active_action_id)
                        .on_click(cx.listener(move |_, _, _window, cx| {
                            cx.emit(PromptResponse(index));
                        })),
                )
            },
        );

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
            .font_family(settings.ui_font.family.clone())
            .child(
                Modal::new("prompt", None)
                    .header(
                        ModalHeader::new()
                            .child(div().w_full().child(MarkdownElement::new(
                                self.message.clone(),
                                markdown_style(true, window, cx),
                            )))
                            .show_dismiss_button(has_cancel_action),
                    )
                    .when_some(self.detail.clone(), |modal, detail| {
                        modal.section(Section::new().child(div().w_full().text_ui_xs(cx).child(
                            MarkdownElement::new(detail, markdown_style(false, window, cx)),
                        )))
                    })
                    .footer(footer),
            );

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
                .bg(gpui::black().opacity(0.2)),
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
    let font_size = settings.ui_font_size(cx).into();

    let color = if main_message {
        Color::Default.color(cx)
    } else {
        Color::Muted.color(cx)
    };

    base_text_style.refine(&TextStyleRefinement {
        font_family: Some(settings.ui_font.family.clone()),
        font_size: Some(font_size),
        color: Some(color),
        ..Default::default()
    });

    MarkdownStyle {
        base_text_style,
        selection_background_color: cx.theme().colors().element_selection_background,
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
}
