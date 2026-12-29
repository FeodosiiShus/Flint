use super::{AgentThread, ThreadEntry, message_queue::UserMessage};
use gpui::Context;

impl AgentThread {
    fn runs_view_command(&self, text: &str) -> bool {
        self.runs_chooser_command(text)
            || self.runs_kiro_view_command(text)
            || self.flint_command(text).is_some()
    }

    fn opening_entry_index(&self, text: &str) -> Option<usize> {
        self.entries.iter().rposition(
            |entry| matches!(entry, ThreadEntry::User { text: shown } if shown.as_str() == text),
        )
    }

    pub(super) fn run_opening_prompt(&mut self, prompt: UserMessage, cx: &mut Context<Self>) {
        if self.runs_view_command(prompt.text.as_str()) {
            self.opening_prompt = Some(prompt);
            return;
        }
        let text = prompt.text.as_str();
        if self.runs_kiro_command_now(text) || self.is_omp_local_command(text) {
            let opening_entry = self.opening_entry_index(text);
            if let Some(index) = opening_entry {
                self.remove_entry(index);
            }
            let attached_images =
                std::mem::replace(&mut self.pending_images, prompt.images.clone());
            let ran = self.run_kiro_command(text, cx) || self.run_omp_local_command(text, cx);
            let unused_images = std::mem::replace(&mut self.pending_images, attached_images);
            if ran {
                if !unused_images.is_empty() {
                    self.push_notice(
                        "Images do not go with this command, so it left them out.",
                        false,
                    );
                }
                cx.notify();
                self.run_waiting_work(cx);
                return;
            }
            if opening_entry.is_some() {
                self.push_user_message(&prompt);
            }
        }
        self.run_turn(prompt, cx);
    }

    pub(crate) fn take_opening_view_command(&mut self) -> Option<UserMessage> {
        if !self.can_start_turn() {
            return None;
        }
        let is_view = self
            .opening_prompt
            .as_ref()
            .is_some_and(|prompt| self.runs_view_command(prompt.text.as_str()));
        if !is_view {
            return None;
        }
        let prompt = self.opening_prompt.take()?;
        if let Some(index) = self.opening_entry_index(prompt.text.as_str()) {
            self.remove_entry(index);
        }
        Some(prompt)
    }

    pub(crate) fn restore_opening_prompt(&mut self, prompt: UserMessage) {
        self.push_user_message(&prompt);
        self.opening_prompt = Some(prompt);
    }

    pub(crate) fn finish_opening_view_command(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.run_waiting_work(cx);
    }
}
