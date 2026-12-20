use super::*;
use std::path::PathBuf;

#[test]
fn icon_harness_exact_0() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "claude",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_exact_1() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "gemini",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_exact_2() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "codex",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_exact_3() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "opencode",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_exact_4() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "copilot",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_5() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_6() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "other",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_7() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "claude",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_8() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "gemini",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_9() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "codex",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_10() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "opencode",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_11() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "copilot",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_12() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "random",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_13() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "bash",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_14() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "zsh",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_15() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "shell",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_16() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "agent",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_17() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "tool",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_18() {
    let harness = terminal::AiHarness {
        command: "claude",
        name: "ai",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiClaude);
}

#[test]
fn icon_harness_command_wins_19() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_20() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "other",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_21() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "claude",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_22() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "gemini",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_23() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "codex",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_24() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "opencode",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_25() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "copilot",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_26() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "random",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_27() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "bash",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_28() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "zsh",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_29() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "shell",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_30() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "agent",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_31() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "tool",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_32() {
    let harness = terminal::AiHarness {
        command: "gemini",
        name: "ai",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiGemini);
}

#[test]
fn icon_harness_command_wins_33() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_34() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "other",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_35() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "claude",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_36() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "gemini",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_37() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "codex",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_38() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "opencode",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_39() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "copilot",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_40() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "random",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_41() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "bash",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_42() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "zsh",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_43() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "shell",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_44() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "agent",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_45() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "tool",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_46() {
    let harness = terminal::AiHarness {
        command: "codex",
        name: "ai",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenAi);
}

#[test]
fn icon_harness_command_wins_47() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_48() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "other",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_49() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "claude",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_50() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "gemini",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_51() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "codex",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_52() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "opencode",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_53() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "copilot",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_54() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "random",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_55() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "bash",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_56() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "zsh",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_57() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "shell",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_58() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "agent",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_59() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "tool",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_60() {
    let harness = terminal::AiHarness {
        command: "opencode",
        name: "ai",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::AiOpenCode);
}

#[test]
fn icon_harness_command_wins_61() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_62() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "other",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_63() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "claude",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_64() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "gemini",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_65() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "codex",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_66() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "opencode",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_67() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "copilot",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_68() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "random",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_69() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "bash",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_70() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "zsh",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_71() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "shell",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_72() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "agent",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_73() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "tool",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_command_wins_74() {
    let harness = terminal::AiHarness {
        command: "copilot",
        name: "ai",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Copilot);
}

#[test]
fn icon_harness_case_75() {
    let harness = terminal::AiHarness {
        command: "\tclaude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_76() {
    let harness = terminal::AiHarness {
        command: "\tcodex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_77() {
    let harness = terminal::AiHarness {
        command: "\tcopilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_78() {
    let harness = terminal::AiHarness {
        command: "\tgemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_79() {
    let harness = terminal::AiHarness {
        command: "\topencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_80() {
    let harness = terminal::AiHarness {
        command: " claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_81() {
    let harness = terminal::AiHarness {
        command: " codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_82() {
    let harness = terminal::AiHarness {
        command: " copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_83() {
    let harness = terminal::AiHarness {
        command: " gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_84() {
    let harness = terminal::AiHarness {
        command: " opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_85() {
    let harness = terminal::AiHarness {
        command: "-claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_86() {
    let harness = terminal::AiHarness {
        command: "-codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_87() {
    let harness = terminal::AiHarness {
        command: "-copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_88() {
    let harness = terminal::AiHarness {
        command: "-gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_89() {
    let harness = terminal::AiHarness {
        command: "-opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_90() {
    let harness = terminal::AiHarness {
        command: "../claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_91() {
    let harness = terminal::AiHarness {
        command: "../claude --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_92() {
    let harness = terminal::AiHarness {
        command: "../claude --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_93() {
    let harness = terminal::AiHarness {
        command: "../claude --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_94() {
    let harness = terminal::AiHarness {
        command: "../claude -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_95() {
    let harness = terminal::AiHarness {
        command: "../claude arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_96() {
    let harness = terminal::AiHarness {
        command: "../claude chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_97() {
    let harness = terminal::AiHarness {
        command: "../claude exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_98() {
    let harness = terminal::AiHarness {
        command: "../claude run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_99() {
    let harness = terminal::AiHarness {
        command: "../codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_100() {
    let harness = terminal::AiHarness {
        command: "../codex --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_101() {
    let harness = terminal::AiHarness {
        command: "../codex --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_102() {
    let harness = terminal::AiHarness {
        command: "../codex --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_103() {
    let harness = terminal::AiHarness {
        command: "../codex -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_104() {
    let harness = terminal::AiHarness {
        command: "../codex arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_105() {
    let harness = terminal::AiHarness {
        command: "../codex chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_106() {
    let harness = terminal::AiHarness {
        command: "../codex exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_107() {
    let harness = terminal::AiHarness {
        command: "../codex run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_108() {
    let harness = terminal::AiHarness {
        command: "../copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_109() {
    let harness = terminal::AiHarness {
        command: "../copilot --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_110() {
    let harness = terminal::AiHarness {
        command: "../copilot --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_111() {
    let harness = terminal::AiHarness {
        command: "../copilot --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_112() {
    let harness = terminal::AiHarness {
        command: "../copilot -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_113() {
    let harness = terminal::AiHarness {
        command: "../copilot arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_114() {
    let harness = terminal::AiHarness {
        command: "../copilot chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_115() {
    let harness = terminal::AiHarness {
        command: "../copilot exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_116() {
    let harness = terminal::AiHarness {
        command: "../copilot run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_117() {
    let harness = terminal::AiHarness {
        command: "../gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_118() {
    let harness = terminal::AiHarness {
        command: "../gemini --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_119() {
    let harness = terminal::AiHarness {
        command: "../gemini --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_120() {
    let harness = terminal::AiHarness {
        command: "../gemini --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_121() {
    let harness = terminal::AiHarness {
        command: "../gemini -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_122() {
    let harness = terminal::AiHarness {
        command: "../gemini arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_123() {
    let harness = terminal::AiHarness {
        command: "../gemini chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_124() {
    let harness = terminal::AiHarness {
        command: "../gemini exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_125() {
    let harness = terminal::AiHarness {
        command: "../gemini run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_126() {
    let harness = terminal::AiHarness {
        command: "../opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_127() {
    let harness = terminal::AiHarness {
        command: "../opencode --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_128() {
    let harness = terminal::AiHarness {
        command: "../opencode --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_129() {
    let harness = terminal::AiHarness {
        command: "../opencode --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_130() {
    let harness = terminal::AiHarness {
        command: "../opencode -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_131() {
    let harness = terminal::AiHarness {
        command: "../opencode arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_132() {
    let harness = terminal::AiHarness {
        command: "../opencode chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_133() {
    let harness = terminal::AiHarness {
        command: "../opencode exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_134() {
    let harness = terminal::AiHarness {
        command: "../opencode run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_135() {
    let harness = terminal::AiHarness {
        command: "./claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_136() {
    let harness = terminal::AiHarness {
        command: "./claude --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_137() {
    let harness = terminal::AiHarness {
        command: "./claude --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_138() {
    let harness = terminal::AiHarness {
        command: "./claude --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_139() {
    let harness = terminal::AiHarness {
        command: "./claude -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_140() {
    let harness = terminal::AiHarness {
        command: "./claude arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_141() {
    let harness = terminal::AiHarness {
        command: "./claude chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_142() {
    let harness = terminal::AiHarness {
        command: "./claude exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_143() {
    let harness = terminal::AiHarness {
        command: "./claude run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_144() {
    let harness = terminal::AiHarness {
        command: "./codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_145() {
    let harness = terminal::AiHarness {
        command: "./codex --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_146() {
    let harness = terminal::AiHarness {
        command: "./codex --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_147() {
    let harness = terminal::AiHarness {
        command: "./codex --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_148() {
    let harness = terminal::AiHarness {
        command: "./codex -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_149() {
    let harness = terminal::AiHarness {
        command: "./codex arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_150() {
    let harness = terminal::AiHarness {
        command: "./codex chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_151() {
    let harness = terminal::AiHarness {
        command: "./codex exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_152() {
    let harness = terminal::AiHarness {
        command: "./codex run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_153() {
    let harness = terminal::AiHarness {
        command: "./copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_154() {
    let harness = terminal::AiHarness {
        command: "./copilot --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_155() {
    let harness = terminal::AiHarness {
        command: "./copilot --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_156() {
    let harness = terminal::AiHarness {
        command: "./copilot --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_157() {
    let harness = terminal::AiHarness {
        command: "./copilot -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_158() {
    let harness = terminal::AiHarness {
        command: "./copilot arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_159() {
    let harness = terminal::AiHarness {
        command: "./copilot chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_160() {
    let harness = terminal::AiHarness {
        command: "./copilot exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_161() {
    let harness = terminal::AiHarness {
        command: "./copilot run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_162() {
    let harness = terminal::AiHarness {
        command: "./gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_163() {
    let harness = terminal::AiHarness {
        command: "./gemini --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_164() {
    let harness = terminal::AiHarness {
        command: "./gemini --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_165() {
    let harness = terminal::AiHarness {
        command: "./gemini --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_166() {
    let harness = terminal::AiHarness {
        command: "./gemini -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_167() {
    let harness = terminal::AiHarness {
        command: "./gemini arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_168() {
    let harness = terminal::AiHarness {
        command: "./gemini chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_169() {
    let harness = terminal::AiHarness {
        command: "./gemini exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_170() {
    let harness = terminal::AiHarness {
        command: "./gemini run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_171() {
    let harness = terminal::AiHarness {
        command: "./opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_172() {
    let harness = terminal::AiHarness {
        command: "./opencode --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_173() {
    let harness = terminal::AiHarness {
        command: "./opencode --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_174() {
    let harness = terminal::AiHarness {
        command: "./opencode --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_175() {
    let harness = terminal::AiHarness {
        command: "./opencode -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_176() {
    let harness = terminal::AiHarness {
        command: "./opencode arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_177() {
    let harness = terminal::AiHarness {
        command: "./opencode chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_178() {
    let harness = terminal::AiHarness {
        command: "./opencode exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_179() {
    let harness = terminal::AiHarness {
        command: "./opencode run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_180() {
    let harness = terminal::AiHarness {
        command: "/bin/claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_181() {
    let harness = terminal::AiHarness {
        command: "/bin/claude --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_182() {
    let harness = terminal::AiHarness {
        command: "/bin/claude --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_183() {
    let harness = terminal::AiHarness {
        command: "/bin/claude --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_184() {
    let harness = terminal::AiHarness {
        command: "/bin/claude -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_185() {
    let harness = terminal::AiHarness {
        command: "/bin/claude arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_186() {
    let harness = terminal::AiHarness {
        command: "/bin/claude chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_187() {
    let harness = terminal::AiHarness {
        command: "/bin/claude exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_188() {
    let harness = terminal::AiHarness {
        command: "/bin/claude run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_189() {
    let harness = terminal::AiHarness {
        command: "/bin/codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_190() {
    let harness = terminal::AiHarness {
        command: "/bin/codex --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_191() {
    let harness = terminal::AiHarness {
        command: "/bin/codex --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_192() {
    let harness = terminal::AiHarness {
        command: "/bin/codex --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_193() {
    let harness = terminal::AiHarness {
        command: "/bin/codex -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_194() {
    let harness = terminal::AiHarness {
        command: "/bin/codex arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_195() {
    let harness = terminal::AiHarness {
        command: "/bin/codex chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_196() {
    let harness = terminal::AiHarness {
        command: "/bin/codex exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_197() {
    let harness = terminal::AiHarness {
        command: "/bin/codex run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_198() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_199() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_200() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_201() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_202() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_203() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_204() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_205() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_206() {
    let harness = terminal::AiHarness {
        command: "/bin/copilot run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_207() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_208() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_209() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_210() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_211() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_212() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_213() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_214() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_215() {
    let harness = terminal::AiHarness {
        command: "/bin/gemini run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_216() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_217() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_218() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_219() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_220() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_221() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_222() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_223() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_224() {
    let harness = terminal::AiHarness {
        command: "/bin/opencode run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_225() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_226() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_227() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_228() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_229() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_230() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_231() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_232() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_233() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/claude run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_234() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_235() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_236() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_237() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_238() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_239() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_240() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_241() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_242() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/codex run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_243() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_244() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_245() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_246() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_247() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_248() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_249() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_250() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_251() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/copilot run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_252() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_253() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_254() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_255() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_256() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_257() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_258() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_259() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_260() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/gemini run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_261() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_262() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_263() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_264() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_265() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_266() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_267() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_268() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_269() {
    let harness = terminal::AiHarness {
        command: "/opt/homebrew/bin/opencode run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_270() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_271() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_272() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_273() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_274() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_275() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_276() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_277() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_278() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/claude run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_279() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_280() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_281() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_282() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_283() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_284() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_285() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_286() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_287() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/codex run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_288() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_289() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_290() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_291() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_292() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_293() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_294() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_295() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_296() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/copilot run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_297() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_298() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_299() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_300() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_301() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_302() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_303() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_304() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_305() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/gemini run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_306() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_307() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_308() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_309() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_310() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_311() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_312() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_313() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_314() {
    let harness = terminal::AiHarness {
        command: "/usr/bin/opencode run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_315() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_316() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_317() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_318() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_319() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_320() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_321() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_322() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_323() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/claude run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_324() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_325() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_326() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_327() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_328() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_329() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_330() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_331() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_332() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/codex run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_333() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_334() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_335() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_336() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_337() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_338() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_339() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_340() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_341() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/copilot run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_342() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_343() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_344() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_345() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_346() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_347() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_348() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_349() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_350() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/gemini run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_351() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_352() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_353() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_354() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_355() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_356() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_357() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_358() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_359() {
    let harness = terminal::AiHarness {
        command: "/usr/local/bin/opencode run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_360() {
    let harness = terminal::AiHarness {
        command: "CLAUDE",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_361() {
    let harness = terminal::AiHarness {
        command: "CODEX",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_362() {
    let harness = terminal::AiHarness {
        command: "COPILOT",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_363() {
    let harness = terminal::AiHarness {
        command: "Claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_364() {
    let harness = terminal::AiHarness {
        command: "Claude ",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_365() {
    let harness = terminal::AiHarness {
        command: "Codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_366() {
    let harness = terminal::AiHarness {
        command: "Copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_367() {
    let harness = terminal::AiHarness {
        command: "GEMINI",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_368() {
    let harness = terminal::AiHarness {
        command: "Gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_369() {
    let harness = terminal::AiHarness {
        command: "Kiro",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_370() {
    let harness = terminal::AiHarness {
        command: "OPENCODE",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_371() {
    let harness = terminal::AiHarness {
        command: "OpenCode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_372() {
    let harness = terminal::AiHarness {
        command: "Opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_373() {
    let harness = terminal::AiHarness {
        command: "agent",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_374() {
    let harness = terminal::AiHarness {
        command: "ai",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_375() {
    let harness = terminal::AiHarness {
        command: "assistant",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_376() {
    let harness = terminal::AiHarness {
        command: "aws",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_377() {
    let harness = terminal::AiHarness {
        command: "az",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_378() {
    let harness = terminal::AiHarness {
        command: "bash",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_379() {
    let harness = terminal::AiHarness {
        command: "bot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_380() {
    let harness = terminal::AiHarness {
        command: "c",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_381() {
    let harness = terminal::AiHarness {
        command: "cargo",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_382() {
    let harness = terminal::AiHarness {
        command: "cat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_383() {
    let harness = terminal::AiHarness {
        command: "cc",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_384() {
    let harness = terminal::AiHarness {
        command: "chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_385() {
    let harness = terminal::AiHarness {
        command: "claud",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_386() {
    let harness = terminal::AiHarness {
        command: "claude\n",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_387() {
    let harness = terminal::AiHarness {
        command: "claude ",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_388() {
    let harness = terminal::AiHarness {
        command: "claude --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_389() {
    let harness = terminal::AiHarness {
        command: "claude --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_390() {
    let harness = terminal::AiHarness {
        command: "claude --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_391() {
    let harness = terminal::AiHarness {
        command: "claude -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_392() {
    let harness = terminal::AiHarness {
        command: "claude arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_393() {
    let harness = terminal::AiHarness {
        command: "claude chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_394() {
    let harness = terminal::AiHarness {
        command: "claude exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_395() {
    let harness = terminal::AiHarness {
        command: "claude run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_396() {
    let harness = terminal::AiHarness {
        command: "claude-",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_397() {
    let harness = terminal::AiHarness {
        command: "claude-code",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_398() {
    let harness = terminal::AiHarness {
        command: "claude.exe",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_399() {
    let harness = terminal::AiHarness {
        command: "claude2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_400() {
    let harness = terminal::AiHarness {
        command: "claude_code",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_401() {
    let harness = terminal::AiHarness {
        command: "code",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_402() {
    let harness = terminal::AiHarness {
        command: "codex\n",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_403() {
    let harness = terminal::AiHarness {
        command: "codex ",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_404() {
    let harness = terminal::AiHarness {
        command: "codex --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_405() {
    let harness = terminal::AiHarness {
        command: "codex --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_406() {
    let harness = terminal::AiHarness {
        command: "codex --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_407() {
    let harness = terminal::AiHarness {
        command: "codex -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_408() {
    let harness = terminal::AiHarness {
        command: "codex arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_409() {
    let harness = terminal::AiHarness {
        command: "codex chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_410() {
    let harness = terminal::AiHarness {
        command: "codex exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_411() {
    let harness = terminal::AiHarness {
        command: "codex run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_412() {
    let harness = terminal::AiHarness {
        command: "codex-",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_413() {
    let harness = terminal::AiHarness {
        command: "codex-cli",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_414() {
    let harness = terminal::AiHarness {
        command: "codex.exe",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_415() {
    let harness = terminal::AiHarness {
        command: "codex2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_416() {
    let harness = terminal::AiHarness {
        command: "copilo",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_417() {
    let harness = terminal::AiHarness {
        command: "copilot\n",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_418() {
    let harness = terminal::AiHarness {
        command: "copilot ",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_419() {
    let harness = terminal::AiHarness {
        command: "copilot --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_420() {
    let harness = terminal::AiHarness {
        command: "copilot --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_421() {
    let harness = terminal::AiHarness {
        command: "copilot --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_422() {
    let harness = terminal::AiHarness {
        command: "copilot -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_423() {
    let harness = terminal::AiHarness {
        command: "copilot arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_424() {
    let harness = terminal::AiHarness {
        command: "copilot chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_425() {
    let harness = terminal::AiHarness {
        command: "copilot exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_426() {
    let harness = terminal::AiHarness {
        command: "copilot run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_427() {
    let harness = terminal::AiHarness {
        command: "copilot-",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_428() {
    let harness = terminal::AiHarness {
        command: "copilot.exe",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_429() {
    let harness = terminal::AiHarness {
        command: "copilot2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_430() {
    let harness = terminal::AiHarness {
        command: "cp",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_431() {
    let harness = terminal::AiHarness {
        command: "curl",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_432() {
    let harness = terminal::AiHarness {
        command: "cx",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_433() {
    let harness = terminal::AiHarness {
        command: "docker",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_434() {
    let harness = terminal::AiHarness {
        command: "dotnet",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_435() {
    let harness = terminal::AiHarness {
        command: "echo",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_436() {
    let harness = terminal::AiHarness {
        command: "emacs",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_437() {
    let harness = terminal::AiHarness {
        command: "env",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_438() {
    let harness = terminal::AiHarness {
        command: "fish",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_439() {
    let harness = terminal::AiHarness {
        command: "g",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_440() {
    let harness = terminal::AiHarness {
        command: "gcloud",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_441() {
    let harness = terminal::AiHarness {
        command: "gemin",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_442() {
    let harness = terminal::AiHarness {
        command: "gemini\n",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_443() {
    let harness = terminal::AiHarness {
        command: "gemini ",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_444() {
    let harness = terminal::AiHarness {
        command: "gemini --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_445() {
    let harness = terminal::AiHarness {
        command: "gemini --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_446() {
    let harness = terminal::AiHarness {
        command: "gemini --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_447() {
    let harness = terminal::AiHarness {
        command: "gemini -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_448() {
    let harness = terminal::AiHarness {
        command: "gemini arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_449() {
    let harness = terminal::AiHarness {
        command: "gemini chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_450() {
    let harness = terminal::AiHarness {
        command: "gemini exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_451() {
    let harness = terminal::AiHarness {
        command: "gemini run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_452() {
    let harness = terminal::AiHarness {
        command: "gemini-",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_453() {
    let harness = terminal::AiHarness {
        command: "gemini-cli",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_454() {
    let harness = terminal::AiHarness {
        command: "gemini.exe",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_455() {
    let harness = terminal::AiHarness {
        command: "gemini2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_456() {
    let harness = terminal::AiHarness {
        command: "gg",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_457() {
    let harness = terminal::AiHarness {
        command: "git",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_458() {
    let harness = terminal::AiHarness {
        command: "github-copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_459() {
    let harness = terminal::AiHarness {
        command: "go",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_460() {
    let harness = terminal::AiHarness {
        command: "helm",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_461() {
    let harness = terminal::AiHarness {
        command: "htop",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_462() {
    let harness = terminal::AiHarness {
        command: "java",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_463() {
    let harness = terminal::AiHarness {
        command: "javac",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_464() {
    let harness = terminal::AiHarness {
        command: "kiro",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_465() {
    let harness = terminal::AiHarness {
        command: "kiro-cli",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_466() {
    let harness = terminal::AiHarness {
        command: "kiro-cli-chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_467() {
    let harness = terminal::AiHarness {
        command: "kubectl",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_468() {
    let harness = terminal::AiHarness {
        command: "less",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_469() {
    let harness = terminal::AiHarness {
        command: "llm",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_470() {
    let harness = terminal::AiHarness {
        command: "ls",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_471() {
    let harness = terminal::AiHarness {
        command: "make",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_472() {
    let harness = terminal::AiHarness {
        command: "man",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_473() {
    let harness = terminal::AiHarness {
        command: "model",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_474() {
    let harness = terminal::AiHarness {
        command: "my-claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_475() {
    let harness = terminal::AiHarness {
        command: "node",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_476() {
    let harness = terminal::AiHarness {
        command: "nu",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_477() {
    let harness = terminal::AiHarness {
        command: "nvim",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_478() {
    let harness = terminal::AiHarness {
        command: "o",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_479() {
    let harness = terminal::AiHarness {
        command: "oc",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_480() {
    let harness = terminal::AiHarness {
        command: "opencod",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_481() {
    let harness = terminal::AiHarness {
        command: "opencode\n",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_482() {
    let harness = terminal::AiHarness {
        command: "opencode ",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_483() {
    let harness = terminal::AiHarness {
        command: "opencode --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_484() {
    let harness = terminal::AiHarness {
        command: "opencode --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_485() {
    let harness = terminal::AiHarness {
        command: "opencode --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_486() {
    let harness = terminal::AiHarness {
        command: "opencode -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_487() {
    let harness = terminal::AiHarness {
        command: "opencode arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_488() {
    let harness = terminal::AiHarness {
        command: "opencode chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_489() {
    let harness = terminal::AiHarness {
        command: "opencode exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_490() {
    let harness = terminal::AiHarness {
        command: "opencode run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_491() {
    let harness = terminal::AiHarness {
        command: "opencode-",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_492() {
    let harness = terminal::AiHarness {
        command: "opencode-ai",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_493() {
    let harness = terminal::AiHarness {
        command: "opencode.exe",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_494() {
    let harness = terminal::AiHarness {
        command: "opencode2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_495() {
    let harness = terminal::AiHarness {
        command: "p",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_496() {
    let harness = terminal::AiHarness {
        command: "pwsh",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_497() {
    let harness = terminal::AiHarness {
        command: "python",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_498() {
    let harness = terminal::AiHarness {
        command: "ruby",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_499() {
    let harness = terminal::AiHarness {
        command: "rustc",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_500() {
    let harness = terminal::AiHarness {
        command: "screen",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_501() {
    let harness = terminal::AiHarness {
        command: "sh",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_502() {
    let harness = terminal::AiHarness {
        command: "ssh",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_503() {
    let harness = terminal::AiHarness {
        command: "sudo",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_504() {
    let harness = terminal::AiHarness {
        command: "terraform",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_505() {
    let harness = terminal::AiHarness {
        command: "tmux",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_506() {
    let harness = terminal::AiHarness {
        command: "vim",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_507() {
    let harness = terminal::AiHarness {
        command: "wget",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_508() {
    let harness = terminal::AiHarness {
        command: "x",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_509() {
    let harness = terminal::AiHarness {
        command: "zsh",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_510() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_511() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_512() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_513() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_514() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_515() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_516() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_517() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_518() {
    let harness = terminal::AiHarness {
        command: "~/bin/claude run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_519() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_520() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_521() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_522() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_523() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_524() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_525() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_526() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_527() {
    let harness = terminal::AiHarness {
        command: "~/bin/codex run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_528() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_529() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_530() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_531() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_532() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_533() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_534() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_535() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_536() {
    let harness = terminal::AiHarness {
        command: "~/bin/copilot run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_537() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_538() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_539() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_540() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_541() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_542() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_543() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_544() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_545() {
    let harness = terminal::AiHarness {
        command: "~/bin/gemini run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_546() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_547() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode --flag",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_548() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode --help",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_549() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode --version",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_550() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode -v",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_551() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode arg1 arg2",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_552() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode chat",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_553() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode exec",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_case_554() {
    let harness = terminal::AiHarness {
        command: "~/bin/opencode run",
        name: "name",
    };
    assert_eq!(icon_for_ai_harness(Some(&harness)), IconName::Sparkle);
}

#[test]
fn icon_harness_none() {
    assert_eq!(icon_for_ai_harness(None), IconName::Terminal);
}

#[test]
fn preferred_split_cwd_matrix_555() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_556() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_557() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_558() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_559() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_560() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_561() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_562() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_563() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_564() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_565() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_566() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_567() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_568() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_569() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_570() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_571() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_572() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_573() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_574() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_575() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_576() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_577() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_578() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_579() {
    let terminal = Some(PathBuf::from("/"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_580() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_581() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_582() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_583() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_584() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_585() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_586() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_587() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_588() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_589() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_590() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_591() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_592() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_593() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_594() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_595() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_596() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_597() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_598() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_599() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_600() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_601() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_602() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_603() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_604() {
    let terminal = Some(PathBuf::from("/tmp"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_605() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_606() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_607() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_608() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_609() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_610() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_611() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_612() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_613() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_614() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_615() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_616() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_617() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_618() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_619() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_620() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_621() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_622() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_623() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_624() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_625() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_626() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_627() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_628() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_629() {
    let terminal = Some(PathBuf::from("/Users"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_630() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_631() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_632() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_633() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_634() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_635() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_636() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_637() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_638() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_639() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_640() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_641() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_642() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_643() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_644() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_645() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_646() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_647() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_648() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_649() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_650() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_651() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_652() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_653() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_654() {
    let terminal = Some(PathBuf::from("/Users/test"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_655() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_656() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_657() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_658() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_659() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_660() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_661() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_662() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_663() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_664() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_665() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_666() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_667() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_668() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_669() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_670() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_671() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_672() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_673() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_674() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_675() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_676() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_677() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_678() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_679() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_680() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_681() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_682() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_683() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_684() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_685() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_686() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_687() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_688() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_689() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_690() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_691() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_692() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_693() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_694() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_695() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_696() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_697() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_698() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_699() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_700() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_701() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_702() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_703() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_704() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_705() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_706() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_707() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_708() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_709() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_710() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_711() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_712() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_713() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_714() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_715() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_716() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_717() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_718() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_719() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_720() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_721() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_722() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_723() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_724() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_725() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_726() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_727() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_728() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_729() {
    let terminal = Some(PathBuf::from("/repo"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_730() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_731() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_732() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_733() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_734() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_735() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_736() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_737() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_738() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_739() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_740() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_741() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_742() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_743() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_744() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_745() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_746() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_747() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_748() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_749() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_750() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_751() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_752() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_753() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_754() {
    let terminal = Some(PathBuf::from("/repo/src"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_755() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_756() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_757() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_758() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_759() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_760() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_761() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_762() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_763() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_764() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_765() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_766() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_767() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_768() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_769() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_770() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_771() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_772() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_773() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_774() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_775() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_776() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_777() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_778() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_779() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_780() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_781() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_782() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_783() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_784() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_785() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_786() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_787() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_788() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_789() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_790() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_791() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_792() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_793() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_794() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_795() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_796() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_797() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_798() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_799() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_800() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_801() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_802() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_803() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_804() {
    let terminal = Some(PathBuf::from("."));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_805() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_806() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_807() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_808() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_809() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_810() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_811() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_812() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_813() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_814() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_815() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_816() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_817() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_818() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_819() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_820() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_821() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_822() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_823() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_824() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_825() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_826() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_827() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_828() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_829() {
    let terminal = Some(PathBuf::from(".."));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_830() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_831() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_832() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_833() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_834() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_835() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_836() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_837() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_838() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_839() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_840() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_841() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_842() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_843() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_844() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_845() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_846() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_847() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_848() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_849() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_850() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_851() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_852() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_853() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_854() {
    let terminal = Some(PathBuf::from("relative/path"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_855() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_856() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_857() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_858() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_859() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_860() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_861() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_862() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_863() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_864() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_865() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_866() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_867() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_868() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_869() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_870() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_871() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_872() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_873() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_874() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_875() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_876() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_877() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_878() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_879() {
    let terminal = Some(PathBuf::from(""));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_880() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_881() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_882() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_883() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_884() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_885() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_886() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_887() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_888() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_889() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_890() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_891() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_892() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_893() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_894() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_895() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_896() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_897() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_898() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_899() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_900() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_901() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_902() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_903() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_904() {
    let terminal = Some(PathBuf::from("/with space/path"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_905() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_906() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_907() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_908() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_909() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_910() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_911() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_912() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_913() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_914() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_915() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_916() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_917() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_918() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_919() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_920() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_921() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_922() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_923() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_924() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_925() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_926() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_927() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_928() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_929() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_930() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_931() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_932() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_933() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_934() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_935() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_936() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_937() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_938() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_939() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_940() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_941() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_942() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_943() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_944() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_945() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_946() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_947() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_948() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_949() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_950() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_951() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_952() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_953() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_954() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_955() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_956() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_957() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_958() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_959() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_960() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_961() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_962() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_963() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_964() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_965() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_966() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_967() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_968() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_969() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_970() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_971() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_972() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_973() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_974() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_975() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_976() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_977() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_978() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_979() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_980() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_981() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_982() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_983() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_984() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_985() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_986() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_987() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_988() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_989() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_990() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_991() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_992() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_993() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_994() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_995() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_996() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_997() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_998() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_999() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1000() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1001() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1002() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1003() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1004() {
    let terminal = Some(PathBuf::from("/opt"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1005() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1006() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1007() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1008() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1009() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1010() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1011() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1012() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1013() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1014() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1015() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1016() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1017() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1018() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1019() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1020() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1021() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1022() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1023() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1024() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1025() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1026() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1027() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1028() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1029() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1030() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1031() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1032() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1033() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1034() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1035() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1036() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1037() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1038() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1039() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1040() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1041() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1042() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1043() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1044() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1045() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1046() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1047() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1048() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1049() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1050() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1051() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1052() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1053() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1054() {
    let terminal = Some(PathBuf::from("/home/user"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1055() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1056() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1057() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1058() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1059() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1060() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1061() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1062() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1063() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1064() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1065() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1066() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1067() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1068() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1069() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1070() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1071() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1072() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1073() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1074() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1075() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1076() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1077() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1078() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1079() {
    let terminal = Some(PathBuf::from("/srv/app"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1080() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1081() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1082() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1083() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1084() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1085() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1086() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1087() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1088() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1089() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1090() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1091() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1092() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1093() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1094() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1095() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1096() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1097() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1098() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1099() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1100() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1101() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1102() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1103() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1104() {
    let terminal = Some(PathBuf::from("C:/repo"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1105() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1106() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1107() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1108() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1109() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1110() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1111() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1112() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1113() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1114() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1115() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1116() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1117() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1118() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1119() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1120() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1121() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1122() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1123() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1124() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1125() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1126() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1127() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1128() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1129() {
    let terminal = Some(PathBuf::from("./src"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1130() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1131() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1132() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1133() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1134() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1135() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1136() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1137() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1138() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1139() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1140() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1141() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1142() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1143() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1144() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1145() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1146() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1147() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1148() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1149() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1150() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1151() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1152() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1153() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1154() {
    let terminal = Some(PathBuf::from("../lib"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1155() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1156() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1157() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1158() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1159() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1160() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1161() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1162() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1163() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1164() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1165() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1166() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1167() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1168() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1169() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1170() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1171() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1172() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1173() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1174() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1175() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1176() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1177() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1178() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_matrix_1179() {
    let terminal = Some(PathBuf::from("nested/dir"));
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), fallback), terminal);
}

#[test]
fn preferred_split_cwd_fallback_1180() {
    let fallback = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1181() {
    let fallback = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1182() {
    let fallback = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1183() {
    let fallback = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1184() {
    let fallback = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1185() {
    let fallback = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1186() {
    let fallback = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1187() {
    let fallback = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1188() {
    let fallback = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1189() {
    let fallback = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1190() {
    let fallback = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1191() {
    let fallback = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1192() {
    let fallback = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1193() {
    let fallback = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1194() {
    let fallback = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1195() {
    let fallback = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1196() {
    let fallback = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1197() {
    let fallback = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1198() {
    let fallback = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1199() {
    let fallback = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1200() {
    let fallback = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1201() {
    let fallback = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1202() {
    let fallback = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1203() {
    let fallback = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_fallback_1204() {
    let fallback = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(None, fallback.clone()), fallback);
}

#[test]
fn preferred_split_cwd_terminal_only_1205() {
    let terminal = Some(PathBuf::from("/"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1206() {
    let terminal = Some(PathBuf::from("/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1207() {
    let terminal = Some(PathBuf::from("/Users"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1208() {
    let terminal = Some(PathBuf::from("/Users/test"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1209() {
    let terminal = Some(PathBuf::from("/Users/test/project"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1210() {
    let terminal = Some(PathBuf::from("/a/b/c/d/e"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1211() {
    let terminal = Some(PathBuf::from("/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1212() {
    let terminal = Some(PathBuf::from("/repo/src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1213() {
    let terminal = Some(PathBuf::from("/repo/target/debug"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1214() {
    let terminal = Some(PathBuf::from("."));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1215() {
    let terminal = Some(PathBuf::from(".."));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1216() {
    let terminal = Some(PathBuf::from("relative/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1217() {
    let terminal = Some(PathBuf::from(""));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1218() {
    let terminal = Some(PathBuf::from("/with space/path"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1219() {
    let terminal = Some(PathBuf::from("/unicode/путь"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1220() {
    let terminal = Some(PathBuf::from("/path-with-dash"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1221() {
    let terminal = Some(PathBuf::from("/path_with_underscore"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1222() {
    let terminal = Some(PathBuf::from("/opt"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1223() {
    let terminal = Some(PathBuf::from("/var/tmp"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1224() {
    let terminal = Some(PathBuf::from("/home/user"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1225() {
    let terminal = Some(PathBuf::from("/srv/app"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1226() {
    let terminal = Some(PathBuf::from("C:/repo"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1227() {
    let terminal = Some(PathBuf::from("./src"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1228() {
    let terminal = Some(PathBuf::from("../lib"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_terminal_only_1229() {
    let terminal = Some(PathBuf::from("nested/dir"));
    assert_eq!(preferred_split_cwd(terminal.clone(), None), terminal);
}

#[test]
fn preferred_split_cwd_both_missing() {
    assert_eq!(preferred_split_cwd(None, None), None);
}
