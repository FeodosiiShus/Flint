//! Messages that join the running turn.

use std::cmp::Ordering;

use super::*;

impl AgentThread {
    /// Hands a message, which the last entry shows, to the running turn. When
    /// the turn has already ended, or the agent turns the message down, it
    /// waits for a turn of its own.
    pub(super) fn steer(&mut self, message: UserMessage, cx: &mut Context<Self>) {
        let joining = self.note_joining_message();
        let (Some(connection), Some(session_id)) = (
            self.connection.as_ref().map(Rc::downgrade),
            self.session_id.clone(),
        ) else {
            self.queue_refused_message(joining, message, cx);
            return;
        };
        self.note_sent_message(&message.text);
        cx.emit(ThreadEvent::MessageSent);
        let prompt = self.prompt_blocks(&message, cx);
        // Detached, so it holds the connection only while sending: an agent
        // that never answers must not stay running after its thread is gone.
        cx.spawn(async move |this, cx| {
            let prompt = prompt.await;
            let Some(connection) = connection.upgrade() else {
                return;
            };
            let response = connection.request::<_, Value>(
                STEERING_METHOD,
                serde_json::json!({
                    "sessionId": session_id.0.as_ref(),
                    "prompt": prompt,
                    "_meta": {"steering": {"idleBehavior": "promptRequired"}},
                }),
            );
            drop(connection);
            let response = response.await;
            this.update(cx, |this, cx| {
                let outcome = match &response {
                    Ok(response) => response.get("outcome").and_then(Value::as_str),
                    Err(error) => {
                        log::info!("the agent did not take a message mid-turn: {error:#}");
                        if acp::is_method_missing(error) {
                            this.supports_steering = false;
                        }
                        None
                    }
                };
                if matches!(outcome, Some("injected" | "startedNewTurn")) {
                    this.take_joining_message(joining);
                    if let Some(turn) = &mut this.turn {
                        turn.generation.note_steered(cx.background_executor().now());
                    }
                } else {
                    this.queue_refused_message(joining, message, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Notes that the message the last entry shows is on its way into the
    /// running turn. The id it returns tells the message when the agent took
    /// it or not.
    pub(super) fn note_joining_message(&mut self) -> usize {
        self.next_joining_message += 1;
        let send_now = std::mem::take(&mut self.send_now_joining);
        self.joining_messages.push(JoiningMessage {
            id: self.next_joining_message,
            entry: self.entries.len().saturating_sub(1),
            send_now,
            turn_started: self.turn.as_ref().map(|turn| turn.started),
        });
        self.note_unread_message();
        self.next_joining_message
    }

    /// omp reads a message that joins a turn only once its running model call and that call's
    /// tools are over, and tells nobody when. If that call has not said anything yet, its answer
    /// is still to come and belongs above the message.
    fn note_unread_message(&mut self) {
        if self.harness != Harness::Omp || self.unread_message.is_some() {
            return;
        }
        let Some(index) = self.entries.len().checked_sub(1) else {
            return;
        };
        let earlier = &self.entries[..index];
        let tool_runs = earlier.iter().any(|entry| {
            matches!(
                entry,
                ThreadEntry::Tool(tool) if !tool.background
                    && matches!(tool.status, ToolCallStatus::Pending | ToolCallStatus::InProgress)
            )
        });
        if !tool_runs && !matches!(earlier.last(), Some(ThreadEntry::Assistant { .. })) {
            self.unread_message = Some(index);
        }
    }

    /// Adds a new message of the agent, above the ones it was written without.
    pub(super) fn start_answer(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(first) = self.unread_message.take() else {
            self.push_assistant_text(text, cx);
            return;
        };
        // After a tool of the running call omp has read them before it writes this.
        let was_read = self
            .entries
            .iter()
            .skip(first)
            .any(|entry| matches!(entry, ThreadEntry::Tool(_)));
        if was_read {
            self.move_messages_to_end(first);
            self.push_assistant_text(text, cx);
        } else {
            self.push_assistant_text(text, cx);
            self.move_messages_to_end(first);
        }
    }

    fn move_messages_to_end(&mut self, first: usize) {
        let is_message = |entry: &ThreadEntry| matches!(entry, ThreadEntry::User { .. });
        let count = self
            .entries
            .iter()
            .skip(first)
            .filter(|entry| is_message(entry))
            .count();
        for _ in 0..count {
            let Some(offset) = self.entries.iter().skip(first).position(is_message) else {
                return;
            };
            self.move_entry_to_end(first + offset);
        }
    }

    pub(super) fn move_entry_to_end(&mut self, index: usize) {
        let last = self.entries.len().saturating_sub(1);
        let moved = |entry: usize| match entry.cmp(&index) {
            Ordering::Less => entry,
            Ordering::Equal => last,
            Ordering::Greater => entry - 1,
        };
        for joining in &mut self.joining_messages {
            joining.entry = moved(joining.entry);
        }
        for sent in &mut self.sent_messages {
            sent.entry = sent.entry.map(moved);
        }
        self.reported_message = self
            .reported_message
            .take()
            .map(|(entry, id)| (moved(entry), id));
        self.turn_files_ends.retain(|_, (end, prompt)| {
            if *end == index || *prompt == index {
                return false;
            }
            *end = moved(*end);
            *prompt = moved(*prompt);
            true
        });
        self.entries.move_to_end(index);
    }

    /// The message that was on its way into a turn. `None` when the thread has
    /// left the session meanwhile.
    pub(super) fn take_joining_message(&mut self, id: usize) -> Option<JoiningMessage> {
        let index = self
            .joining_messages
            .iter()
            .position(|joining| joining.id == id)?;
        Some(self.joining_messages.remove(index))
    }

    /// Queues a message the running turn did not take, and shows it again only
    /// when it is sent.
    pub(super) fn queue_refused_message(
        &mut self,
        joining: usize,
        message: UserMessage,
        cx: &mut Context<Self>,
    ) {
        let Some(joining) = self.take_joining_message(joining) else {
            return;
        };
        self.remove_entry(joining.entry);
        if joining.send_now {
            self.queue.push_front(message);
            let still_runs = self
                .turn
                .as_ref()
                .is_some_and(|turn| Some(turn.started) == joining.turn_started);
            if self.can_start_turn() {
                self.run_waiting_work(cx);
            } else if still_runs && !self.is_stopping() && !self.queue.waits_for_the_user() {
                self.stop_turn(cx);
            }
        } else {
            self.queue.push(message);
            self.run_waiting_work(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
