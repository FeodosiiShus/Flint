//! Messages that wait for the running turn to end, in the order they go out.

use std::{collections::VecDeque, ops::Deref, sync::Arc};

use gpui::{Context, Image, SharedString};

use super::{AgentThread, ThreadEntry, ThreadStatus, activity::Loading};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct QueuedMessageId(pub(crate) usize);

#[derive(Debug, Clone, PartialEq)]
pub struct NamedImage {
    pub image: Arc<Image>,
    pub name: Option<SharedString>,
}

impl NamedImage {
    pub fn new(image: Arc<Image>) -> Self {
        Self { image, name: None }
    }
}

impl Deref for NamedImage {
    type Target = Image;

    fn deref(&self) -> &Image {
        &self.image
    }
}

/// A message and the images that go with it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserMessage {
    pub text: SharedString,
    pub images: Vec<NamedImage>,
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
    /// Paused only because the agent is gone, so the messages go on with the next one.
    waits_for_agent: bool,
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
        self.waits_for_agent = false;
    }

    /// Holds the messages until another agent takes them over. The ones that wait for the user
    /// already go on doing so.
    pub(super) fn pause_for_agent(&mut self) {
        if !self.is_paused {
            self.pause();
            self.waits_for_agent = true;
        }
    }

    pub(super) fn resume(&mut self) {
        self.has_changed |= self.is_paused && !self.is_empty();
        self.is_paused = false;
        self.waits_for_agent = false;
    }

    /// Puts the messages of `earlier`, which waited longer, before these.
    /// They get new ids, as `earlier` may be another thread's.
    pub(super) fn put_back(&mut self, mut earlier: MessageQueue) {
        if earlier.is_empty() {
            return;
        }
        if self.is_empty() {
            self.is_paused = earlier.is_paused;
            self.waits_for_agent = earlier.waits_for_agent;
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
            waits_for_agent: self.waits_for_agent,
            edited: None,
            next_id: self.next_id,
            has_changed: false,
        }
    }

    pub(super) fn into_messages(self) -> Vec<UserMessage> {
        self.messages
            .into_iter()
            .map(|queued| queued.message)
            .collect()
    }

    pub(super) fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.has_changed)
    }
}

impl AgentThread {
    pub(crate) fn attach_pictures(&mut self, images: Vec<NamedImage>) {
        if self.may_accept_images() {
            self.pending_images.extend(images);
        }
    }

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

    /// Keeps a change that is not finished, for a thread that replaces this one. The messages wait
    /// for the user then.
    pub fn suspend_queued_edit(&mut self, changed: UserMessage, cx: &mut Context<Self>) {
        if self.queue.edited.is_some() {
            self.queue.pause();
            self.finish_queued_edit(Some(changed), cx);
        }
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

    /// Goes on with the messages of a thread this one replaces, unless they waited for the user.
    pub fn inherit_queue(&mut self, queue: MessageQueue, cx: &mut Context<Self>) {
        let goes_on = queue.waits_for_agent;
        self.queue.put_back(queue);
        if goes_on {
            self.queue.resume();
        }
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

    /// What the user wrote and no agent took, apart from the messages in the queue: what waits for
    /// a session to open or for a sign-in, what a dead agent left without an answer, and what
    /// waits in the session before the one being opened.
    pub fn untaken_messages(&self) -> Vec<UserMessage> {
        let mut messages = match (&self.opening_prompt, &self.status) {
            (Some(message), _) => vec![message.clone()],
            (None, ThreadStatus::Failed(_) | ThreadStatus::Closed(_)) => self.unanswered_messages(),
            (
                None,
                ThreadStatus::Starting
                | ThreadStatus::Idle
                | ThreadStatus::Working { .. }
                | ThreadStatus::NeedsApproval,
            ) => Vec::new(),
        };
        if let Some(Loading::Switch(previous) | Loading::Reload(previous)) = &self.loading {
            messages.extend(previous.opening_prompt.clone());
            messages.extend(previous.queue.iter().map(|queued| queued.message.clone()));
        }
        messages
    }

    /// Takes the messages that waited in the session this thread left for another one.
    pub fn take_left_messages(&mut self) -> Vec<UserMessage> {
        std::mem::take(&mut self.left_messages)
    }

    fn last_answer(&self) -> Option<usize> {
        // A turn that ended leaves its end here even when it shows no entry
        // of its own; a turn still running has answer entries but its end
        // is not here yet, so its messages stay unanswered.
        let ended = self.entries.last_answered_end();
        let shown = self.entries.iter().rposition(|entry| {
            matches!(
                entry,
                ThreadEntry::Assistant { .. }
                    | ThreadEntry::Thought { .. }
                    | ThreadEntry::Tool(_)
                    | ThreadEntry::Subagent(_)
                    | ThreadEntry::TurnEnd(_)
            )
        });
        match (ended, shown) {
            (Some(end), Some(shown)) => Some(end.max(shown)),
            (Some(end), None) => Some(end),
            (None, shown) => shown,
        }
    }

    pub(super) fn last_user_entry(&self) -> Option<usize> {
        self.entries
            .iter()
            .rposition(|entry| matches!(entry, ThreadEntry::User { .. }))
    }

    pub fn has_answers(&self) -> bool {
        self.last_answer().is_some()
    }

    /// The messages the agent gave no answer to. In a conversation that has answers these are only
    /// the ones it died over: how the earlier turns ended was up to the agent or the user.
    pub fn unanswered_messages(&self) -> Vec<UserMessage> {
        // A turn the agent died over is cut off at its prompt, even when it
        // streamed an answer before dying: the prompt itself is unanswered
        // and comes first, ahead of anything after the last answered end.
        let first = match (self.last_answer(), self.cut_off_at) {
            (None, _) => 0,
            (Some(_), None) => return Vec::new(),
            (Some(answer), Some(cut_off)) => cut_off.min(answer + 1),
        };
        self.entries
            .iter()
            .enumerate()
            .skip(first)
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
