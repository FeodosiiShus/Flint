use super::{
    KiroState, LONGEST_STEERING_MARKER, STEERING_MARKER_START, steering_marker_close,
    strip_final_steering_markers, trailing_steering_prefix,
};
use crate::thread::{AgentThread, ThreadEntry, activity::SentMessage};

impl AgentThread {
    pub(in crate::thread) fn kiro_visible_text(&mut self, chunk: &str) -> String {
        let Some(kiro) = self.kiro.as_mut() else {
            return chunk.to_string();
        };
        let visible = kiro_visible_text_around_steering(kiro, &self.sent_messages, chunk);
        if visible.trim().is_empty()
            && !matches!(
                self.entries.last(),
                Some(ThreadEntry::Assistant { text, .. }) if !text.trim().is_empty()
            )
        {
            return String::new();
        }
        visible
    }
}

fn kiro_visible_text_around_steering(
    kiro: &mut KiroState,
    sent_messages: &[SentMessage],
    chunk: &str,
) -> String {
    let longest_marker = LONGEST_STEERING_MARKER
        + sent_messages
            .iter()
            .map(|sent| sent.text.len())
            .max()
            .unwrap_or_default();
    let mut buffer = std::mem::take(&mut kiro.visible_tail);
    buffer.push_str(chunk);
    let mut visible = String::new();
    loop {
        let Some(start) = buffer.find(STEERING_MARKER_START) else {
            let hold = trailing_steering_prefix(&buffer);
            let split = buffer.len() - hold;
            visible.push_str(&buffer[..split]);
            kiro.visible_tail = buffer[split..].to_string();
            return visible;
        };
        visible.push_str(&buffer[..start]);
        if let Some(close) = steering_marker_close(&buffer, start, sent_messages) {
            buffer = buffer[close + 1..].to_string();
            continue;
        }
        if buffer.len() - start > longest_marker {
            visible.push_str(&strip_final_steering_markers(
                &buffer[start..],
                sent_messages,
            ));
            return visible;
        }
        kiro.visible_tail = buffer[start..].to_string();
        return visible;
    }
}
