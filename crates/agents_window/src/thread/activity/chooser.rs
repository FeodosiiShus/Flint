use super::super::{AgentThread, OptionCategory, omp::parse_command};

impl AgentThread {
    pub(super) fn offers_chooser_menu(&self, text: &str) -> bool {
        let Some((name, arguments)) = parse_command(text) else {
            return false;
        };
        let offered = match name {
            "model" => self.offers_menu(OptionCategory::Model),
            "effort" => self.offers_menu(OptionCategory::Thinking),
            _ => false,
        };
        arguments.is_empty() && offered
    }
}
