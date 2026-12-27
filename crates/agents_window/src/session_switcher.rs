use chrono::Utc;
use gpui::{
    Context, EventEmitter, FocusHandle, Focusable, Modifiers, ModifiersChangedEvent, MouseButton,
    Render, ScrollHandle, SharedString, Window,
};
use menu::{Cancel, Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious};
use ui::{
    ActivityIndicatorKind, GLASS_RADIUS_SMALL, SurfaceMotion, WithScrollbar as _, prelude::*,
};
use zed_actions::agents_window::ToggleSessionSwitcher;

use crate::{
    sidebar::{SessionSummary, format_timestamp, render_activity, row_fills, session_item},
    thread_store::ThreadId,
};

const SWITCHER_WIDTH: Pixels = px(440.);
const SWITCHER_MAX_HEIGHT: Pixels = px(512.);
const SWITCHER_TOP: Pixels = px(80.);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SwitcherEntry {
    pub session: SessionSummary,
    pub project_name: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionSwitcherEvent {
    /// Shows the session while the user is still choosing.
    Preview(ThreadId),
    Confirmed(ThreadId),
    Dismissed,
}

/// The sessions in the order they were last used, shown while the keys that opened it are held.
pub(crate) struct SessionSwitcher {
    focus_handle: FocusHandle,
    entries: Vec<SwitcherEntry>,
    selected_index: usize,
    /// The modifiers whose release confirms, or `None` when it was opened without any.
    held_modifiers: Option<Modifiers>,
    scroll_handle: ScrollHandle,
}

impl EventEmitter<SessionSwitcherEvent> for SessionSwitcher {}

impl Focusable for SessionSwitcher {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SessionSwitcher {
    pub(crate) fn new(
        entries: Vec<SwitcherEntry>,
        selected_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        cx.on_focus_out(&focus_handle, window, |_, _, _, cx| {
            cx.emit(SessionSwitcherEvent::Dismissed)
        })
        .detach();
        // Shift only turns the direction around, so letting go of it keeps the switcher open.
        let held_modifiers = Modifiers {
            shift: false,
            ..window.modifiers()
        };
        let scroll_handle = ScrollHandle::new();
        scroll_handle.scroll_to_item(selected_index);
        Self {
            focus_handle,
            entries,
            selected_index,
            held_modifiers: held_modifiers.modified().then_some(held_modifiers),
            scroll_handle,
        }
    }

    pub(crate) fn selected_session(&self) -> Option<ThreadId> {
        self.entries
            .get(self.selected_index)
            .map(|entry| entry.session.id)
    }

    /// Brings the rows up to date without moving them, since the user is choosing one.
    pub(crate) fn refresh(&mut self, sessions: &[SessionSummary], cx: &mut Context<Self>) {
        let selected = self.selected_session();
        let mut changed = false;
        self.entries.retain_mut(|entry| {
            let session = sessions
                .iter()
                .find(|session| session.id == entry.session.id);
            match session {
                Some(session) if *session == entry.session => true,
                Some(session) => {
                    entry.session = session.clone();
                    changed = true;
                    true
                }
                None => {
                    changed = true;
                    false
                }
            }
        });
        if !changed {
            return;
        }
        self.selected_index = selected
            .and_then(|id| self.entries.iter().position(|entry| entry.session.id == id))
            .unwrap_or_else(|| {
                self.selected_index
                    .min(self.entries.len().saturating_sub(1))
            });
        cx.notify();
    }

    fn select_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.selected_index {
            return;
        }
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        cx.emit(SessionSwitcherEvent::Preview(entry.session.id));
        self.selected_index = index;
        self.scroll_handle.scroll_to_item(index);
        cx.notify();
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let next = self.selected_index + 1;
        self.select_index(if next < self.entries.len() { next } else { 0 }, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let previous = self
            .selected_index
            .checked_sub(1)
            .unwrap_or(self.entries.len().saturating_sub(1));
        self.select_index(previous, cx);
    }

    fn select_first(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        self.select_index(0, cx);
    }

    fn select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        self.select_index(self.entries.len().saturating_sub(1), cx);
    }

    fn step(
        &mut self,
        action: &ToggleSessionSwitcher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action.select_last {
            self.select_previous(&SelectPrevious, window, cx);
        } else {
            self.select_next(&SelectNext, window, cx);
        }
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        self.confirm_selected(cx);
    }

    fn confirm_selected(&mut self, cx: &mut Context<Self>) {
        cx.emit(match self.selected_session() {
            Some(id) => SessionSwitcherEvent::Confirmed(id),
            None => SessionSwitcherEvent::Dismissed,
        });
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(SessionSwitcherEvent::Dismissed);
    }

    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .held_modifiers
            .is_some_and(|held| !held.is_subset_of(&event.modifiers))
        {
            self.held_modifiers = None;
            self.confirm_selected(cx);
        }
    }

    fn render_entry(
        &self,
        index: usize,
        entry: &SwitcherEntry,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let session = &entry.session;
        let id = session.id;
        let choose = move |this: &mut Self, cx: &mut Context<Self>| {
            this.select_index(index, cx);
            this.confirm_selected(cx);
        };
        div()
            .id(id.element("session-switcher-entry"))
            .debug_selector(move || format!("session-switcher-entry-{id}"))
            // macOS reports a click with control held, as it is here, as a right click.
            .on_aux_click(cx.listener(move |this, _, _, cx| choose(this, cx)))
            .child(
                session_item(id.element("session-switcher-item"), session, Vec::new())
                    .fills(row_fills(cx))
                    .radius(GLASS_RADIUS_SMALL)
                    .project_name(entry.project_name.clone())
                    .timestamp(format_timestamp(session.last_interaction, Utc::now()))
                    .when_some(
                        session
                            .activity
                            .filter(|activity| *activity != ActivityIndicatorKind::Closed),
                        |this, activity| this.status_slot(render_activity(id, activity)),
                    )
                    .selected(index == self.selected_index)
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.select_index(index, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| choose(this, cx))),
            )
    }
}

impl Render for SessionSwitcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| self.render_entry(index, entry, cx).into_any_element())
            .collect::<Vec<_>>();
        let popup = v_flex()
            .debug_selector(|| "session-switcher".into())
            .key_context("SessionSwitcher")
            .track_focus(&self.focus_handle)
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::step))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_first))
            .on_action(cx.listener(Self::select_last))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(SWITCHER_WIDTH)
            .p(px(5.))
            .popup_surface(cx)
            .child(
                v_flex()
                    .id("session-switcher-list")
                    .gap(px(2.))
                    .max_h(SWITCHER_MAX_HEIGHT - px(12.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .children(rows),
            )
            .vertical_scrollbar_for(&self.scroll_handle, window, cx);
        div()
            .size_full()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(SessionSwitcherEvent::Dismissed)),
            )
            .child(
                v_flex()
                    .pt(SWITCHER_TOP)
                    .items_center()
                    .child(SurfaceMotion::MENU.present(
                        ("session-switcher", cx.entity_id()),
                        popup,
                        cx,
                    )),
            )
    }
}

#[cfg(test)]
mod tests;
