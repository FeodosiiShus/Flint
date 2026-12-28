use gpui::{App, Div, FocusHandle, Stateful, Window, black};
use ui::{AlertModal, ModalFooter, prelude::*};

use super::finish::{ConfirmationIcon, ConfirmationText};

pub(crate) const CONFIRMATION_KEY_CONTEXT: &str = "MergeConfirmation";
const SCRIM_OPACITY: f32 = 0.28;

fn confirmation_icon(icon: ConfirmationIcon) -> Icon {
    match icon {
        ConfirmationIcon::Warning => Icon::new(IconName::Warning).color(Color::Warning),
        ConfirmationIcon::Question => Icon::new(IconName::Info).color(Color::Accent),
    }
}

/// The focus of the two answers of a question, which Tab moves between.
pub(crate) struct AnswerFocus {
    pub(crate) no: FocusHandle,
    pub(crate) yes: FocusHandle,
}

impl AnswerFocus {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            no: cx.focus_handle(),
            yes: cx.focus_handle(),
        }
    }

    pub(crate) fn move_focus(&self, forward: bool, window: &mut Window, cx: &mut App) {
        let target = if self.no.is_focused(window) {
            &self.yes
        } else if self.yes.is_focused(window) || forward {
            &self.no
        } else {
            &self.yes
        };
        window.focus(target, cx);
    }
}

pub(crate) fn render_confirmation(
    text: &ConfirmationText,
    focus_handle: &FocusHandle,
    answers: &AnswerFocus,
    yes_style: ButtonStyle,
    on_yes: impl Fn(&mut Window, &mut App) + 'static,
    on_no: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let yes_button = Button::new("merge-confirmation-yes", text.yes_label.clone())
        .size(ButtonSize::Medium)
        .style(yes_style)
        .track_focus(&answers.yes)
        .on_click(move |_, window, cx| on_yes(window, cx));
    let no_button = Button::new("merge-confirmation-no", text.no_label.clone())
        .size(ButtonSize::Medium)
        .style(ButtonStyle::Secondary)
        .track_focus(&answers.no)
        .on_click(move |_, window, cx| on_no(window, cx));
    let mut modal = AlertModal::new("merge-confirmation-dialog")
        .title(text.title.clone())
        .child(text.message.clone())
        .footer(
            ModalFooter::new().end_button(no_button).end_button(
                div()
                    .debug_selector(|| "merge-confirmation-yes".into())
                    .child(yes_button),
            ),
        );
    if let Some(icon) = text.icon {
        modal = modal.icon(confirmation_icon(icon));
    }
    div()
        .id("merge-confirmation")
        .key_context(CONFIRMATION_KEY_CONTEXT)
        .track_focus(focus_handle)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .bg(black().opacity(SCRIM_OPACITY))
        .child(modal)
}
