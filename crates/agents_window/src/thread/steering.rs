//! Messages that join the running turn.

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
        self.next_joining_message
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
