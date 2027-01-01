use gpui::{Context, Entity, Window};

use super::{AgentThread, AgentsWindow};
use crate::harness::Harness;
use util::ResultExt as _;

impl AgentsWindow {
    pub(super) fn set_show_running_session(
        &self,
        thread: &Entity<AgentThread>,
        harness: Harness,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents_window = cx.weak_entity();
        let window_handle = window.window_handle();
        thread.update(cx, |thread, cx| {
            let own_thread = cx.entity_id();
            thread.set_show_running_session(move |session_id, cx| {
                let running = agents_window
                    .read_with(cx, |this, cx| {
                        this.kept_session(harness, session_id, own_thread, cx)
                    })
                    .ok()
                    .flatten();
                if let Some(id) = running {
                    let agents_window = agents_window.clone();
                    cx.defer(move |cx| {
                        window_handle
                            .update(cx, |_, window, cx| {
                                agents_window.update(cx, |this, cx| {
                                    this.activate_session(Some(id), window, cx)
                                })
                            })
                            .log_err();
                    });
                }
                running.is_some()
            });
        });
    }
}
