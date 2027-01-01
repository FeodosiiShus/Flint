//! The subscriptions a session makes on the Agents window: its thread
//! events, the commands it remembers, typing in its message field, and the
//! panels the view opens or closes.

use std::path::PathBuf;

use gpui::{Context, Entity, Subscription, Window};
use workspace::AgentActivityId;

use super::{AgentsWindow, session_events};
use crate::harness::Harness;
use crate::start_prompt;
use crate::thread::AgentThread;
use crate::thread_view::ThreadView;
use crate::title_row;

pub(super) struct SessionParts {
    pub(super) thread: Entity<AgentThread>,
    pub(super) view: Entity<ThreadView>,
    pub(super) composer: Entity<editor::Editor>,
    pub(super) harness: Harness,
    pub(super) activity_id: AgentActivityId,
    pub(super) project_for_observe: PathBuf,
}

/// Wires `parts` to the window: thread events go to
/// [`AgentsWindow::on_thread_event`], commands from any thread are remembered
/// for the next message, typing in the message field notes that the session
/// worked, and the window redraws when the open panels change.
pub(super) fn session_subscriptions(
    parts: SessionParts,
    window: &mut Window,
    cx: &mut Context<AgentsWindow>,
) -> Vec<Subscription> {
    let SessionParts {
        thread,
        view,
        composer,
        harness,
        activity_id,
        project_for_observe,
    } = parts;
    vec![
        cx.subscribe_in(&thread, window, {
            move |this, thread, event, window, cx| {
                this.on_thread_event(
                    &thread,
                    event,
                    session_events::SessionEventContext {
                        harness,
                        activity_id,
                        id: None,
                    },
                    window,
                    cx,
                );
            }
        }),
        // A thread and its view change with every streamed word, so what they show elsewhere
        // is compared before anything else is redrawn.
        cx.observe(&thread, {
            let project = project_for_observe;
            move |this, thread, cx| {
                start_prompt::remember_commands(&thread, &project, cx);
                if let Some(id) = this.session_of(&thread) {
                    this.sync_changed_session(id, cx);
                }
            }
        }),
        cx.subscribe(&composer, {
            let thread_for_composer = thread.clone();
            move |this, _, event: &editor::EditorEvent, cx| {
                if matches!(event, editor::EditorEvent::BufferEdited)
                    && let Some(id) = this.session_of(&thread_for_composer)
                {
                    this.note_session_worked(id, cx);
                    this.schedule_state_save(cx);
                }
            }
        }),
        cx.observe_in(&view, window, {
            let mut shown = title_row::open_panels(view.read(cx), window, cx);
            move |_, view, window, cx| {
                let previous = shown;
                shown = title_row::open_panels(view.read(cx), window, cx);
                if shown != previous {
                    cx.notify();
                }
            }
        }),
    ]
}
