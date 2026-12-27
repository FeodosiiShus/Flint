use editor::{Editor, EditorEvent};
use gpui::{
    App, ClickEvent, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    Keystroke, MouseDownEvent, Pixels, Point, SharedString, Subscription, Window, anchored, px,
};
use ui::{
    ButtonLike, ButtonSize, ButtonStyle, Icon, IconName, exact_icon_size, prelude::*, waiting_color,
};
use workspace::ModalView;

use crate::UsagesSession;

const WINDOW_MARGIN: Pixels = px(8.);
const HORIZONTAL_PADDING: Pixels = px(11.);
const VERTICAL_PADDING: Pixels = px(7.);
const LINE_GAP: Pixels = px(4.);
const LINK_GAP: Pixels = px(6.);
const FIND_OPTIONS_LABEL: &str = "Find Options…";
const DARK_LINK_LIGHTENING: f32 = 0.25;

fn link_color(cx: &App) -> Hsla {
    let accent = cx.theme().colors().text_accent;
    if cx.theme().appearance().is_light() {
        accent
    } else {
        accent.blend(gpui::white().opacity(DARK_LINK_LIGHTENING))
    }
}

pub(crate) struct HintContent {
    pub(crate) message: SharedString,
    pub(crate) warning: bool,
    pub(crate) second_invocation: Option<SharedString>,
    pub(crate) find_options_binding: Option<ui::KeyBinding>,
    pub(crate) session: UsagesSession,
}

pub(crate) struct UsagesHint {
    content: HintContent,
    position: Point<Pixels>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl UsagesHint {
    pub(crate) fn new(
        content: HintContent,
        position: Point<Pixels>,
        editor: Entity<Editor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = window
            .focused(cx)
            .unwrap_or_else(|| editor.read(cx).focus_handle(cx));
        let editor_subscription = cx.subscribe(&editor, |_, _, event: &EditorEvent, cx| {
            if hides_hint(event) {
                cx.emit(DismissEvent);
            }
        });
        cx.defer_in(window, |this, _, cx| {
            let keystroke_subscription = cx.observe_keystrokes(|_, event, _, cx| {
                if !is_standalone_modifier(&event.keystroke) {
                    cx.emit(DismissEvent);
                }
            });
            this._subscriptions.push(keystroke_subscription);
        });
        Self {
            content,
            position,
            focus_handle,
            _subscriptions: vec![editor_subscription],
        }
    }

    pub(crate) fn session(&self) -> &UsagesSession {
        &self.content.session
    }

    fn open_find_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.content.session.clone();
        cx.emit(DismissEvent);
        crate::show_find_usages_dialog(session, window, cx);
    }
}

fn hides_hint(event: &EditorEvent) -> bool {
    match event {
        EditorEvent::Edited { .. } | EditorEvent::BufferEdited => true,
        EditorEvent::ScrollPositionChanged { local, autoscroll } => *local && !*autoscroll,
        EditorEvent::SelectionsChanged { local } => *local,
        _ => false,
    }
}

fn is_standalone_modifier(keystroke: &Keystroke) -> bool {
    keystroke.key_char.is_none()
        && !keystroke.modifiers.modified()
        && matches!(
            keystroke.key.as_str(),
            "shift" | "control" | "alt" | "platform" | "function"
        )
}

impl EventEmitter<DismissEvent> for UsagesHint {}

impl Focusable for UsagesHint {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ModalView for UsagesHint {
    fn render_bare(&self) -> bool {
        true
    }
}

impl Render for UsagesHint {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let warning = self.content.warning;
        anchored()
            .position(self.position)
            .snap_to_window_with_margin(WINDOW_MARGIN)
            .child(
                h_flex()
                    .id("usages-hint")
                    .occlude()
                    .popup_surface(cx)
                    .overflow_hidden()
                    .items_start()
                    .gap(px(8.))
                    .px(HORIZONTAL_PADDING)
                    .py(VERTICAL_PADDING)
                    .on_mouse_down_out(
                        cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(DismissEvent)),
                    )
                    .child(
                        h_flex().flex_none().pt(px(2.)).child(
                            Icon::new(if warning {
                                IconName::Warning
                            } else {
                                IconName::Info
                            })
                            .size(exact_icon_size(px(16.), window.rem_size()))
                            .color(if warning {
                                waiting_color(cx)
                            } else {
                                Color::Custom(link_color(cx))
                            }),
                        ),
                    )
                    .child(
                        v_flex()
                            .flex_none()
                            .gap(LINE_GAP)
                            .child(
                                div()
                                    .debug_selector(|| "usages-hint-message".into())
                                    .child(Label::new(self.content.message.clone())),
                            )
                            .when_some(self.content.second_invocation.clone(), |this, text| {
                                this.child(
                                    div()
                                        .debug_selector(|| "usages-hint-second-invocation".into())
                                        .child(Label::new(text)),
                                )
                            })
                            .child(
                                h_flex()
                                    .flex_none()
                                    .gap(LINK_GAP)
                                    .child(
                                        div().flex_none().ml(px(-4.)).child(
                                            ButtonLike::new("usages-hint-find-options")
                                                .size(ButtonSize::None)
                                                .height(px(20.).into())
                                                .style(ButtonStyle::Transparent)
                                                .tab_index(0isize)
                                                .aria_role(gpui::Role::Link)
                                                .aria_label(FIND_OPTIONS_LABEL)
                                                .on_click(cx.listener(
                                                    |this, _: &ClickEvent, window, cx| {
                                                        this.open_find_options(window, cx)
                                                    },
                                                ))
                                                .child(
                                                    Label::new(FIND_OPTIONS_LABEL)
                                                        .color(Color::Custom(link_color(cx))),
                                                ),
                                        ),
                                    )
                                    .when_some(
                                        self.content.find_options_binding.clone(),
                                        |this, key_binding| this.child(key_binding),
                                    ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod test_support;
