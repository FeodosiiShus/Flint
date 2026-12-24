use super::*;

fn command(name: &str) -> SlashCommand {
    SlashCommand {
        name: name.into(),
        description: SharedString::default(),
        hint: None,
    }
}

fn names(commands: Vec<SlashCommand>) -> Vec<String> {
    commands
        .into_iter()
        .map(|command| command.name.to_string())
        .collect()
}

#[test]
fn commands_match_by_prefix_before_substring() {
    let commands = [
        command("model"),
        command("review"),
        command("compact"),
        command("$deploy"),
        command("$review-pr"),
    ];
    assert_eq!(
        names(commands_matching("/", &commands)),
        ["model", "review", "compact"],
        "a bare slash lists every command but no skills"
    );
    assert_eq!(
        names(commands_matching("/RE", &commands)),
        ["review"],
        "matching ignores case"
    );
    assert_eq!(
        names(commands_matching("/o", &commands)),
        ["model", "compact"],
        "names containing the query follow names starting with it"
    );
    assert_eq!(
        names(commands_matching("$", &commands)),
        ["$deploy", "$review-pr"],
        "a dollar lists only skills"
    );
    assert_eq!(names(commands_matching("$rev", &commands)), ["$review-pr"]);
    assert!(commands_matching("/review now", &commands).is_empty());
    assert!(commands_matching("review", &commands).is_empty());
    assert!(commands_matching("/zzz", &commands).is_empty());
    assert!(commands_matching("/", &[]).is_empty());
}

#[test]
fn caret_tags_offer_only_routed_models() {
    assert!(model_tags(None, "").is_empty());
    let option = ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: crate::thread::OptionCategory::Model,
        current: "anthropic/claude-opus-4-5".into(),
        choices: vec![
            crate::thread::OptionChoice {
                value: "anthropic/claude-opus-4-5".into(),
                name: "Claude Opus 4.5".into(),
                description: None,
                group: None,
            },
            crate::thread::OptionChoice {
                value: "default".into(),
                name: "Default".into(),
                description: None,
                group: None,
            },
            crate::thread::OptionChoice {
                value: "openai/gpt-5".into(),
                name: "GPT-5".into(),
                description: None,
                group: None,
            },
        ],
        source: crate::thread::OptionSource::ConfigOption,
    };
    let values = |query: &str| {
        model_tags(Some(&option), query)
            .into_iter()
            .filter_map(|suggestion| match suggestion {
                Suggestion::Model { value, .. } => Some(value.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(values(""), ["anthropic/claude-opus-4-5", "openai/gpt-5"]);
    assert_eq!(values("GPT"), ["openai/gpt-5"], "names match too");
    assert_eq!(values("openai/"), ["openai/gpt-5"]);
    assert!(values("gemini").is_empty());
}

#[test]
fn the_mention_index_is_fresh_for_twenty_seconds() {
    let built = Instant::now();
    assert!(!mention_index_is_fresh(None, built));
    assert!(mention_index_is_fresh(Some(built), built));
    assert!(mention_index_is_fresh(
        Some(built),
        built + MENTION_INDEX_LIFETIME - Duration::from_millis(1)
    ));
    assert!(!mention_index_is_fresh(
        Some(built),
        built + MENTION_INDEX_LIFETIME
    ));
    assert!(
        mention_index_is_fresh(Some(built + Duration::from_secs(5)), built),
        "a clock that goes back keeps the index"
    );
}

#[test]
fn commands_match_without_regard_to_case() {
    let commands = vec![command("Compact"), command("model")];
    assert_eq!(names(commands_matching("/COMP", &commands)), ["Compact"]);
    assert_eq!(
        names(commands_matching("/", &commands)),
        ["Compact", "model"]
    );
}

#[test]
fn skills_and_commands_are_offered_apart() {
    let commands = vec![command("review"), command("$review")];
    assert_eq!(names(commands_matching("/rev", &commands)), ["review"]);
    assert_eq!(names(commands_matching("$", &commands)), ["$review"]);
}

#[test]
fn any_whitespace_closes_the_command_list() {
    let commands = vec![command("model")];
    for text in ["/model ", "/mo\tdel", "/model\n", " /model"] {
        assert!(commands_matching(text, &commands).is_empty(), "{text:?}");
    }
    assert!(commands_matching("", &commands).is_empty());
}

#[test]
fn commands_keep_the_agents_order_within_each_rank() {
    let commands = vec![
        command("zeta-model"),
        command("model-b"),
        command("model-a"),
        command("amodel"),
    ];
    assert_eq!(
        names(commands_matching("/model", &commands)),
        ["model-b", "model-a", "zeta-model", "amodel"]
    );
}

#[test]
fn unicode_command_names_match() {
    let commands = vec![command("ревью")];
    assert_eq!(names(commands_matching("/РЕВ", &commands)), ["ревью"]);
}

#[test]
fn model_tags_are_capped() {
    let option = ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: crate::thread::OptionCategory::Model,
        current: "".into(),
        choices: (0..200)
            .map(|index| crate::thread::OptionChoice {
                value: format!("p/m{index}").into(),
                name: format!("M{index}").into(),
                description: None,
                group: None,
            })
            .collect(),
        source: crate::thread::OptionSource::ConfigOption,
    };
    assert_eq!(model_tags(Some(&option), "").len(), MAX_MODEL_SUGGESTIONS);
}

#[test]
fn the_selection_wraps_around_the_list() {
    assert_eq!(stepped_selection(0, 1, 3), 1);
    assert_eq!(stepped_selection(2, 1, 3), 0);
    assert_eq!(stepped_selection(0, -1, 3), 2);
    assert_eq!(stepped_selection(1, -1, 3), 0);
    assert_eq!(stepped_selection(0, 7, 3), 1);
    assert_eq!(stepped_selection(0, -7, 3), 2);
}

#[test]
fn an_empty_list_has_nothing_to_select() {
    assert_eq!(stepped_selection(0, 1, 0), 0);
    assert_eq!(stepped_selection(5, -1, 0), 0);
}

#[test]
fn a_one_row_list_stays_on_its_row() {
    assert_eq!(stepped_selection(0, 1, 1), 0);
    assert_eq!(stepped_selection(0, -1, 1), 0);
}

#[test]
fn a_stale_selection_past_the_end_wraps_into_the_list() {
    assert_eq!(stepped_selection(10, 1, 3), 2);
    assert_eq!(stepped_selection(usize::MAX, 1, 3), 1);
}

#[test]
fn huge_steps_do_not_overflow() {
    assert!(stepped_selection(2, isize::MAX, 3) < 3);
    assert!(stepped_selection(0, isize::MIN, 3) < 3);
}

#[test]
fn accepted_commands_are_followed_by_a_space() {
    assert_eq!(
        suggestion_text(&Suggestion::Command(command("compact"))),
        "/compact "
    );
    assert_eq!(
        suggestion_text(&Suggestion::Command(command("$review"))),
        "$review "
    );
}

#[test]
fn accepted_files_are_mentions() {
    let file = |path: &str| Suggestion::File {
        path: path.to_string().into(),
        positions: vec![0],
    };
    assert_eq!(suggestion_text(&file("src/a.rs")), "@src/a.rs ");
    assert_eq!(suggestion_text(&file("my notes.md")), "@\"my notes.md\" ");
}

#[test]
fn accepted_models_are_caret_tags() {
    let model = Suggestion::Model {
        value: "anthropic/claude".into(),
        name: "Claude".into(),
    };
    assert_eq!(suggestion_text(&model), "^anthropic/claude ");
}

#[test]
fn commands_matching_bare_slash_lists_commands_only() {
    let commands = [command("alpha"), command("$skill")];
    assert_eq!(names(commands_matching("/", &commands)), ["alpha"]);
}

#[test]
fn commands_matching_bare_dollar_lists_skills_only() {
    let commands = [command("alpha"), command("$skill")];
    assert_eq!(names(commands_matching("$", &commands)), ["$skill"]);
}

#[test]
fn commands_matching_prefix_before_substring() {
    let commands = [command("xprefix"), command("prefix")];
    assert_eq!(
        names(commands_matching("/pre", &commands)),
        ["prefix", "xprefix"]
    );
}

#[test]
fn commands_matching_case_insensitive() {
    let commands = [command("Model")];
    assert_eq!(names(commands_matching("/MOD", &commands)), ["Model"]);
}

#[test]
fn commands_matching_requires_slash_or_dollar() {
    let commands = [command("model")];
    assert!(commands_matching("model", &commands).is_empty());
    assert!(commands_matching("", &commands).is_empty());
}

#[test]
fn commands_matching_rejects_inner_whitespace() {
    let commands = [command("model")];
    assert!(commands_matching("/mo del", &commands).is_empty());
    assert!(commands_matching("/model\t", &commands).is_empty());
    assert!(commands_matching("/model\n", &commands).is_empty());
}

#[test]
fn commands_matching_empty_query_returns_all_ranked() {
    let commands = [command("b"), command("a")];
    assert_eq!(names(commands_matching("/", &commands)), ["b", "a"]);
}

#[test]
fn commands_matching_unicode_lowercase() {
    let commands = [command("Модель")];
    assert_eq!(names(commands_matching("/МОД", &commands)), ["Модель"]);
}

#[test]
fn commands_matching_skill_prefix_returns_only_matching_skill() {
    let commands = [command("$review"), command("$preview")];
    assert_eq!(names(commands_matching("$rev", &commands)), ["$review"]);
    assert_eq!(names(commands_matching("$pre", &commands)), ["$preview"]);
}

#[test]
fn commands_matching_dollar_query_without_match_is_empty() {
    let commands = [command("$deploy")];
    assert!(commands_matching("$xyz", &commands).is_empty());
}

fn routed_option() -> ThreadOption {
    ThreadOption {
        id: "model".into(),
        name: "Model".into(),
        category: crate::thread::OptionCategory::Model,
        current: "p/one".into(),
        choices: vec![
            crate::thread::OptionChoice {
                value: "p/one".into(),
                name: "One".into(),
                description: None,
                group: None,
            },
            crate::thread::OptionChoice {
                value: "q/two".into(),
                name: "Two".into(),
                description: None,
                group: None,
            },
            crate::thread::OptionChoice {
                value: "plain".into(),
                name: "Plain".into(),
                description: None,
                group: None,
            },
        ],
        source: crate::thread::OptionSource::ConfigOption,
    }
}

fn tag_values(suggestions: Vec<Suggestion>) -> Vec<String> {
    suggestions
        .into_iter()
        .filter_map(|suggestion| match suggestion {
            Suggestion::Model { value, .. } => Some(value.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn model_tags_none_option_is_empty() {
    assert!(model_tags(None, "p").is_empty());
}

#[test]
fn model_tags_skip_choices_without_provider_slash() {
    assert_eq!(
        tag_values(model_tags(Some(&routed_option()), "")),
        ["p/one", "q/two"]
    );
}

#[test]
fn model_tags_match_value_without_case() {
    assert_eq!(
        tag_values(model_tags(Some(&routed_option()), "Q/")),
        ["q/two"]
    );
}

#[test]
fn model_tags_match_display_name() {
    assert_eq!(
        tag_values(model_tags(Some(&routed_option()), "one")),
        ["p/one"]
    );
}

#[test]
fn model_tags_no_match_is_empty() {
    assert!(model_tags(Some(&routed_option()), "zzz").is_empty());
}

#[test]
fn stepped_selection_step_zero_stays() {
    assert_eq!(stepped_selection(2, 0, 5), 2);
}

#[test]
fn stepped_selection_negative_wrap_from_start() {
    assert_eq!(stepped_selection(0, -1, 5), 4);
}

#[test]
fn stepped_selection_large_negative_step() {
    assert_eq!(stepped_selection(1, -6, 5), 0);
}

#[test]
fn stepped_selection_count_larger_than_isize() {
    assert_eq!(stepped_selection(3, 1, usize::MAX), 0);
}

#[test]
fn suggestion_text_model_has_trailing_space() {
    let model = Suggestion::Model {
        value: "p/m".into(),
        name: "M".into(),
    };
    assert_eq!(suggestion_text(&model), "^p/m ");
}

#[test]
fn suggestion_text_file_unicode_path() {
    let file = Suggestion::File {
        path: "src/файл.rs".into(),
        positions: Vec::new(),
    };
    assert_eq!(suggestion_text(&file), "@src/файл.rs ");
}

#[gpui::test]
fn matches_on_the_selected_row_are_not_drawn_in_the_accent(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        workspace::AppState::test(cx);
        let highlight = selected_match_highlight(cx);
        assert_eq!(highlight.color, Some(cx.theme().colors().text));
        assert_ne!(highlight.color, Some(cx.theme().colors().text_accent));
        assert_eq!(highlight.font_weight, Some(FontWeight::BOLD));
    });
}
