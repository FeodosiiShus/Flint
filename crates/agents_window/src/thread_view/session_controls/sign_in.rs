use gpui::{AnyElement, ClipboardItem, Context};
use ui::{Tooltip, prelude::*};

use super::super::{
    composer::{ComposerArea, ComposerEvent},
    named,
};
use crate::{design, thread::ThreadStatus};

const FAILED_SIGN_IN: &str = "Sign-in failed:";

pub(super) fn render(composer: &ComposerArea, cx: &Context<ComposerArea>) -> Option<AnyElement> {
    let thread = composer.thread.read(cx);
    if !thread.needs_sign_in() {
        return None;
    }
    let terminal_sign_in = thread
        .features
        .auth_methods
        .iter()
        .find(|method| method.terminal_command.is_some())
        .map(|method| method.id.clone());
    let buttons = thread
        .features
        .auth_methods
        .iter()
        .enumerate()
        .map(|(index, method)| {
            let tooltip = method
                .description
                .clone()
                .unwrap_or_else(|| method.name.clone());
            let style = if index == 0 {
                ButtonStyle::Primary
            } else {
                ButtonStyle::Secondary
            };
            let arrow = index == 0 || method.terminal_command.is_some();
            match method.terminal_command.clone() {
                Some(command) => named(
                    format!("sign-in-method-{index}"),
                    Button::new(("sign-in-method", index), method.name.clone())
                        .size(ButtonSize::Medium)
                        .style(style)
                        .when(arrow, |button| {
                            button.start_icon(
                                Icon::new(IconName::ArrowUpRight).size(IconSize::Medium),
                            )
                        })
                        .tooltip(Tooltip::text(format!(
                            "Opens a terminal and copies the sign-in command: {command}"
                        )))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(command.to_string()));
                            cx.emit(ComposerEvent::OpenTerminal);
                        })),
                ),
                None => {
                    let weak_thread = composer.thread.downgrade();
                    let method_id = method.id.clone();
                    named(
                        format!("sign-in-method-{index}"),
                        Button::new(("sign-in-method", index), method.name.clone())
                            .size(ButtonSize::Medium)
                            .style(style)
                            .when(arrow, |button| {
                                button.start_icon(
                                    Icon::new(IconName::ArrowUpRight).size(IconSize::Medium),
                                )
                            })
                            .tooltip(Tooltip::text(tooltip))
                            .on_click(move |_, _, cx| {
                                weak_thread
                                    .update(cx, |thread, cx| thread.sign_in(method_id.clone(), cx))
                                    .ok();
                            }),
                    )
                }
            }
        });
    let answers = h_flex()
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .flex_wrap()
        .children(buttons)
        .when_some(terminal_sign_in, |this, method_id| {
            let weak_thread = composer.thread.downgrade();
            this.child(named(
                "sign-in-done",
                Button::new("sign-in-done", "I've signed in")
                    .size(ButtonSize::Medium)
                    .style(ButtonStyle::Secondary)
                    .tooltip(Tooltip::text("Start the session again"))
                    .on_click(move |_, _, cx| {
                        weak_thread
                            .update(cx, |thread, cx| thread.sign_in(method_id.clone(), cx))
                            .ok();
                    }),
            ))
        });
    let message = match &thread.status {
        ThreadStatus::Failed(reason) if reason.starts_with(FAILED_SIGN_IN) => Some((
            SharedString::new_static("The sign-in ended without an answer. Try it again."),
            Color::Custom(ui::danger_color(cx)),
        )),
        _ if thread.awaits_first_answer() || !thread.queue().is_empty() => Some((
            SharedString::new_static("Your message is sent as soon as you are signed in."),
            Color::Muted,
        )),
        _ => None,
    };
    Some(
        design::question_card(cx)
            .w_full()
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        Icon::new(IconName::Lock)
                            .size(IconSize::Medium)
                            .color(Color::Custom(ui::link_color(cx))),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(format!("Sign in to {}", thread.harness.name()))
                                .size(LabelSize::Custom(rems_from_px(15_f32)))
                                .color(design::question_title_color(cx))
                                .truncate(),
                        ),
                    ),
            )
            .when_some(message, |card, (text, color)| {
                card.child(Label::new(text).size(LabelSize::Default).color(color))
            })
            .child(answers)
            .into_any_element(),
    )
}
