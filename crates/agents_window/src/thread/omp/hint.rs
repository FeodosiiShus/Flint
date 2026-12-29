use super::super::AgentThread;

impl AgentThread {
    pub(in crate::thread) fn after_omp_message(&mut self, text: &str) {
        self.clear_terminal_hint();
        self.capture_omp_loop_prompt(text);
    }
}
