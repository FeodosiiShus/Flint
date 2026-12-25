//! Messages that wait for the running turn to end, in the order they go out.

use std::{collections::VecDeque, sync::Arc};

use gpui::{Context, Image, SharedString};

use super::{AgentThread, ThreadEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct QueuedMessageId(pub(crate) usize);

/// A message and the images that go with it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserMessage {
    pub text: SharedString,
    pub images: Vec<Arc<Image>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueuedMessage {
    pub id: QueuedMessageId,
    pub message: UserMessage,
}

#[derive(Default)]
pub struct MessageQueue {
    messages: VecDeque<QueuedMessage>,
    /// Set by Stop and by a turn that failed: the messages stay until the user
    /// sends one.
    is_paused: bool,
    /// A message the user is changing, which must not go out half done.
    edited: Option<QueuedMessageId>,
    next_id: usize,
    has_changed: bool,
}

impl From<String> for UserMessage {
    fn from(text: String) -> Self {
        Self {
            text: text.into(),
            images: Vec::new(),
        }
    }
}

impl MessageQueue {
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &QueuedMessage> {
        self.messages.iter()
    }

    /// The message the user is changing.
    pub fn edited(&self) -> Option<QueuedMessageId> {
        self.edited
    }

    /// Whether the messages wait for the user instead of the turn's end.
    pub fn is_paused(&self) -> bool {
        self.is_paused && !self.is_empty()
    }

    pub(super) fn waits_for_the_user(&self) -> bool {
        self.is_paused
    }

    fn position(&self, id: QueuedMessageId) -> Option<usize> {
        self.messages.iter().position(|queued| queued.id == id)
    }

    pub(super) fn push(&mut self, message: UserMessage) {
        let id = QueuedMessageId(self.next_id);
        self.next_id += 1;
        self.messages.push_back(QueuedMessage { id, message });
        self.has_changed = true;
    }

    pub(super) fn push_front(&mut self, message: UserMessage) {
        let id = QueuedMessageId(self.next_id);
        self.next_id += 1;
        self.messages.push_front(QueuedMessage { id, message });
        self.has_changed = true;
    }

    /// The next message to go out by itself.
    pub(super) fn pop(&mut self) -> Option<UserMessage> {
        let next = self.messages.front()?;
        if self.is_paused || self.edited == Some(next.id) {
            return None;
        }
        self.has_changed = true;
        self.messages.pop_front().map(|queued| queued.message)
    }

    fn remove(&mut self, id: QueuedMessageId) -> Option<UserMessage> {
        let queued = self.messages.remove(self.position(id)?)?;
        self.edited = self.edited.filter(|edited| *edited != id);
        self.has_changed = true;
        Some(queued.message)
    }

    /// Returns whether the message was still there.
    fn move_to_front(&mut self, id: QueuedMessageId) -> bool {
        let queued = self
            .position(id)
            .and_then(|index| self.messages.remove(index));
        let Some(queued) = queued else {
            return false;
        };
        self.messages.push_front(queued);
        self.edited = self.edited.filter(|edited| *edited != id);
        self.has_changed = true;
        true
    }

    pub(super) fn pause(&mut self) {
        self.has_changed |= !self.is_paused && !self.is_empty();
        self.is_paused = true;
    }

    pub(super) fn resume(&mut self) {
        self.has_changed |= self.is_paused && !self.is_empty();
        self.is_paused = false;
    }

    /// Puts the messages of `earlier`, which waited longer, before these.
    /// They get new ids, as `earlier` may be another thread's.
    pub(super) fn put_back(&mut self, mut earlier: MessageQueue) {
        if earlier.is_empty() {
            return;
        }
        if self.is_empty() {
            self.is_paused = earlier.is_paused;
        }
        for queued in &mut earlier.messages {
            queued.id = QueuedMessageId(self.next_id);
            self.next_id += 1;
        }
        earlier.messages.append(&mut self.messages);
        self.messages = earlier.messages;
        self.has_changed = true;
    }

    /// Empties the queue, returning what it held.
    pub(super) fn take(&mut self) -> MessageQueue {
        self.has_changed |= !self.is_empty();
        self.edited = None;
        MessageQueue {
            messages: std::mem::take(&mut self.messages),
            is_paused: self.is_paused,
            edited: None,
            next_id: self.next_id,
            has_changed: false,
        }
    }

    pub(super) fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.has_changed)
    }
}

impl AgentThread {
    /// The messages that wait to be sent. None of them is in the transcript.
    pub fn queue(&self) -> &MessageQueue {
        &self.queue
    }

    /// Takes a message out of the queue, for the composer or for good.
    pub fn remove_queued_message(
        &mut self,
        id: QueuedMessageId,
        cx: &mut Context<Self>,
    ) -> Option<UserMessage> {
        let message = self.queue.remove(id);
        // The one behind it may have waited only for this one to be edited.
        self.run_waiting_work(cx);
        self.publish(cx);
        message
    }

    /// Moves a message `step` places towards the end of the queue, or towards its start.
    pub fn move_queued_message(
        &mut self,
        id: QueuedMessageId,
        step: isize,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.queue.position(id) else {
            return;
        };
        let Some(target) = index
            .checked_add_signed(step)
            .filter(|target| *target < self.queue.messages.len())
        else {
            return;
        };
        if let Some(queued) = self.queue.messages.remove(index) {
            self.queue.messages.insert(target, queued);
        }
        self.queue.has_changed = true;
        // It may have been behind the one that is being changed.
        self.run_waiting_work(cx);
        self.publish(cx);
    }

    /// Keeps a message from being sent while the user changes it, until
    /// [`Self::finish_queued_edit`]. Returns it as it is.
    pub fn begin_queued_edit(
        &mut self,
        id: QueuedMessageId,
        cx: &mut Context<Self>,
    ) -> Option<UserMessage> {
        let message = self
            .queue
            .messages
            .get(self.queue.position(id)?)?
            .message
            .clone();
        self.queue.edited = Some(id);
        self.queue.has_changed = true;
        self.publish(cx);
        Some(message)
    }

    /// Ends the change of a message, which is left as it was without `changed`,
    /// and dropped when nothing is left of it.
    pub fn finish_queued_edit(&mut self, changed: Option<UserMessage>, cx: &mut Context<Self>) {
        let Some(id) = self.queue.edited.take() else {
            return;
        };
        self.queue.has_changed = true;
        if let Some(UserMessage { text, images }) = changed
            && let Some(index) = self.queue.position(id)
            && let Some(queued) = self.queue.messages.get_mut(index)
        {
            let text = text.trim();
            if text.is_empty() && images.is_empty() {
                self.queue.messages.remove(index);
            } else {
                queued.message = UserMessage {
                    text: text.to_string().into(),
                    images,
                };
            }
        }
        self.run_waiting_work(cx);
        self.publish(cx);
    }

    /// Sends a message before all others: it joins the running turn when the
    /// agent supports that, and ends the turn to start one of its own when it
    /// does not.
    pub fn send_queued_message_now(&mut self, id: QueuedMessageId, cx: &mut Context<Self>) {
        if !self.queue.move_to_front(id) {
            return;
        }
        self.queue.resume();
        if self.can_start_turn() {
            self.run_waiting_work(cx);
        } else if self.turn_takes_messages() {
            let joins = self
                .queue
                .messages
                .front()
                .is_some_and(|queued| self.turn_can_take(&queued.message));
            if joins {
                if let Some(message) = self.queue.pop() {
                    self.join_turn_now(message, cx);
                }
            } else {
                self.stop_turn(cx);
            }
        }
        self.publish(cx);
    }

    /// Takes the messages along to a thread that replaces this one, which
    /// gets them with [`Self::inherit_queue`].
    pub fn take_queue(&mut self, cx: &mut Context<Self>) -> MessageQueue {
        // A message that waits for a sign-in goes along, unless it is one of
        // the unanswered ones, which are sent again anyway.
        if let Some(message) = self.opening_prompt.take()
            && self.unanswered_messages().is_empty()
        {
            self.queue.push_front(message);
        }
        let queue = self.queue.take();
        self.publish(cx);
        queue
    }

    pub fn inherit_queue(&mut self, queue: MessageQueue, cx: &mut Context<Self>) {
        self.queue.put_back(queue);
        self.queue.resume();
        self.run_waiting_work(cx);
        self.publish(cx);
    }

    pub fn restore_paused_messages(&mut self, messages: Vec<UserMessage>, cx: &mut Context<Self>) {
        for message in messages {
            self.queue.push(message);
        }
        self.queue.pause();
        self.publish(cx);
        cx.notify();
    }

    /// The message that waits for the user to sign in, or for the agent that
    /// starts again after that.
    pub fn message_awaiting_sign_in(&self) -> Option<&UserMessage> {
        let restarts = self.harness == crate::harness::Harness::Omp
            && self.status == super::ThreadStatus::Starting;
        if !self.needs_sign_in() && !restarts {
            return None;
        }
        self.opening_prompt
            .as_ref()
            .or_else(|| self.queue.iter().next().map(|queued| &queued.message))
    }

    pub fn unanswered_messages(&self) -> Vec<UserMessage> {
        let answered = self.entries.iter().any(|entry| {
            matches!(
                entry,
                ThreadEntry::Assistant { .. }
                    | ThreadEntry::Thought { .. }
                    | ThreadEntry::Tool(_)
                    | ThreadEntry::Subagent(_)
                    | ThreadEntry::TurnEnd(_)
            )
        });
        if answered {
            return Vec::new();
        }
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| match entry {
                ThreadEntry::User { text } => Some(UserMessage {
                    text: text.clone(),
                    images: self
                        .entries
                        .user_images(index)
                        .map(|images| images.to_vec())
                        .unwrap_or_default(),
                }),
                ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Tool(_)
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_) => None,
            })
            .collect()
    }
}
