use std::path::PathBuf;

use super::*;
use crate::thread::{FileDiff, MessageSpeed, SubagentStatus};

#[test]
fn token_counts_read_like_omp() {
    assert_eq!(format_tokens(70), "70");
    assert_eq!(format_tokens(3_100), "3.1K");
    assert_eq!(format_tokens(3_000), "3K");
    assert_eq!(format_tokens(21_400), "21K");
    assert_eq!(format_tokens(272_000), "272K");
    assert_eq!(format_tokens(1_250_000), "1.2M");
    assert_eq!(format_cost(0.215), "$0.21");
    assert_eq!(format_cost(0.004), "$0.004");
}

#[test]
fn small_token_counts_are_exact() {
    assert_eq!(format_tokens(0), "0");
    assert_eq!(format_tokens(1), "1");
    assert_eq!(format_tokens(999), "999");
}

#[test]
fn thousands_keep_one_decimal_below_ten() {
    assert_eq!(format_tokens(1_000), "1K");
    assert_eq!(format_tokens(1_049), "1K");
    assert_eq!(format_tokens(1_050), "1.1K");
    assert_eq!(format_tokens(9_940), "9.9K");
    assert_eq!(format_tokens(9_960), "10K");
    assert_eq!(format_tokens(10_000), "10K");
    assert_eq!(format_tokens(999_499), "999K");
}

#[test]
fn token_counts_never_read_a_thousand_thousands() {
    assert_eq!(format_tokens(999_500), "1M");
    assert_eq!(format_tokens(999_999), "1M");
    assert_eq!(format_tokens(1_000_000), "1M");
}

#[test]
fn millions_keep_one_decimal_below_ten() {
    assert_eq!(format_tokens(1_500_000), "1.5M");
    assert_eq!(format_tokens(12_000_000), "12M");
    assert_eq!(format_tokens(u64::MAX), "18446744073710M");
}

#[test]
fn a_turn_line_shows_time_tokens_rate_and_cost() {
    let stats = TurnStats {
        duration: Duration::from_millis(18_800),
        input_tokens: Some(18_000),
        output_tokens: Some(376),
        cached_read_tokens: Some(18_000),
        cached_write_tokens: None,
        total_tokens: Some(18_376),
        cost: Some(0.21),
        credits: None,
        generating: None,
        estimated_output_tokens: None,
    };
    assert_eq!(
        turn_summary(&stats),
        "18.8s · ↓18K ↑376 · 18K cached · 20.0 tok/s · $0.21 this turn"
    );
    assert_eq!(
        turn_summary(&TurnStats {
            duration: Duration::from_secs(2),
            cost: Some(0.05),
            ..TurnStats::default()
        }),
        "2.0s · $0.05 this turn"
    );
}

#[test]
fn subagent_stats_say_what_it_spent() {
    let subagent = Subagent {
        id: "0-Scout".into(),
        agent: "scout".into(),
        task: "Map".into(),
        status: SubagentStatus::Running,
        activity: None,
        recent_tools: Vec::new(),
        tool_count: 12,
        tokens: 18_000,
        output_tokens: Some(900),
        context: Some(crate::thread::ContextUsage {
            used: 82_000,
            size: 200_000,
        }),
        cost: Some(0.03),
        duration: Some(Duration::from_secs(45)),
        model: None,
        thinking: None,
        role: None,
        model_is_fallback: false,
        output: None,
    };
    assert_eq!(
        subagent_stats(&subagent),
        "12 tools · 18K tok · 20.0 tok/s · 41% ctx · $0.03 · 45s"
    );
    assert_eq!(subagent_model_line(&subagent), None, "no model, no line");

    let subagent = Subagent {
        model: Some("anthropic/claude-sonnet-4-5".into()),
        thinking: Some("high".into()),
        role: Some("smol".into()),
        model_is_fallback: true,
        ..subagent
    };
    assert_eq!(
        subagent_model_line(&subagent).as_deref(),
        Some("anthropic/claude-sonnet-4-5 · thinking high · role smol · fallback")
    );
    let subagent = Subagent {
        thinking: None,
        role: None,
        model_is_fallback: false,
        ..subagent
    };
    assert_eq!(
        subagent_model_line(&subagent).as_deref(),
        Some("anthropic/claude-sonnet-4-5")
    );
}

#[test]
fn kiro_credits_read_as_credits() {
    assert_eq!(format_credits(1.), "1 credit");
    assert_eq!(format_credits(0.034), "0.03 credits");
    assert_eq!(format_credits(12.5), "12.50 credits");
    assert_eq!(
        turn_summary(&TurnStats {
            duration: Duration::from_secs(3),
            credits: Some(0.25),
            ..TurnStats::default()
        }),
        "3.0s · 0.25 credits this turn"
    );
}

#[test]
fn costs_keep_cents_or_tenths_of_cents() {
    assert_eq!(format_cost(0.), "$0.000");
    assert_eq!(format_cost(0.0099), "$0.010");
    assert_eq!(format_cost(0.01), "$0.01");
    assert_eq!(format_cost(1.5), "$1.50");
    assert_eq!(format_cost(1234.567), "$1234.57");
}

#[test]
fn credits_are_plural_except_for_one() {
    assert_eq!(format_credits(0.), "0.00 credits");
    assert_eq!(format_credits(0.996), "1 credit");
    assert_eq!(format_credits(1.004), "1 credit");
    assert_eq!(format_credits(1.006), "1.01 credits");
    assert_eq!(format_credits(2.), "2.00 credits");
}

#[test]
fn durations_read_in_seconds_then_minutes() {
    assert_eq!(format_duration(Duration::ZERO), "0s");
    assert_eq!(format_duration(Duration::from_millis(999)), "0s");
    assert_eq!(format_duration(Duration::from_secs(59)), "59s");
    assert_eq!(format_duration(Duration::from_secs(60)), "1m 0s");
    assert_eq!(format_duration(Duration::from_secs(61)), "1m 1s");
    assert_eq!(format_duration(Duration::from_secs(3_661)), "61m 1s");
}

#[test]
fn a_turn_without_usage_shows_only_its_time() {
    let stats = TurnStats {
        duration: Duration::from_millis(1_240),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "1.2s");
}

#[test]
fn a_long_turn_shows_its_time_as_the_clock_did() {
    let took = |duration: Duration| {
        turn_summary(&TurnStats {
            duration,
            cost: Some(0.05),
            ..TurnStats::default()
        })
    };
    assert_eq!(
        took(Duration::from_millis(1_843_200)),
        "30m 43s · $0.05 this turn"
    );
    assert_eq!(took(Duration::from_secs(60)), "1m 0s · $0.05 this turn");
    assert_eq!(
        took(Duration::from_millis(59_940)),
        "59.9s · $0.05 this turn"
    );
}

#[test]
fn an_answer_that_took_minutes_says_so() {
    let speed = MessageSpeed {
        tokens: 18_430.,
        generating: Duration::from_secs(1_843),
        is_exact: true,
    };
    assert_eq!(
        message_speed_label(speed).as_deref(),
        Some("10.0 tok/s · 30m 43s")
    );
}

#[test]
fn a_turn_with_a_zero_cost_shows_no_cost() {
    assert_eq!(
        turn_summary(&TurnStats {
            duration: Duration::from_secs(2),
            cost: Some(0.),
            ..TurnStats::default()
        }),
        "2.0s"
    );
}

#[test]
fn a_cheap_turn_says_its_cost_is_below_a_tenth_of_a_cent() {
    assert_eq!(
        turn_summary(&TurnStats {
            duration: Duration::from_secs(2),
            cost: Some(0.0004),
            ..TurnStats::default()
        }),
        "2.0s · <$0.001 this turn"
    );
}

#[test]
fn a_turn_shows_tokens_only_with_both_directions() {
    let stats = TurnStats {
        duration: Duration::from_secs(2),
        input_tokens: Some(1_000),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "2.0s");
}

#[test]
fn a_turn_leaves_out_zero_cache_reads() {
    let stats = TurnStats {
        duration: Duration::from_secs(1),
        input_tokens: Some(10),
        output_tokens: Some(0),
        cached_read_tokens: Some(0),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "1.0s · ↓10 ↑0");
}

#[test]
fn a_kiro_turn_shows_its_credits() {
    let stats = TurnStats {
        duration: Duration::from_secs(3),
        credits: Some(0.5),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "3.0s · 0.50 credits this turn");
}

fn quiet_subagent() -> Subagent {
    Subagent {
        id: "0".into(),
        agent: "scout".into(),
        task: "".into(),
        status: SubagentStatus::Running,
        activity: None,
        recent_tools: Vec::new(),
        tool_count: 0,
        tokens: 0,
        output_tokens: None,
        context: None,
        cost: None,
        duration: None,
        model: None,
        thinking: None,
        role: None,
        model_is_fallback: false,
        output: None,
    }
}

#[test]
fn a_subagent_that_did_nothing_has_no_stats() {
    assert_eq!(subagent_stats(&quiet_subagent()), "");
}

#[test]
fn a_subagent_with_one_tool_says_so() {
    let subagent = Subagent {
        tool_count: 1,
        cost: Some(0.),
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "1 tool");
}

#[test]
fn a_subagents_model_line_lists_what_it_knows() {
    let subagent = Subagent {
        model: Some("a/b".into()),
        model_is_fallback: true,
        ..quiet_subagent()
    };
    assert_eq!(
        subagent_model_line(&subagent).as_deref(),
        Some("a/b · fallback")
    );
    let plain = Subagent {
        model: Some("a/b".into()),
        ..quiet_subagent()
    };
    assert_eq!(subagent_model_line(&plain).as_deref(), Some("a/b"));
}

#[test]
fn one_changed_file_is_singular() {
    assert_eq!(files_changed_label(0), "0 Files Changed");
    assert_eq!(files_changed_label(1), "1 File Changed");
    assert_eq!(files_changed_label(2), "2 Files Changed");
}

#[test]
fn paths_are_shown_relative_to_the_session_folder() {
    assert_eq!(
        relative_path(Path::new("/code/app/src/a.rs"), Path::new("/code/app")),
        "src/a.rs"
    );
    assert_eq!(
        relative_path(Path::new("/other/b.rs"), Path::new("/code/app")),
        "/other/b.rs"
    );
    assert_eq!(
        relative_path(Path::new("/code/app"), Path::new("/code/app")),
        ""
    );
    assert_eq!(
        relative_path(Path::new("/code/application/x"), Path::new("/code/app")),
        "/code/application/x"
    );
    assert_eq!(
        relative_path(Path::new("/код/файл.rs"), Path::new("/код")),
        "файл.rs"
    );
}

#[test]
fn total_counts_add_every_diff() {
    assert_eq!(total_counts(&[]), (0, 0));
    let diff = |old_text: &str, new_text: &str| {
        ComputedDiff::new(crate::thread::FileDiff {
            path: PathBuf::from("/a"),
            old_text: Some(old_text.into()),
            new_text: new_text.into(),
        })
    };
    assert_eq!(
        total_counts(&[diff("a\n", "b\nc\n"), diff("", "x\n")]),
        (3, 1)
    );
}

#[test]
fn each_tool_kind_has_its_icon() {
    assert_eq!(tool_icon(ToolKind::Read), IconName::Eye);
    assert_eq!(tool_icon(ToolKind::Edit), IconName::ToolPencil);
    assert_eq!(tool_icon(ToolKind::Move), IconName::ToolPencil);
    assert_eq!(tool_icon(ToolKind::Delete), IconName::ToolDeleteFile);
    assert_eq!(tool_icon(ToolKind::Search), IconName::ToolSearch);
    assert_eq!(tool_icon(ToolKind::Execute), IconName::ToolTerminal);
    assert_eq!(tool_icon(ToolKind::Think), IconName::ToolThink);
    assert_eq!(tool_icon(ToolKind::Fetch), IconName::ToolWeb);
    assert_eq!(tool_icon(ToolKind::Other), IconName::ToolHammer);
}

fn labelled_tool(kind: ToolKind, status: ToolCallStatus, paths: &[&str]) -> ToolEntry {
    ToolEntry {
        id: "t".into(),
        title: "Agent title".into(),
        kind,
        status,
        paths: paths.iter().map(PathBuf::from).collect(),
        diffs: Vec::new(),
        output: None,
        raw_output: None,
        raw_input: None,
        tool_name: None,
        failure: None,
        background: false,
        line: None,
        images: Vec::new(),
        readings: Default::default(),
    }
}

#[test]
fn a_finished_file_tool_names_its_files() {
    let tool = labelled_tool(
        ToolKind::Read,
        ToolCallStatus::Completed,
        &["/a/x.rs", "/b/y.rs"],
    );
    assert_eq!(tool_label(&tool).as_ref(), "Read x.rs, y.rs");
    let edit = labelled_tool(ToolKind::Edit, ToolCallStatus::Completed, &["/a/x.rs"]);
    assert_eq!(tool_label(&edit).as_ref(), "Edited x.rs");
    let delete = labelled_tool(ToolKind::Delete, ToolCallStatus::Completed, &["/a/x.rs"]);
    assert_eq!(tool_label(&delete).as_ref(), "Deleted x.rs");
    let moved = labelled_tool(ToolKind::Move, ToolCallStatus::Completed, &["/a/x.rs"]);
    assert_eq!(tool_label(&moved).as_ref(), "Moved x.rs");
}

#[test]
fn a_file_named_twice_is_listed_once() {
    let tool = labelled_tool(
        ToolKind::Read,
        ToolCallStatus::Completed,
        &["/a/x.rs", "/b/x.rs"],
    );
    assert_eq!(tool_label(&tool).as_ref(), "Read x.rs");
}

#[test]
fn a_diff_names_its_file_too() {
    let mut tool = labelled_tool(ToolKind::Edit, ToolCallStatus::Completed, &[]);
    tool.diffs.push(ComputedDiff::new(crate::thread::FileDiff {
        path: PathBuf::from("/a/z.rs"),
        old_text: None,
        new_text: "x\n".into(),
    }));
    assert_eq!(tool_label(&tool).as_ref(), "Edited z.rs");
}

#[test]
fn running_and_finished_file_tools_name_their_files() {
    for status in [ToolCallStatus::Pending, ToolCallStatus::InProgress] {
        let tool = labelled_tool(ToolKind::Read, status, &["/a/x.rs"]);
        assert_eq!(tool_label(&tool).as_ref(), "Reading x.rs", "{status:?}");
        let edit = labelled_tool(ToolKind::Edit, status, &["/a/x.rs"]);
        assert_eq!(tool_label(&edit).as_ref(), "Editing x.rs", "{status:?}");
    }
    let failed = labelled_tool(ToolKind::Read, ToolCallStatus::Failed, &["/a/x.rs"]);
    assert_eq!(tool_label(&failed).as_ref(), "Agent title");
    let fileless = labelled_tool(ToolKind::Read, ToolCallStatus::Completed, &[]);
    assert_eq!(tool_label(&fileless).as_ref(), "Agent title");
    let search = labelled_tool(ToolKind::Search, ToolCallStatus::Completed, &["/a/x.rs"]);
    assert_eq!(tool_label(&search).as_ref(), "Agent title");
}

#[test]
fn a_thought_preview_is_its_first_line_without_markdown_marks() {
    let preview = |text: &str| thought_preview(text).map(|preview| preview.to_string());
    assert_eq!(
        preview("\n  ## **Plan** for `omp.rs`\nmore").as_deref(),
        Some("Plan for omp.rs")
    );
    assert_eq!(
        preview("```rust\nlet a = 1;").as_deref(),
        Some("let a = 1;")
    );
    assert_eq!(preview("#12 is broken").as_deref(), Some("#12 is broken"));
    assert_eq!(preview("**\n\n  "), None);
    assert_eq!(preview(""), None);
}

#[test]
fn a_command_is_read_in_plain_words_unless_the_title_says_more() {
    let mut tool = labelled_tool(ToolKind::Execute, ToolCallStatus::Completed, &[]);
    tool.raw_input = Some(serde_json::json!({"command": "cat src/a.rs"}));
    for title in [
        "cat src/a.rs",
        "`cat src/a.rs`",
        "Terminal",
        "$ cat src/a.rs",
    ] {
        tool.title = title.into();
        assert_eq!(tool_label(&tool).as_ref(), "Read a.rs", "{title}");
    }
    tool.title = "Show the module".into();
    assert_eq!(tool_label(&tool).as_ref(), "Ran Show the module");
    tool.raw_input =
        Some(serde_json::json!({"command": ["bash", "-lc", "cargo check\ncargo test"]}));
    tool.title = "bash -lc 'cargo check\ncargo test'".into();
    assert_eq!(tool_label(&tool).as_ref(), "$ cargo check +1 more");
}

#[test]
fn a_finished_command_says_it_ran() {
    let tool = labelled_tool(ToolKind::Execute, ToolCallStatus::Completed, &[]);
    assert_eq!(tool_label(&tool).as_ref(), "Ran Agent title");
    let running = labelled_tool(ToolKind::Execute, ToolCallStatus::InProgress, &[]);
    assert_eq!(tool_label(&running).as_ref(), "Agent title");
}

#[test]
fn format_tokens_zero_is_zero() {
    assert_eq!(format_tokens(0), "0");
}

#[test]
fn format_tokens_single_digit_is_exact() {
    assert_eq!(format_tokens(7), "7");
}

#[test]
fn format_tokens_ninety_nine_is_exact() {
    assert_eq!(format_tokens(99), "99");
}

#[test]
fn format_tokens_999_stays_plain() {
    assert_eq!(format_tokens(999), "999");
}

#[test]
fn format_tokens_1000_drops_decimal_zero() {
    assert_eq!(format_tokens(1_000), "1K");
}

#[test]
fn format_tokens_1049_rounds_down_to_one_k() {
    assert_eq!(format_tokens(1_049), "1K");
}

#[test]
fn format_tokens_1050_rounds_to_one_point_one_k() {
    assert_eq!(format_tokens(1_050), "1.1K");
}

#[test]
fn format_tokens_9940_keeps_one_tenth() {
    assert_eq!(format_tokens(9_940), "9.9K");
}

#[test]
fn format_tokens_9960_promotes_to_ten_k() {
    assert_eq!(format_tokens(9_960), "10K");
}

#[test]
fn format_tokens_10000_has_no_decimal() {
    assert_eq!(format_tokens(10_000), "10K");
}

#[test]
fn format_tokens_999499_stays_in_thousands() {
    assert_eq!(format_tokens(999_499), "999K");
}

#[test]
fn format_tokens_999500_promotes_to_one_million() {
    assert_eq!(format_tokens(999_500), "1M");
}

#[test]
fn format_tokens_999999_rounds_to_one_million() {
    assert_eq!(format_tokens(999_999), "1M");
}

#[test]
fn format_tokens_1000000_is_one_m() {
    assert_eq!(format_tokens(1_000_000), "1M");
}

#[test]
fn format_tokens_1500000_keeps_decimal() {
    assert_eq!(format_tokens(1_500_000), "1.5M");
}

#[test]
fn format_tokens_twelve_million_has_no_decimal() {
    assert_eq!(format_tokens(12_000_000), "12M");
}

#[test]
fn format_tokens_u64_max_does_not_overflow() {
    assert_eq!(format_tokens(u64::MAX), "18446744073710M");
}

#[test]
fn format_cost_zero_has_three_places() {
    assert_eq!(format_cost(0.), "$0.000");
}

#[test]
fn format_cost_below_a_tenth_of_a_cent_is_a_ceiling() {
    assert_eq!(format_cost(0.0004), "<$0.001");
    assert_eq!(format_cost(0.000999), "<$0.001");
    assert_eq!(format_cost(0.001), "$0.001");
}

#[test]
fn format_cost_below_cent_keeps_three_places() {
    assert_eq!(format_cost(0.004), "$0.004");
}

#[test]
fn format_cost_0099_rounds_to_cent_threshold() {
    assert_eq!(format_cost(0.0099), "$0.010");
}

#[test]
fn format_cost_exact_cent_stays_cent_threshold() {
    assert_eq!(format_cost(0.01), "$0.01");
}

#[test]
fn format_cost_fraction_rounds_to_two_places() {
    assert_eq!(format_cost(0.215), "$0.21");
}

#[test]
fn format_cost_one_and_half() {
    assert_eq!(format_cost(1.5), "$1.50");
}

#[test]
fn format_cost_large_number_keeps_two_places() {
    assert_eq!(format_cost(1234.567), "$1234.57");
}

#[test]
fn format_cost_just_below_ten_dollars() {
    assert_eq!(format_cost(9.999), "$10.00");
}

#[test]
fn format_credits_zero() {
    assert_eq!(format_credits(0.), "0.00 credits");
}

#[test]
fn format_credits_fraction() {
    assert_eq!(format_credits(0.25), "0.25 credits");
}

#[test]
fn format_credits_rounds_up_to_singular_one() {
    assert_eq!(format_credits(0.996), "1 credit");
}

#[test]
fn format_credits_exact_one_is_singular() {
    assert_eq!(format_credits(1.), "1 credit");
}

#[test]
fn format_credits_rounds_down_to_singular_one() {
    assert_eq!(format_credits(1.004), "1 credit");
}

#[test]
fn format_credits_just_past_one_is_plural() {
    assert_eq!(format_credits(1.006), "1.01 credits");
}

#[test]
fn format_credits_integer_plural() {
    assert_eq!(format_credits(2.), "2.00 credits");
}

#[test]
fn format_rate_nan_is_zero() {
    assert_eq!(format_rate(f64::NAN), "0 tok/s");
}

#[test]
fn format_rate_infinity_is_zero() {
    assert_eq!(format_rate(f64::INFINITY), "0 tok/s");
}

#[test]
fn format_rate_zero_is_zero() {
    assert_eq!(format_rate(0.), "0 tok/s");
}

#[test]
fn format_rate_negative_is_zero() {
    assert_eq!(format_rate(-12.3), "0 tok/s");
}

#[test]
fn format_rate_below_one_keeps_one_decimal() {
    assert_eq!(format_rate(0.04), "0.0 tok/s");
}

#[test]
fn format_rate_rounds_to_one_decimal_under_ten() {
    assert_eq!(format_rate(0.06), "0.1 tok/s");
}

#[test]
fn format_rate_ten_is_one_decimal() {
    assert_eq!(format_rate(12.34), "12.3 tok/s");
}

#[test]
fn format_rate_ninety_nine_is_one_decimal() {
    assert_eq!(format_rate(99.94), "99.9 tok/s");
}

#[test]
fn format_rate_hundred_has_no_decimal() {
    assert_eq!(format_rate(100.), "100 tok/s");
}

#[test]
fn format_rate_123_rounds_to_whole() {
    assert_eq!(format_rate(123.4), "123 tok/s");
}

#[test]
fn format_rate_999_4_stays_plain_whole() {
    assert_eq!(format_rate(999.4), "999 tok/s");
}

#[test]
fn format_rate_999_5_promotes_to_one_k() {
    assert_eq!(format_rate(999.5), "1K tok/s");
}

#[test]
fn format_rate_1500_reads_as_1_5_k() {
    assert_eq!(format_rate(1_500.), "1.5K tok/s");
}

#[test]
fn format_rate_million_reads_as_m() {
    assert_eq!(format_rate(1_000_000.), "1M tok/s");
}

#[test]
fn format_duration_zero_seconds() {
    assert_eq!(format_duration(Duration::ZERO), "0s");
}

#[test]
fn format_duration_subsecond_truncates() {
    assert_eq!(format_duration(Duration::from_millis(999)), "0s");
}

#[test]
fn format_duration_one_second() {
    assert_eq!(format_duration(Duration::from_secs(1)), "1s");
}

#[test]
fn format_duration_fifty_nine_seconds() {
    assert_eq!(format_duration(Duration::from_secs(59)), "59s");
}

#[test]
fn format_duration_sixty_seconds_is_one_minute() {
    assert_eq!(format_duration(Duration::from_secs(60)), "1m 0s");
}

#[test]
fn format_duration_sixty_one_seconds() {
    assert_eq!(format_duration(Duration::from_secs(61)), "1m 1s");
}

#[test]
fn format_duration_one_hour_one_second() {
    assert_eq!(format_duration(Duration::from_secs(3_661)), "61m 1s");
}

#[test]
fn format_duration_large_hours_stay_minutes() {
    assert_eq!(format_duration(Duration::from_secs(360_000)), "6000m 0s");
}

#[test]
fn turn_summary_rounds_tenths_of_second() {
    let stats = TurnStats {
        duration: Duration::from_millis(1_260),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "1.3s");
}

#[test]
fn turn_summary_omits_input_without_output() {
    let stats = TurnStats {
        duration: Duration::from_secs(2),
        input_tokens: Some(5_000),
        output_tokens: None,
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "2.0s");
}

#[test]
fn turn_summary_shows_rate_without_directions_when_input_is_missing() {
    let stats = TurnStats {
        duration: Duration::from_secs(2),
        input_tokens: None,
        output_tokens: Some(5_000),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "2.0s · 2.5K tok/s");
}

#[test]
fn turn_summary_includes_both_token_directions_and_rate() {
    let stats = TurnStats {
        duration: Duration::from_secs(1),
        input_tokens: Some(1_200),
        output_tokens: Some(300),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "1.0s · ↓1.2K ↑300 · 300 tok/s");
}

#[test]
fn turn_summary_omits_zero_cached_reads() {
    let stats = TurnStats {
        duration: Duration::from_secs(1),
        cached_read_tokens: Some(0),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "1.0s");
}

#[test]
fn turn_summary_shows_positive_cached_reads() {
    let stats = TurnStats {
        duration: Duration::from_secs(1),
        input_tokens: Some(100),
        output_tokens: Some(10),
        cached_read_tokens: Some(2_500),
        ..TurnStats::default()
    };
    assert_eq!(
        turn_summary(&stats),
        "1.0s · ↓100 ↑10 · 2.5K cached · 10.0 tok/s"
    );
}

#[test]
fn turn_summary_shows_rate_when_tokens_exist() {
    let stats = TurnStats {
        duration: Duration::from_secs(2),
        input_tokens: Some(400),
        output_tokens: Some(200),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "2.0s · ↓400 ↑200 · 100 tok/s");
}

#[test]
fn turn_summary_high_rate_uses_compact_kilo_suffix() {
    let stats = TurnStats {
        duration: Duration::from_secs(1),
        input_tokens: Some(50_000),
        output_tokens: Some(19_300),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "1.0s · ↓50K ↑19K · 19K tok/s");
}

#[test]
fn turn_summary_faster_than_thousand_uses_compact_suffix() {
    let stats = TurnStats {
        duration: Duration::from_secs(2),
        input_tokens: Some(10_000),
        output_tokens: Some(4_000),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "2.0s · ↓10K ↑4K · 2K tok/s");
}

#[test]
fn turn_summary_whole_rate_under_thousand_keeps_no_decimal() {
    let stats = TurnStats {
        duration: Duration::from_secs(1),
        input_tokens: Some(2_000),
        output_tokens: Some(999),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "1.0s · ↓2K ↑999 · 999 tok/s");
}

#[test]
fn live_rate_label_keeps_decimal_for_slow_rates() {
    assert_eq!(live_rate_label(20.0), "~20.0 tok/s");
    assert_eq!(live_rate_label(12.34), "~12.3 tok/s");
}

#[test]
fn live_rate_label_keeps_whole_number_for_hundreds() {
    assert_eq!(live_rate_label(400.0), "~400 tok/s");
}

#[test]
fn live_rate_label_uses_compact_kilo_suffix() {
    assert_eq!(live_rate_label(9_300.0), "~9.3K tok/s");
    assert_eq!(live_rate_label(19_300.0), "~19K tok/s");
}

#[test]
fn live_rate_label_uses_compact_mega_suffix() {
    assert_eq!(live_rate_label(1_000_000.0), "~1M tok/s");
}

#[test]
fn a_message_line_marks_an_estimate() {
    let speed = |tokens: f64, milliseconds: u64, is_exact: bool| MessageSpeed {
        tokens,
        generating: Duration::from_millis(milliseconds),
        is_exact,
    };
    assert_eq!(
        message_speed_label(speed(130., 3_100, false)).as_deref(),
        Some("~41.9 tok/s · 3.1s")
    );
    assert_eq!(
        message_speed_label(speed(130., 3_100, true)).as_deref(),
        Some("41.9 tok/s · 3.1s")
    );
    assert_eq!(message_speed_label(speed(130., 249, true)), None);
    assert_eq!(message_speed_label(speed(7., 3_100, true)), None);
}

#[test]
fn a_turn_without_token_counts_shows_the_estimated_rate() {
    let stats = TurnStats {
        duration: Duration::from_secs(32),
        generating: Some(Duration::from_secs(2)),
        estimated_output_tokens: Some(20),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "32.0s · ~10.0 tok/s");
}

#[test]
fn turn_summary_zero_duration_has_no_rate() {
    let stats = TurnStats {
        duration: Duration::ZERO,
        input_tokens: Some(100),
        output_tokens: Some(100),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "0.0s · ↓100 ↑100");
}

#[test]
fn turn_summary_shows_cost_this_turn() {
    let stats = TurnStats {
        duration: Duration::from_secs(4),
        cost: Some(1.25),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "4.0s · $1.25 this turn");
}

#[test]
fn turn_summary_shows_credits_this_turn() {
    let stats = TurnStats {
        duration: Duration::from_secs(4),
        credits: Some(2.),
        ..TurnStats::default()
    };
    assert_eq!(turn_summary(&stats), "4.0s · 2.00 credits this turn");
}

#[test]
fn turn_summary_shows_cost_and_credits_together() {
    let stats = TurnStats {
        duration: Duration::from_secs(4),
        cost: Some(0.5),
        credits: Some(1.),
        ..TurnStats::default()
    };
    assert_eq!(
        turn_summary(&stats),
        "4.0s · $0.50 this turn · 1 credit this turn"
    );
}

#[test]
fn subagent_stats_empty_is_empty() {
    assert_eq!(subagent_stats(&quiet_subagent()), "");
}

#[test]
fn subagent_stats_single_tool() {
    let subagent = Subagent {
        tool_count: 1,
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "1 tool");
}

#[test]
fn subagent_stats_multiple_tools() {
    let subagent = Subagent {
        tool_count: 7,
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "7 tools");
}

#[test]
fn subagent_stats_tokens_without_duration() {
    let subagent = Subagent {
        tokens: 2_500,
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "2.5K tok");
}

#[test]
fn subagent_stats_output_tokens_and_duration_add_rate() {
    let subagent = Subagent {
        tokens: 2_000,
        output_tokens: Some(400),
        duration: Some(Duration::from_secs(4)),
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "2K tok · 100 tok/s · 4s");
}

#[test]
fn subagent_stats_show_no_speed_without_output_tokens() {
    let subagent = Subagent {
        tokens: 2_000,
        duration: Some(Duration::from_secs(4)),
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "2K tok · 4s");
}

#[test]
fn subagent_stats_zero_duration_skips_rate() {
    let subagent = Subagent {
        tokens: 2_000,
        output_tokens: Some(2_000),
        duration: Some(Duration::ZERO),
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "2K tok · 0s");
}

#[test]
fn subagent_stats_context_percent() {
    let subagent = Subagent {
        context: Some(crate::thread::ContextUsage {
            used: 50_000,
            size: 100_000,
        }),
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "50% ctx");
}

#[test]
fn subagent_stats_zero_cost_is_omitted() {
    let subagent = Subagent {
        cost: Some(0.),
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "");
}

#[test]
fn subagent_stats_positive_cost_is_shown() {
    let subagent = Subagent {
        cost: Some(0.03),
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "$0.03");
}

#[test]
fn subagent_stats_duration_alone_is_shown() {
    let subagent = Subagent {
        duration: Some(Duration::from_secs(45)),
        ..quiet_subagent()
    };
    assert_eq!(subagent_stats(&subagent), "45s");
}

#[test]
fn subagent_stats_all_parts_join_with_dots() {
    let subagent = Subagent {
        tool_count: 2,
        tokens: 1_000,
        output_tokens: Some(1_000),
        context: Some(crate::thread::ContextUsage {
            used: 10,
            size: 100,
        }),
        cost: Some(0.1),
        duration: Some(Duration::from_secs(10)),
        ..quiet_subagent()
    };
    assert_eq!(
        subagent_stats(&subagent),
        "2 tools · 1K tok · 100 tok/s · 10% ctx · $0.10 · 10s"
    );
}

#[test]
fn subagent_model_line_none_without_model() {
    assert_eq!(subagent_model_line(&quiet_subagent()), None);
}

#[test]
fn subagent_model_line_only_model() {
    let subagent = Subagent {
        model: Some("p/m".into()),
        ..quiet_subagent()
    };
    assert_eq!(subagent_model_line(&subagent).as_deref(), Some("p/m"));
}

#[test]
fn subagent_model_line_thinking() {
    let subagent = Subagent {
        model: Some("p/m".into()),
        thinking: Some("low".into()),
        ..quiet_subagent()
    };
    assert_eq!(
        subagent_model_line(&subagent).as_deref(),
        Some("p/m · thinking low")
    );
}

#[test]
fn subagent_model_line_role() {
    let subagent = Subagent {
        model: Some("p/m".into()),
        role: Some("smol".into()),
        ..quiet_subagent()
    };
    assert_eq!(
        subagent_model_line(&subagent).as_deref(),
        Some("p/m · role smol")
    );
}

#[test]
fn subagent_model_line_fallback() {
    let subagent = Subagent {
        model: Some("p/m".into()),
        model_is_fallback: true,
        ..quiet_subagent()
    };
    assert_eq!(
        subagent_model_line(&subagent).as_deref(),
        Some("p/m · fallback")
    );
}

#[test]
fn subagent_model_line_all_parts() {
    let subagent = Subagent {
        model: Some("p/m".into()),
        thinking: Some("high".into()),
        role: Some("task".into()),
        model_is_fallback: true,
        ..quiet_subagent()
    };
    assert_eq!(
        subagent_model_line(&subagent).as_deref(),
        Some("p/m · thinking high · role task · fallback")
    );
}

#[test]
fn relative_path_handles_child_folder() {
    assert_eq!(
        relative_path(Path::new("/code/app/src/lib.rs"), Path::new("/code/app")),
        "src/lib.rs"
    );
}

#[test]
fn relative_path_keeps_sibling_prefix() {
    assert_eq!(
        relative_path(Path::new("/code/app2/x"), Path::new("/code/app")),
        "/code/app2/x"
    );
}

#[test]
fn relative_path_handles_unicode_names() {
    assert_eq!(
        relative_path(Path::new("/проект/док/файл.md"), Path::new("/проект")),
        "док/файл.md"
    );
}

#[test]
fn relative_path_keeps_hidden_folders() {
    assert_eq!(
        relative_path(
            Path::new("/code/app/.config/settings.json"),
            Path::new("/code/app")
        ),
        ".config/settings.json"
    );
}

#[test]
fn tool_label_combines_path_and_diff_names_once() {
    let mut tool = labelled_tool(ToolKind::Edit, ToolCallStatus::Completed, &["/a/x.rs"]);
    tool.diffs.push(ComputedDiff::new(crate::thread::FileDiff {
        path: PathBuf::from("/b/x.rs"),
        old_text: Some("a".into()),
        new_text: "b".into(),
    }));
    assert_eq!(tool_label(&tool).as_ref(), "Edited x.rs");
}

#[test]
fn tool_label_delete_uses_diff_file_name() {
    let mut tool = labelled_tool(ToolKind::Delete, ToolCallStatus::Completed, &[]);
    tool.diffs.push(ComputedDiff::new(crate::thread::FileDiff {
        path: PathBuf::from("/a/old.txt"),
        old_text: Some("x".into()),
        new_text: String::new(),
    }));
    assert_eq!(tool_label(&tool).as_ref(), "Deleted old.txt");
}

#[test]
fn tool_label_move_lists_multiple_files() {
    let tool = labelled_tool(
        ToolKind::Move,
        ToolCallStatus::Completed,
        &["/a/one.rs", "/b/two.rs"],
    );
    assert_eq!(tool_label(&tool).as_ref(), "Moved one.rs, two.rs");
}

#[test]
fn tool_label_unicode_file_names() {
    let tool = labelled_tool(ToolKind::Read, ToolCallStatus::Completed, &["/док/файл.md"]);
    assert_eq!(tool_label(&tool).as_ref(), "Read файл.md");
}

#[test]
fn tool_label_pending_names_its_files() {
    let tool = labelled_tool(ToolKind::Edit, ToolCallStatus::Pending, &["/a/x.rs"]);
    assert_eq!(tool_label(&tool).as_ref(), "Editing x.rs");
}

#[test]
fn tool_label_execute_title_is_preserved() {
    let mut tool = labelled_tool(ToolKind::Execute, ToolCallStatus::Completed, &[]);
    tool.title = "make test".into();
    assert_eq!(tool_label(&tool).as_ref(), "Ran make test");
}

#[test]
fn total_counts_are_those_of_the_diffs_compared_so_far() {
    let file = |path: &str, old_text: Option<String>, new_text: String| FileDiff {
        path: PathBuf::from(path),
        old_text,
        new_text,
    };
    let ready = ComputedDiff::new(file("/a", Some("a\n".into()), "b\n".into()));
    assert_eq!(
        total_counts_if_known(std::slice::from_ref(&ready)),
        Some((1, 1))
    );
    let pending = ComputedDiff::deferred(file(
        "/b",
        Some("a".repeat(80 * 1024)),
        "b".repeat(80 * 1024),
    ));
    assert_eq!(pending.state, DiffState::Pending);
    assert_eq!(total_counts_if_known(std::slice::from_ref(&pending)), None);
    assert_eq!(total_counts_if_known(&[ready, pending]), Some((1, 1)));
    let too_large = ComputedDiff::deferred(file(
        "/c",
        None,
        "a".repeat(crate::thread::MAX_DIFF_BYTES + 1),
    ));
    assert_eq!(too_large.state, DiffState::TooLarge);
    assert_eq!(total_counts_if_known(&[too_large]), None);
}
