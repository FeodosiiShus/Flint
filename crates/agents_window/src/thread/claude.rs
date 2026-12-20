//! What the terminals of Claude Code and Codex do that their ACP adapters
//! leave to the client.
//!
//! Shift+Tab steps through the modes: Claude Code's permission modes, and
//! Codex's collaboration modes (Default and Plan), which codex-acp offers as
//! its `collaboration_mode` option.
//!
//! `ultrathink` raises the turn it is typed in to `xhigh` effort. The CLI does
//! that only when its host sends `ultrathink_typed: true` with the user
//! message, and claude-agent-acp (0.118.1) sends no such field: over ACP the
//! word only adds the CLI's "think harder" notice. The adapter does take
//! effort changes through its `effort` config option between turns, so the
//! raise is made there, before the turn, and undone after it.

use gpui::{Context, SharedString};

use super::{AgentThread, OptionCategory, OptionSource, ThreadOption, keywords};
use crate::harness::Harness;

/// The effort Claude Code runs an `ultrathink` turn at.
const ULTRATHINK_EFFORT: &str = "xhigh";
/// The effort option's row that names no level.
const DEFAULT_EFFORT: &str = "default";

/// The effort raised for one turn, to undo once it ends.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct EffortRaise {
    option_id: SharedString,
    previous: SharedString,
    raised: SharedString,
}

/// Whether `text` says `ultrathink` the way Claude Code reads it: as a whole
/// word, in any case.
pub fn says_ultrathink(text: &str) -> bool {
    keywords::keyword_letters(Harness::ClaudeCode, text)
        .iter()
        .any(|letter| {
            text.get(letter.range.start..)
                .and_then(|rest| rest.get(..ULTRATHINK_WORD.len()))
                .is_some_and(|word| word.eq_ignore_ascii_case(ULTRATHINK_WORD))
        })
}

const ULTRATHINK_WORD: &str = "ultrathink";

/// The level `option` should run a turn at that says `ultrathink`, when it is
/// higher than the level chosen now. Levels are listed lowest first, as
/// Claude Code lists them; "Default" names none and counts as lower.
pub fn ultrathink_level(option: &ThreadOption) -> Option<SharedString> {
    let levels = option
        .choices
        .iter()
        .filter(|choice| choice.value != DEFAULT_EFFORT)
        .map(|choice| &choice.value)
        .collect::<Vec<_>>();
    let target = levels
        .iter()
        .position(|level| level.as_ref() == ULTRATHINK_EFFORT)?;
    let current = levels.iter().position(|level| **level == option.current);
    match current {
        Some(current) if current >= target => None,
        _ => levels.get(target).map(|level| (*level).clone()),
    }
}

/// What Flint tells claude-agent-acp beyond the protocol: that it shows
/// terminal sign-ins, so the adapter lists its logins with the command they
/// run.
pub fn client_meta() -> serde_json::Map<String, serde_json::Value> {
    serde_json::Map::from_iter([("terminal-auth".to_string(), serde_json::Value::Bool(true))])
}

/// The option codex-acp offers Codex's collaboration modes as.
const CODEX_COLLABORATION_MODE: &str = "collaboration_mode";

impl AgentThread {
    /// The option Shift+Tab steps through.
    fn cycled_option(&self) -> Option<&ThreadOption> {
        let mode = || {
            self.options
                .iter()
                .find(|option| option.category == OptionCategory::Mode)
        };
        match self.harness {
            Harness::Codex => self
                .options
                .iter()
                .find(|option| option.id == CODEX_COLLABORATION_MODE)
                .or_else(mode),
            _ => mode(),
        }
    }

    /// Picks the mode after the current one, in the agent's order.
    pub fn cycle_mode(&mut self, cx: &mut Context<Self>) {
        let Some(option) = self.cycled_option() else {
            return;
        };
        if option.choices.len() < 2 {
            return;
        }
        let next = option
            .choices
            .iter()
            .position(|choice| choice.value == option.current)
            .map_or(0, |index| (index + 1) % option.choices.len());
        let Some(choice) = option.choices.get(next) else {
            return;
        };
        let (option_id, value) = (option.id.clone(), choice.value.clone());
        self.set_option(&option_id, value, cx);
    }

    /// Raises Claude Code's effort for a turn whose prompt says
    /// `ultrathink`. Returns the request to send before the prompt.
    pub(super) fn raise_effort_for(&mut self, text: &str) -> Option<super::OptionRequest> {
        if self.harness != Harness::ClaudeCode || !says_ultrathink(text) {
            return None;
        }
        let option = self.options.iter().find(|option| {
            option.category == OptionCategory::Thinking
                && option.source == OptionSource::ConfigOption
        })?;
        let raised = ultrathink_level(option)?;
        let option_id = option.id.clone();
        let request = self.option_request(option.source, option_id.clone(), raised.clone())?;
        let previous = self.choose(&option_id, raised.clone())?;
        self.effort_raise = Some(EffortRaise {
            option_id,
            previous,
            raised,
        });
        Some(request)
    }

    /// Puts back the effort an `ultrathink` turn raised, unless the user
    /// chose another one meanwhile.
    pub(super) fn restore_effort(&mut self, cx: &mut Context<Self>) {
        let Some(raise) = self.effort_raise.take() else {
            return;
        };
        let still_raised = self
            .options
            .iter()
            .any(|option| option.id == raise.option_id && option.current == raise.raised);
        if still_raised {
            self.set_option(&raise.option_id, raise.previous, cx);
        }
    }

    /// Forgets a raise the agent refused, showing the level it runs.
    pub(super) fn drop_effort_raise(&mut self) {
        if let Some(raise) = self.effort_raise.take() {
            self.choose(&raise.option_id, raise.previous);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thread::OptionChoice;

    fn effort(current: &str) -> ThreadOption {
        ThreadOption {
            id: "effort".into(),
            name: "Effort".into(),
            category: OptionCategory::Thinking,
            current: current.to_string().into(),
            choices: ["default", "low", "medium", "high", "xhigh", "max"]
                .into_iter()
                .map(|value| OptionChoice {
                    value: value.into(),
                    name: value.into(),
                    description: None,
                    group: None,
                })
                .collect(),
            source: OptionSource::ConfigOption,
        }
    }

    #[test]
    fn ultrathink_is_read_as_claude_code_reads_it() {
        assert!(says_ultrathink("please ultrathink about this"));
        assert!(says_ultrathink("ULTRATHINK."));
        assert!(!says_ultrathink("ultrathinking is not the word"));
        assert!(!says_ultrathink("ultracode only"));
        assert!(!says_ultrathink("nothing special"));
    }

    #[test]
    fn ultrathink_raises_lower_levels_to_xhigh_only() {
        for current in ["default", "low", "medium", "high"] {
            assert_eq!(
                ultrathink_level(&effort(current)).as_deref(),
                Some("xhigh"),
                "{current}"
            );
        }
        assert_eq!(ultrathink_level(&effort("xhigh")), None);
        assert_eq!(ultrathink_level(&effort("max")), None);
        let mut without_xhigh = effort("low");
        without_xhigh
            .choices
            .retain(|choice| choice.value != "xhigh" && choice.value != "max");
        assert_eq!(
            ultrathink_level(&without_xhigh),
            None,
            "a model without xhigh keeps its level"
        );
    }

    #[test]
    fn ultrathink_is_found_at_the_edges_and_among_other_words() {
        assert!(says_ultrathink("ultrathink"));
        assert!(says_ultrathink("fix the build, ultrathink"));
        assert!(says_ultrathink("uLtRaThInK\nplease"));
        assert!(says_ultrathink("ultracode and ultrathink"));
        assert!(says_ultrathink("run `ultrathink`"));
        assert!(!says_ultrathink(""));
        assert!(!says_ultrathink("ultrathink2 _ultrathink"));
    }

    #[test]
    fn an_unknown_or_missing_level_is_raised_when_xhigh_exists() {
        assert_eq!(
            ultrathink_level(&effort("turbo")).as_deref(),
            Some("xhigh"),
            "a level the list does not name counts as lower"
        );
        let mut empty = effort("default");
        empty.choices.clear();
        assert_eq!(ultrathink_level(&empty), None);
    }

    #[test]
    fn says_ultrathink_only_as_its_own_word() {
        for text in [
            "ultrathink",
            "Ultrathink!",
            "(ultrathink)",
            "a\nULTRATHINK\nb",
            "🎉 ultrathink 🎉",
        ] {
            assert!(says_ultrathink(text), "{text}");
        }
        for text in [
            "ultrathinks",
            "preultrathink",
            "ultra think",
            "ultracode",
            "ultrathink_",
            "",
            "   ",
        ] {
            assert!(!says_ultrathink(text), "{text}");
        }
    }

    #[test]
    fn ultracode_alone_raises_nothing() {
        assert!(!says_ultrathink("ultracode please"));
    }

    #[test]
    fn the_default_row_never_counts_as_a_level() {
        let mut only_default_and_xhigh = effort("default");
        only_default_and_xhigh
            .choices
            .retain(|choice| choice.value == "default" || choice.value == "xhigh");
        assert_eq!(
            ultrathink_level(&only_default_and_xhigh).as_deref(),
            Some("xhigh")
        );
        let mut current_xhigh = only_default_and_xhigh.clone();
        current_xhigh.current = "xhigh".into();
        assert_eq!(ultrathink_level(&current_xhigh), None);
    }

    #[test]
    fn the_agents_order_decides_which_levels_are_lower() {
        let mut highest_first = effort("max");
        highest_first.choices.reverse();
        assert_eq!(
            ultrathink_level(&highest_first).as_deref(),
            Some("xhigh"),
            "listed before xhigh, max counts as lower"
        );
        highest_first.current = "low".into();
        assert_eq!(ultrathink_level(&highest_first), None);
    }

    #[test]
    fn the_client_says_it_shows_terminal_sign_ins() {
        let meta = client_meta();
        assert_eq!(meta.len(), 1);
        assert_eq!(
            meta.get("terminal-auth"),
            Some(&serde_json::Value::Bool(true))
        );
    }

    macro_rules! claude_ext_says {
        ($name:ident, $text:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(says_ultrathink($text), $expected, "{:?}", $text);
            }
        };
    }

    claude_ext_says!(claude_ext_says_plain, "ultrathink", true);
    claude_ext_says!(claude_ext_says_upper, "ULTRATHINK", true);
    claude_ext_says!(claude_ext_says_mixed_case, "UltraThink", true);
    claude_ext_says!(claude_ext_says_period, "ultrathink.", true);
    claude_ext_says!(claude_ext_says_bang, "ultrathink!", true);
    claude_ext_says!(claude_ext_says_comma, "ultrathink,", true);
    claude_ext_says!(claude_ext_says_parens, "(ultrathink)", true);
    claude_ext_says!(claude_ext_says_brackets, "[ultrathink]", true);
    claude_ext_says!(claude_ext_says_quotes, "\"ultrathink\"", true);
    claude_ext_says!(claude_ext_says_backticks, "`ultrathink`", true);
    claude_ext_says!(claude_ext_says_between_words, "a ultrathink b", true);
    claude_ext_says!(claude_ext_says_own_line, "line1\nultrathink\nline2", true);
    claude_ext_says!(claude_ext_says_tab_after, "ultrathink\t", true);
    claude_ext_says!(claude_ext_says_cyrillic_surround, "ж ultrathink ж", true);
    claude_ext_says!(claude_ext_says_emoji_surround, "🎉ultrathink🎉", true);
    claude_ext_says!(
        claude_ext_says_with_ultracode,
        "ultrathink? and ultracode",
        true
    );
    claude_ext_says!(claude_ext_says_ellipsis, "prefix ultrathink...", true);
    claude_ext_says!(claude_ext_says_dash_after, "ultrathink-", true);
    claude_ext_says!(claude_ext_says_suffix_ing, "ultrathinking", false);
    claude_ext_says!(claude_ext_says_prefix, "preultrathink", false);
    claude_ext_says!(claude_ext_says_digit_after, "ultrathink2", false);
    claude_ext_says!(claude_ext_says_digit_before, "2ultrathink", false);
    claude_ext_says!(claude_ext_says_underscore_after, "ultrathink_", false);
    claude_ext_says!(claude_ext_says_underscore_before, "_ultrathink", false);
    claude_ext_says!(claude_ext_says_space_inside, "ultra think", false);
    claude_ext_says!(claude_ext_says_hyphen_inside, "ultra-think", false);
    claude_ext_says!(claude_ext_says_only_ultracode, "ultracode", false);
    claude_ext_says!(claude_ext_says_empty, "", false);
    claude_ext_says!(claude_ext_says_blank, "   ", false);
    claude_ext_says!(
        claude_ext_says_cyrillic_letter_attached,
        "ultrathinkа",
        false
    );

    macro_rules! claude_ext_level {
        ($name:ident, $current:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(ultrathink_level(&effort($current)).as_deref(), $expected);
            }
        };
    }

    claude_ext_level!(claude_ext_level_default, "default", Some("xhigh"));
    claude_ext_level!(claude_ext_level_low, "low", Some("xhigh"));
    claude_ext_level!(claude_ext_level_medium, "medium", Some("xhigh"));
    claude_ext_level!(claude_ext_level_high, "high", Some("xhigh"));
    claude_ext_level!(claude_ext_level_xhigh, "xhigh", None);
    claude_ext_level!(claude_ext_level_max, "max", None);
    claude_ext_level!(claude_ext_level_unknown, "turbo", Some("xhigh"));
    claude_ext_level!(claude_ext_level_unset, "unset", Some("xhigh"));

    #[test]
    fn claude_ext_level_without_xhigh_does_nothing() {
        let mut option = effort("low");
        option.choices.retain(|choice| choice.value != "xhigh");
        assert_eq!(ultrathink_level(&option), None);
    }

    #[test]
    fn claude_ext_level_requires_exact_xhigh_value() {
        let mut option = effort("low");
        for choice in &mut option.choices {
            if choice.value == "xhigh" {
                choice.value = "XHIGH".into();
                choice.name = "XHIGH".into();
            }
        }
        assert_eq!(ultrathink_level(&option), None);
    }

    #[test]
    fn claude_ext_level_ignores_default_row_when_comparing() {
        let mut option = effort("default");
        option
            .choices
            .retain(|choice| choice.value == "default" || choice.value == "low");
        option.choices.push(OptionChoice {
            value: "xhigh".into(),
            name: "Extra High".into(),
            description: None,
            group: None,
        });
        assert_eq!(ultrathink_level(&option).as_deref(), Some("xhigh"));
    }

    #[test]
    fn claude_ext_level_with_only_xhigh_and_current_xhigh_is_none() {
        let mut option = effort("xhigh");
        option.choices.retain(|choice| choice.value == "xhigh");
        assert_eq!(ultrathink_level(&option), None);
    }

    #[test]
    fn claude_ext_level_with_only_xhigh_and_default_current_raises() {
        let mut option = effort("default");
        option.choices.retain(|choice| choice.value == "xhigh");
        assert_eq!(ultrathink_level(&option).as_deref(), Some("xhigh"));
    }

    #[test]
    fn claude_ext_level_uses_choice_value_not_name() {
        let mut option = effort("low");
        option.choices[1].value = "renamed".into();
        option.choices[1].name = "xhigh".into();
        option.choices.push(OptionChoice {
            value: "xhigh".into(),
            name: "Extra High".into(),
            description: None,
            group: None,
        });
        assert_eq!(ultrathink_level(&option).as_deref(), Some("xhigh"));
    }

    #[test]
    fn claude_ext_level_reversed_order_treats_later_rows_as_lower() {
        let mut option = effort("xhigh");
        option.choices.reverse();
        assert_eq!(ultrathink_level(&option), None);
        option.current = "low".into();
        assert_eq!(ultrathink_level(&option), None);
        option.current = "max".into();
        assert_eq!(ultrathink_level(&option).as_deref(), Some("xhigh"));
    }

    #[test]
    fn claude_ext_level_with_duplicate_xhigh_uses_first() {
        let mut option = effort("low");
        option.choices.push(OptionChoice {
            value: "xhigh".into(),
            name: "Second xhigh".into(),
            description: None,
            group: None,
        });
        assert_eq!(ultrathink_level(&option).as_deref(), Some("xhigh"));
        option.current = "xhigh".into();
        assert_eq!(ultrathink_level(&option), None);
    }

    #[test]
    fn claude_ext_level_with_empty_choices_is_none() {
        let mut option = effort("default");
        option.choices.clear();
        assert_eq!(ultrathink_level(&option), None);
    }

    #[test]
    fn claude_ext_level_without_default_choice_ignores_default_current() {
        let mut option = effort("default");
        option.choices.retain(|choice| choice.value != "default");
        assert_eq!(ultrathink_level(&option).as_deref(), Some("xhigh"));
    }

    #[test]
    fn claude_ext_level_respects_current_below_target_when_reordered() {
        let mut option = effort("low");
        option.choices = ["xhigh", "low"]
            .into_iter()
            .map(|value| OptionChoice {
                value: value.into(),
                name: value.into(),
                description: None,
                group: None,
            })
            .collect();
        option.current = "low".into();
        assert_eq!(ultrathink_level(&option), None);
        option.current = "xhigh".into();
        assert_eq!(ultrathink_level(&option), None);
    }

    #[test]
    fn claude_ext_level_max_before_xhigh_is_raised() {
        let mut option = effort("max");
        option.choices = ["max", "xhigh", "low"]
            .into_iter()
            .map(|value| OptionChoice {
                value: value.into(),
                name: value.into(),
                description: None,
                group: None,
            })
            .collect();
        option.current = "max".into();
        assert_eq!(ultrathink_level(&option).as_deref(), Some("xhigh"));
    }

    #[test]
    fn claude_ext_level_default_choice_anywhere_is_excluded() {
        let mut option = effort("low");
        option.choices = ["low", "default", "xhigh", "max"]
            .into_iter()
            .map(|value| OptionChoice {
                value: value.into(),
                name: value.into(),
                description: None,
                group: None,
            })
            .collect();
        option.current = "low".into();
        assert_eq!(ultrathink_level(&option).as_deref(), Some("xhigh"));
        option.current = "max".into();
        assert_eq!(ultrathink_level(&option), None);
    }

    #[test]
    fn claude_ext_client_meta_is_a_fresh_map_each_call() {
        let mut first = client_meta();
        first.insert("extra".into(), serde_json::Value::Bool(true));
        let second = client_meta();
        assert_eq!(second.len(), 1);
        assert_eq!(
            second.get("terminal-auth"),
            Some(&serde_json::Value::Bool(true))
        );
        assert!(second.get("extra").is_none());
    }

    #[test]
    fn claude_ext_client_meta_has_no_other_keys() {
        let meta = client_meta();
        assert_eq!(
            meta.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(),
            ["terminal-auth"]
        );
        assert_eq!(
            serde_json::Value::Object(meta),
            serde_json::json!({"terminal-auth": true})
        );
    }

    #[test]
    fn claude_ext_says_finds_ultrathink_after_other_keywords() {
        assert!(says_ultrathink("ultracode then ultrathink"));
        assert!(says_ultrathink("ultrathink then ultracode"));
    }

    #[test]
    fn claude_ext_says_rejects_non_ascii_lookalike() {
        assert!(!says_ultrathink("ultrаthink"));
        assert!(says_ultrathink("ultrathink"));
    }
}
