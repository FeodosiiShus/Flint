use super::{AgentThread, ThreadEntry, message_queue::UserMessage};
use gpui::Context;

impl AgentThread {
    pub(super) fn run_opening_prompt(&mut self, prompt: UserMessage, cx: &mut Context<Self>) {
        let text = prompt.text.as_str();
        if self.runs_kiro_command_now(text) || self.is_omp_local_command(text) {
            let opening_entry = self.entries.iter().rposition(|entry| {
                matches!(entry, ThreadEntry::User { text: shown } if shown.as_str() == text)
            });
            let ran = self.run_kiro_command(text, cx) || self.run_omp_local_command(text, cx);
            if ran {
                if let Some(index) = opening_entry
                    && self.entries.get(index).is_some_and(|entry| {
                        matches!(entry, ThreadEntry::User { text: shown } if shown.as_str() == text)
                    })
                {
                    self.remove_entry(index);
                }
                if !prompt.images.is_empty() {
                    self.push_notice(
                        "Images do not go with this command, so it left them out.",
                        false,
                    );
                }
                cx.notify();
                return;
            }
        }
        self.run_turn(prompt, cx);
    }
}
