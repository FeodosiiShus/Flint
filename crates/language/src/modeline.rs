#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1228 lines")
)]
use regex::Regex;
use std::{num::NonZeroU32, sync::LazyLock};

/// The settings extracted from an emacs/vim modelines.
///
/// The parsing tries to best match the modeline directives and
/// variables to Zed, matching LanguageSettings fields.
/// The mode mapping is done later thanks to the LanguageRegistry.
///
/// It is not exhaustive, but covers the most common settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelineSettings {
    /// The emacs mode or vim filetype.
    pub mode: Option<String>,
    /// How many columns a tab should occupy.
    pub tab_size: Option<NonZeroU32>,
    /// Whether to indent lines using tab characters, as opposed to multiple
    /// spaces.
    pub hard_tabs: Option<bool>,
    /// The number of bytes that comprise the indentation.
    pub indent_size: Option<NonZeroU32>,
    /// Whether to auto-indent lines.
    pub auto_indent: Option<bool>,
    /// The column at which to soft-wrap lines.
    pub preferred_line_length: Option<NonZeroU32>,
    /// Whether to ensure a final newline at the end of the file.
    pub ensure_final_newline: Option<bool>,
    /// Whether to show trailing whitespace on the editor.
    pub show_trailing_whitespace: Option<bool>,

    /// Emacs modeline variables that were parsed but not mapped to Zed settings.
    /// Stored as (variable-name, value) pairs.
    pub emacs_extra_variables: Vec<(String, String)>,
    /// Vim modeline options that were parsed but not mapped to Zed settings.
    /// Stored as (option-name, value) pairs.
    pub vim_extra_variables: Vec<(String, Option<String>)>,
}

impl ModelineSettings {
    fn has_settings(&self) -> bool {
        self != &Self::default()
    }
}

/// Parse modelines from file content.
///
/// Supports:
/// - Emacs modelines: -*- mode: rust; tab-width: 4; indent-tabs-mode: nil; -*- and "Local Variables"
/// - Vim modelines: vim: set ft=rust ts=4 sw=4 et:
pub fn parse_modeline(first_lines: &[&str], last_lines: &[&str]) -> Option<ModelineSettings> {
    let mut settings = ModelineSettings::default();

    parse_modelines(first_lines, &mut settings);

    // Parse Emacs Local Variables in last lines
    parse_emacs_local_variables(last_lines, &mut settings);

    // Also check for vim modelines in last lines if we don't have settings yet
    if !settings.has_settings() {
        parse_vim_modelines(last_lines, &mut settings);
    }

    Some(settings).filter(|s| s.has_settings())
}

fn parse_modelines(modelines: &[&str], settings: &mut ModelineSettings) {
    for line in modelines {
        parse_emacs_modeline(line, settings);
        // if emacs is set, do not check for vim modelines
        if settings.has_settings() {
            return;
        }
    }

    parse_vim_modelines(modelines, settings);
}

static EMACS_MODELINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-\*-\s*(.+?)\s*-\*-").expect("valid regex"));

/// Parse Emacs-style modelines
/// Format: -*- mode: rust; tab-width: 4; indent-tabs-mode: nil; -*-
/// See Emacs (set-auto-mode)
fn parse_emacs_modeline(line: &str, settings: &mut ModelineSettings) {
    let Some(captures) = EMACS_MODELINE_RE.captures(line) else {
        return;
    };
    let Some(modeline_content) = captures.get(1).map(|m| m.as_str()) else {
        return;
    };
    for part in modeline_content.split(';') {
        parse_emacs_key_value(part, settings, true);
    }
}

/// Parse Emacs-style Local Variables block
///
/// Emacs supports a "Local Variables" block at the end of files:
/// ```text
/// /* Local Variables: */
/// /* mode: c */
/// /* tab-width: 4 */
/// /* End: */
/// ```
///
/// Emacs related code is hack-local-variables--find-variables in
/// https://cgit.git.savannah.gnu.org/cgit/emacs.git/tree/lisp/files.el#n4346
fn parse_emacs_local_variables(lines: &[&str], settings: &mut ModelineSettings) {
    const LOCAL_VARIABLES: &str = "Local Variables:";

    let Some((start_idx, prefix, suffix)) = lines.iter().enumerate().find_map(|(i, line)| {
        let prefix_len = line.find(LOCAL_VARIABLES)?;
        let suffix_start = prefix_len + LOCAL_VARIABLES.len();
        Some((i, line.get(..prefix_len)?, line.get(suffix_start..)?))
    }) else {
        return;
    };

    let mut continuation = String::new();

    for line in &lines[start_idx + 1..] {
        let Some(content) = line
            .strip_prefix(prefix)
            .and_then(|l| l.strip_suffix(suffix))
            .map(str::trim)
        else {
            return;
        };

        if let Some(continued) = content.strip_suffix('\\') {
            continuation.push_str(continued);
            continue;
        }

        let to_parse = if continuation.is_empty() {
            content
        } else {
            continuation.push_str(content);
            &continuation
        };

        if to_parse == "End:" {
            return;
        }

        parse_emacs_key_value(to_parse, settings, false);
        continuation.clear();
    }
}

fn parse_emacs_key_value(part: &str, settings: &mut ModelineSettings, bare: bool) {
    let part = part.trim();
    if part.is_empty() {
        return;
    }

    if let Some((key, value)) = part.split_once(':') {
        let key = key.trim();
        let value = value.trim();

        match key.to_lowercase().as_str() {
            "mode" => {
                settings.mode = Some(value.to_string());
            }
            "c-basic-offset" | "python-indent-offset" => {
                if let Ok(size) = value.parse::<NonZeroU32>() {
                    settings.indent_size = Some(size);
                }
            }
            "fill-column" => {
                if let Ok(size) = value.parse::<NonZeroU32>() {
                    settings.preferred_line_length = Some(size);
                }
            }
            "tab-width" => {
                if let Ok(size) = value.parse::<NonZeroU32>() {
                    settings.tab_size = Some(size);
                }
            }
            "indent-tabs-mode" => {
                settings.hard_tabs = Some(value != "nil");
            }
            "electric-indent-mode" => {
                settings.auto_indent = Some(value != "nil");
            }
            "require-final-newline" => {
                settings.ensure_final_newline = Some(value != "nil");
            }
            "show-trailing-whitespace" => {
                settings.show_trailing_whitespace = Some(value != "nil");
            }
            key => settings
                .emacs_extra_variables
                .push((key.to_string(), value.to_string())),
        }
    } else if bare {
        // Handle bare mode specification (e.g., -*- rust -*-)
        settings.mode = Some(part.to_string());
    }
}

fn parse_vim_modelines(modelines: &[&str], settings: &mut ModelineSettings) {
    for line in modelines {
        parse_vim_modeline(line, settings);
    }
}

// Vim requires whitespace before the `{vi:|vim:|ex:}` marker. As an exception,
// `vi:` and `vim:` may also appear at the start of a line, but `ex:` may not as
// Vim ignores a leading `ex:` since it could be short for `example:`.
static VIM_MODELINE_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        // Second form: [text{white}]{vi:|vim:|Vim:|ex:}[white]se[t] {options}:[text]
        // Allow escaped colons in options: match non-colon chars or backslash followed by any char
        r"(?:(?:^|\s)(?:vi|vim|Vim)|\sex):\s*se(?:t)?\s+((?:[^\\:]|\\.)*):",
        // First form: [text{white}]{vi:|vim:|ex:}[white]{options}
        r"(?:(?:^|\s)(?:vi|vim)|\sex):\s*(.+)",
    ]
    .iter()
    .map(|pattern| Regex::new(pattern).expect("valid regex"))
    .collect()
});

/// Parse Vim-style modelines
/// Supports both forms:
/// 1. First form: vi:noai:sw=3 ts=6
/// 2. Second form: vim: set ft=rust ts=4 sw=4 et:
fn parse_vim_modeline(line: &str, settings: &mut ModelineSettings) {
    for re in VIM_MODELINE_PATTERNS.iter() {
        if let Some(captures) = re.captures(line) {
            if let Some(options) = captures.get(1) {
                parse_vim_settings(options.as_str().trim(), settings);
                break;
            }
        }
    }
}

fn parse_vim_settings(content: &str, settings: &mut ModelineSettings) {
    fn split_colon_unescape(input: &str) -> Vec<String> {
        let mut split = Vec::new();
        let mut str = String::new();
        let mut chars = input.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some(escaped_char) => str.push(escaped_char),
                    None => str.push('\\'),
                }
            } else if c == ':' {
                split.push(std::mem::take(&mut str));
            } else {
                str.push(c);
            }
        }
        split.push(str);
        split
    }

    let parts = split_colon_unescape(content);
    for colon_part in parts {
        let colon_part = colon_part.trim();
        if colon_part.is_empty() {
            continue;
        }

        // Each colon part might contain space-separated options
        for part in colon_part.split_whitespace() {
            if let Some((key, value)) = part.split_once('=') {
                match key {
                    "ft" | "filetype" => {
                        settings.mode = Some(value.to_string());
                    }
                    "ts" | "tabstop" => {
                        if let Ok(size) = value.parse::<NonZeroU32>() {
                            settings.tab_size = Some(size);
                        }
                    }
                    "sw" | "shiftwidth" => {
                        if let Ok(size) = value.parse::<NonZeroU32>() {
                            settings.indent_size = Some(size);
                        }
                    }
                    "tw" | "textwidth" => {
                        if let Ok(size) = value.parse::<NonZeroU32>() {
                            settings.preferred_line_length = Some(size);
                        }
                    }
                    _ => {
                        settings
                            .vim_extra_variables
                            .push((key.to_string(), Some(value.to_string())));
                    }
                }
            } else {
                match part {
                    "ai" | "autoindent" => {
                        settings.auto_indent = Some(true);
                    }
                    "noai" | "noautoindent" => {
                        settings.auto_indent = Some(false);
                    }
                    "et" | "expandtab" => {
                        settings.hard_tabs = Some(false);
                    }
                    "noet" | "noexpandtab" => {
                        settings.hard_tabs = Some(true);
                    }
                    "eol" | "endofline" => {
                        settings.ensure_final_newline = Some(true);
                    }
                    "noeol" | "noendofline" => {
                        settings.ensure_final_newline = Some(false);
                    }
                    "set" => {
                        // Ignore the "set" keyword itself
                    }
                    _ => {
                        settings.vim_extra_variables.push((part.to_string(), None));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use indoc::indoc;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_no_modeline() {
        let content = "This is just regular content\nwith no modeline";
        assert!(parse_modeline(&[content], &[content]).is_none());
    }

    #[test]
    fn test_emacs_bare_mode() {
        let content = "/* -*- rust -*- */";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("rust".to_string()),
                ..Default::default()
            }
        );
    }

    #[test]
    fn test_emacs_modeline_parsing() {
        let content = "/* -*- mode: rust; tab-width: 4; indent-tabs-mode: nil; -*- */";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("rust".to_string()),
                tab_size: Some(NonZeroU32::new(4).unwrap()),
                hard_tabs: Some(false),
                ..Default::default()
            }
        );
    }

    #[test]
    fn test_emacs_last_line_parsing() {
        let content = indoc! {r#"
        # Local Variables:
        # compile-command: "cc foo.c -Dfoo=bar -Dhack=whatever \
        #   -Dmumble=blaah"
        # End:
        "#}
        .lines()
        .collect::<Vec<_>>();
        let settings = parse_modeline(&[], &content).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                emacs_extra_variables: vec![(
                    "compile-command".to_string(),
                    "\"cc foo.c -Dfoo=bar -Dhack=whatever -Dmumble=blaah\"".to_string()
                ),],
                ..Default::default()
            }
        );

        let content = indoc! {"
            foo
            /* Local Variables: */
            /* eval: (font-lock-mode -1) */
            /* mode: old-c */
            /* mode: c */
            /* End: */
            /* mode: ignored */
        "}
        .lines()
        .collect::<Vec<_>>();
        let settings = parse_modeline(&[], &content).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("c".to_string()),
                emacs_extra_variables: vec![(
                    "eval".to_string(),
                    "(font-lock-mode -1)".to_string()
                ),],
                ..Default::default()
            }
        );
    }

    #[test]
    fn test_vim_modeline_parsing() {
        // Test second form (set format)
        let content = "// vim: set ft=rust ts=4 sw=4 et:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("rust".to_string()),
                tab_size: Some(NonZeroU32::new(4).unwrap()),
                hard_tabs: Some(false),
                indent_size: Some(NonZeroU32::new(4).unwrap()),
                ..Default::default()
            }
        );

        // Test first form (colon-separated)
        let content = "vi:noai:sw=3:ts=6";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                tab_size: Some(NonZeroU32::new(6).unwrap()),
                auto_indent: Some(false),
                indent_size: Some(NonZeroU32::new(3).unwrap()),
                ..Default::default()
            }
        );
    }

    #[test]
    fn test_vim_modeline_first_form() {
        // Examples from vim specification: vi:noai:sw=3 ts=6
        let content = "   vi:noai:sw=3 ts=6 ";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                tab_size: Some(NonZeroU32::new(6).unwrap()),
                auto_indent: Some(false),
                indent_size: Some(NonZeroU32::new(3).unwrap()),
                ..Default::default()
            }
        );

        // Test with filetype
        let content = "vim:ft=python:ts=8:noet";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("python".to_string()),
                tab_size: Some(NonZeroU32::new(8).unwrap()),
                hard_tabs: Some(true),
                ..Default::default()
            }
        );

        // Using `ex:` should only be interpreted when whitespace separates it
        // from the beginning of the line.
        let content = "ex: filetype=shell";
        assert_eq!(parse_modeline(&[content], &[]), None);

        let content = "\tex: filetype=shell";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("shell".to_string()),
                ..Default::default()
            }
        );
    }

    #[test]
    fn test_vim_modeline_second_form() {
        // Examples from vim specification: /* vim: set ai tw=75: */
        let content = "/* vim: set ai tw=75: */";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                auto_indent: Some(true),
                preferred_line_length: Some(NonZeroU32::new(75).unwrap()),
                ..Default::default()
            }
        );

        // Test with 'Vim:' (capital V)
        let content = "/* Vim: set ai tw=75: */";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                auto_indent: Some(true),
                preferred_line_length: Some(NonZeroU32::new(75).unwrap()),
                ..Default::default()
            }
        );

        // Test 'se' shorthand
        let content = "// vi: se ft=c ts=4:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("c".to_string()),
                tab_size: Some(NonZeroU32::new(4).unwrap()),
                ..Default::default()
            }
        );

        // Test complex modeline with encoding
        let content = "# vim: set ft=python ts=4 sw=4 et encoding=utf-8:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("python".to_string()),
                tab_size: Some(NonZeroU32::new(4).unwrap()),
                hard_tabs: Some(false),
                indent_size: Some(NonZeroU32::new(4).unwrap()),
                vim_extra_variables: vec![("encoding".to_string(), Some("utf-8".to_string()))],
                ..Default::default()
            }
        );
    }

    #[test]
    fn test_vim_modeline_edge_cases() {
        // Test modeline at start of line (compatibility with version 3.0)
        let content = "vi:ts=2:et";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                tab_size: Some(NonZeroU32::new(2).unwrap()),
                hard_tabs: Some(false),
                ..Default::default()
            }
        );

        // Test vim at start of line
        let content = "vim:ft=rust:noet";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("rust".to_string()),
                hard_tabs: Some(true),
                ..Default::default()
            }
        );

        // Test mixed boolean flags
        let content = "vim: set wrap noet ts=8:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                tab_size: Some(NonZeroU32::new(8).unwrap()),
                hard_tabs: Some(true),
                vim_extra_variables: vec![("wrap".to_string(), None)],
                ..Default::default()
            }
        );
    }

    #[test]
    fn test_vim_modeline_invalid_cases() {
        // Test malformed options are ignored gracefully
        let content = "vim: set ts=invalid ft=rust:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(
            settings,
            ModelineSettings {
                mode: Some("rust".to_string()),
                ..Default::default()
            }
        );

        // Test empty modeline content - this should still work as there might be options
        let content = "vim: set :";
        // This should return None because there are no actual options
        let result = parse_modeline(&[content], &[]);
        assert!(result.is_none(), "Expected None but got: {:?}", result);

        // Test modeline without proper format
        let content = "not a modeline";
        assert!(parse_modeline(&[content], &[]).is_none());

        // Test word that looks like modeline but isn't
        let content = "example: this could be confused with ex:";
        assert!(parse_modeline(&[content], &[]).is_none());
    }

    #[test]
    fn test_vim_language_mapping() {
        // Test vim-specific language mappings
        let content = "vim: set ft=sh:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(settings.mode, Some("sh".to_string()));

        let content = "vim: set ft=golang:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(settings.mode, Some("golang".to_string()));

        let content = "vim: set filetype=js:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(settings.mode, Some("js".to_string()));
    }

    #[test]
    fn test_vim_extra_variables() {
        // Test that unknown vim options are stored as extra variables
        let content = "vim: set foldmethod=marker conceallevel=2 custom=value:";
        let settings = parse_modeline(&[content], &[]).unwrap();

        assert!(
            settings
                .vim_extra_variables
                .contains(&("foldmethod".to_string(), Some("marker".to_string())))
        );
        assert!(
            settings
                .vim_extra_variables
                .contains(&("conceallevel".to_string(), Some("2".to_string())))
        );
        assert!(
            settings
                .vim_extra_variables
                .contains(&("custom".to_string(), Some("value".to_string())))
        );
    }

    #[test]
    fn test_modeline_position() {
        // Test modeline in first lines
        let first_lines = ["#!/bin/bash", "# vim: set ft=bash ts=4:"];
        let settings = parse_modeline(&first_lines, &[]).unwrap();
        assert_eq!(settings.mode, Some("bash".to_string()));

        // Test modeline in last lines
        let last_lines = ["", "/* vim: set ft=c: */"];
        let settings = parse_modeline(&[], &last_lines).unwrap();
        assert_eq!(settings.mode, Some("c".to_string()));

        // Test no modeline found
        let content = ["regular content", "no modeline here"];
        assert!(parse_modeline(&content, &content).is_none());
    }

    #[test]
    fn test_vim_modeline_version_checks() {
        // Note: Current implementation doesn't support version checks yet
        // These are tests for future implementation based on vim spec

        // Test version-specific modelines (currently ignored in our implementation)
        let content = "/* vim700: set foldmethod=marker */";
        // Should be ignored for now since we don't support version checks
        assert!(parse_modeline(&[content], &[]).is_none());

        let content = "/* vim>702: set cole=2: */";
        // Should be ignored for now since we don't support version checks
        assert!(parse_modeline(&[content], &[]).is_none());
    }

    #[test]
    fn test_vim_modeline_colon_escaping() {
        // Test colon escaping as mentioned in vim spec

        // According to vim spec: "if you want to include a ':' in a set command precede it with a '\'"
        let content = r#"/* vim: set fdm=expr fde=getline(v\:lnum)=~'{'?'>1'\:'1': */"#;

        let result = parse_modeline(&[content], &[]).unwrap();

        // The modeline should parse fdm=expr and fde=getline(v:lnum)=~'{'?'>1':'1'
        // as extra variables since they're not recognized settings
        assert_eq!(result.vim_extra_variables.len(), 2);
        assert_eq!(
            result.vim_extra_variables[0],
            ("fdm".to_string(), Some("expr".to_string()))
        );
        assert_eq!(
            result.vim_extra_variables[1],
            (
                "fde".to_string(),
                Some("getline(v:lnum)=~'{'?'>1':'1'".to_string())
            )
        );
    }

    #[test]
    fn test_vim_modeline_whitespace_requirements() {
        // Test whitespace requirements from vim spec

        // Valid: whitespace before vi/vim
        let content = "  vim: set ft=rust:";
        assert!(parse_modeline(&[content], &[]).is_some());

        // Valid: tab before vi/vim
        let content = "\tvim: set ft=rust:";
        assert!(parse_modeline(&[content], &[]).is_some());

        // Valid: vi/vim at start of line (compatibility)
        let content = "vim: set ft=rust:";
        assert!(parse_modeline(&[content], &[]).is_some());
    }

    #[test]
    fn test_vim_modeline_comprehensive_examples() {
        // Real-world examples from vim documentation and common usage

        // Python example
        let content = "# vim: set expandtab tabstop=4 shiftwidth=4 softtabstop=4:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(settings.hard_tabs, Some(false));
        assert_eq!(settings.tab_size, Some(NonZeroU32::new(4).unwrap()));

        // C example with multiple options
        let content = "/* vim: set ts=8 sw=8 noet ai cindent: */";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(settings.tab_size, Some(NonZeroU32::new(8).unwrap()));
        assert_eq!(settings.hard_tabs, Some(true));
        assert!(
            settings
                .vim_extra_variables
                .contains(&("cindent".to_string(), None))
        );

        // Shell script example
        let content = "# vi: set ft=sh ts=2 sw=2 et:";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(settings.mode, Some("sh".to_string()));
        assert_eq!(settings.tab_size, Some(NonZeroU32::new(2).unwrap()));
        assert_eq!(settings.hard_tabs, Some(false));

        // First form colon-separated
        let content = "vim:ft=xml:ts=2:sw=2:et";
        let settings = parse_modeline(&[content], &[]).unwrap();
        assert_eq!(settings.mode, Some("xml".to_string()));
        assert_eq!(settings.tab_size, Some(NonZeroU32::new(2).unwrap()));
        assert_eq!(settings.hard_tabs, Some(false));
    }

    #[test]
    fn test_combined_emacs_vim_detection() {
        // Test that both emacs and vim modelines can be detected in the same file

        let first_lines = [
            "#!/usr/bin/env python3",
            "# -*- require-final-newline: t; -*-",
            "# vim: set ft=python ts=4 sw=4 et:",
        ];

        // Should find the emacs modeline first (with coding)
        let settings = parse_modeline(&first_lines, &[]).unwrap();
        assert_eq!(settings.ensure_final_newline, Some(true));
        assert_eq!(settings.tab_size, None);

        // Test vim-only content
        let vim_only = ["# vim: set ft=python ts=4 sw=4 et:"];
        let settings = parse_modeline(&vim_only, &[]).unwrap();
        assert_eq!(settings.mode, Some("python".to_string()));
        assert_eq!(settings.tab_size, Some(NonZeroU32::new(4).unwrap()));
        assert_eq!(settings.hard_tabs, Some(false));
    }

    macro_rules! emacs_first_line_cases {
        ($($name:ident: $line:expr => |$settings:ident| $check:block)*) => {
            $(
                #[test]
                fn $name() {
                    let $settings = parse_modeline(&[$line], &[]).expect("emacs modeline");
                    $check
                }
            )*
        };
    }

    emacs_first_line_cases! {
        emacs_fill_column_maps_preferred_line_length:
            "// -*- fill-column: 100 -*-" => |settings| {
                assert_eq!(settings.preferred_line_length, NonZeroU32::new(100));
            }
        emacs_c_basic_offset_maps_indent_size:
            "// -*- c-basic-offset: 3 -*-" => |settings| {
                assert_eq!(settings.indent_size, NonZeroU32::new(3));
            }
        emacs_python_indent_offset_maps_indent_size:
            "// -*- python-indent-offset: 2 -*-" => |settings| {
                assert_eq!(settings.indent_size, NonZeroU32::new(2));
            }
        emacs_indent_tabs_mode_true_enables_hard_tabs:
            "// -*- indent-tabs-mode: t -*-" => |settings| {
                assert_eq!(settings.hard_tabs, Some(true));
            }
        emacs_indent_tabs_mode_any_non_nil_is_true:
            "// -*- indent-tabs-mode: yes -*-" => |settings| {
                assert_eq!(settings.hard_tabs, Some(true));
            }
        emacs_electric_indent_mode_nil_disables_auto_indent:
            "// -*- electric-indent-mode: nil -*-" => |settings| {
                assert_eq!(settings.auto_indent, Some(false));
            }
        emacs_electric_indent_mode_t_enables_auto_indent:
            "// -*- electric-indent-mode: t -*-" => |settings| {
                assert_eq!(settings.auto_indent, Some(true));
            }
        emacs_require_final_newline_nil_disables:
            "// -*- require-final-newline: nil -*-" => |settings| {
                assert_eq!(settings.ensure_final_newline, Some(false));
            }
        emacs_require_final_newline_t_enables:
            "// -*- require-final-newline: t -*-" => |settings| {
                assert_eq!(settings.ensure_final_newline, Some(true));
            }
        emacs_show_trailing_whitespace_t_enables:
            "// -*- show-trailing-whitespace: t -*-" => |settings| {
                assert_eq!(settings.show_trailing_whitespace, Some(true));
            }
        emacs_show_trailing_whitespace_nil_disables:
            "// -*- show-trailing-whitespace: nil -*-" => |settings| {
                assert_eq!(settings.show_trailing_whitespace, Some(false));
            }
        emacs_unknown_variables_are_retained:
            "// -*- mode: c; fill-column: 80; compile-command: make; -*-" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("c"));
                assert_eq!(settings.preferred_line_length, NonZeroU32::new(80));
                assert_eq!(
                    settings.emacs_extra_variables,
                    vec![("compile-command".to_string(), "make".to_string())]
                );
            }
        emacs_keys_are_matched_case_insensitively:
            "// -*- MODE: Rust; TAB-WIDTH: 8 -*-" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("Rust"));
                assert_eq!(settings.tab_size, NonZeroU32::new(8));
            }
        emacs_zero_tab_width_is_ignored:
            "// -*- mode: rust; tab-width: 0 -*-" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("rust"));
                assert_eq!(settings.tab_size, None);
            }
        emacs_non_numeric_tab_width_is_ignored:
            "// -*- mode: rust; tab-width: wide -*-" => |settings| {
                assert_eq!(settings.tab_size, None);
            }
        emacs_whitespace_around_keys_and_values_is_trimmed:
            "// -*-   mode :   python ;  tab-width :   4   -*-" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("python"));
                assert_eq!(settings.tab_size, NonZeroU32::new(4));
            }
        emacs_empty_parts_between_semicolons_are_ignored:
            "// -*- mode: go;; tab-width: 2;; -*-" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("go"));
                assert_eq!(settings.tab_size, NonZeroU32::new(2));
            }
        emacs_bare_mode_is_trimmed:
            "// -*-   python   -*-" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("python"));
            }
        emacs_bare_mode_with_whitespace_stops_parsing_later_lines:
            "// -*- rust -*-; vim: set ts=8:" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("rust"));
                assert_eq!(settings.tab_size, None);
            }
        emacs_mode_with_colon_beats_following_bare_token:
            "// -*- mode: javascript; js2-basic-offset: 2 -*-" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("javascript"));
                assert_eq!(
                    settings.emacs_extra_variables,
                    vec![("js2-basic-offset".to_string(), "2".to_string())]
                );
            }
        emacs_modeline_inside_comment_prefix_is_found:
            "# example -*- mode: ruby; fill-column: 120 -*- trailing" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("ruby"));
                assert_eq!(settings.preferred_line_length, NonZeroU32::new(120));
            }
    }

    #[test]
    fn emacs_modeline_without_closing_marker_returns_none() {
        assert!(parse_modeline(&["// -*- mode: rust"], &[]).is_none());
    }

    #[test]
    fn emacs_modeline_with_empty_body_returns_none() {
        assert!(parse_modeline(&["// -*-   -*-"], &[]).is_none());
    }

    macro_rules! local_variables_cases {
        ($($name:ident: $lines:expr => |$settings:ident| $check:block)*) => {
            $(
                #[test]
                fn $name() {
                    let lines: Vec<&str> = $lines;
                    let refs: Vec<&str> = lines.to_vec();
                    let $settings = parse_modeline(&[], &refs).expect("local variables");
                    $check
                }
            )*
        };
    }

    local_variables_cases! {
        local_variables_block_parses_tab_width:
            vec!["# Local Variables:", "# tab-width: 3", "# End:"] => |settings| {
                assert_eq!(settings.tab_size, NonZeroU32::new(3));
            }
        local_variables_block_parses_mode:
            vec!["/* Local Variables: */", "/* mode: java */", "/* End: */"] => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("java"));
            }
        local_variables_block_parses_fill_column:
            vec![
                "// Local Variables:",
                "// fill-column: 72",
                "// End:",
            ] => |settings| {
                assert_eq!(settings.preferred_line_length, NonZeroU32::new(72));
            }
        local_variables_block_parses_boolean_flags:
            vec![
                ";; Local Variables:",
                ";; indent-tabs-mode: nil",
                ";; electric-indent-mode: t",
                ";; End:",
            ] => |settings| {
                assert_eq!(settings.hard_tabs, Some(false));
                assert_eq!(settings.auto_indent, Some(true));
            }
        local_variables_block_joins_backslash_continuation:
            vec![
                "# Local Variables:",
                "# compile-command: \"cc -c foo.c \\",
                "#   -DLONG_FLAG=1\"",
                "# End:",
            ] => |settings| {
                assert_eq!(
                    settings.emacs_extra_variables,
                    vec![(
                        "compile-command".to_string(),
                        "\"cc -c foo.c -DLONG_FLAG=1\"".to_string()
                    )]
                );
            }
        local_variables_block_stops_at_non_prefixed_line:
            vec![
                "# Local Variables:",
                "# tab-width: 8",
                "not a variable line",
                "# fill-column: 90",
            ] => |settings| {
                assert_eq!(settings.tab_size, NonZeroU32::new(8));
                assert_eq!(settings.preferred_line_length, None);
            }
        local_variables_block_without_end_still_parses_lines:
            vec!["# Local Variables:", "# tab-width: 6"] => |settings| {
                assert_eq!(settings.tab_size, NonZeroU32::new(6));
            }
        local_variables_block_requires_matching_prefix_and_suffix:
            vec![
                "/* Local Variables: */",
                "/* tab-width: 5 */",
                "  tab-width: 7",
                "/* End: */",
            ] => |settings| {
                assert_eq!(settings.tab_size, NonZeroU32::new(5));
            }
        local_variables_block_allows_text_around_markers:
            vec![
                "prefix Local Variables: suffix",
                "prefix tab-width: 9 suffix",
                "prefix End: suffix",
            ] => |settings| {
                assert_eq!(settings.tab_size, NonZeroU32::new(9));
            }
        local_variables_block_skips_empty_values:
            vec!["# Local Variables:", "# mode: rust", "# tab-width: ", "# End:"] => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("rust"));
                assert_eq!(settings.tab_size, None);
            }
        local_variables_block_treats_vim_line_as_unknown_emacs_variable:
            vec!["# Local Variables:", "# vim: set ts=4:", "# End:"] => |settings| {
                assert_eq!(settings.tab_size, None);
                assert_eq!(
                    settings.emacs_extra_variables,
                    vec![("vim".to_string(), "set ts=4:".to_string())]
                );
            }
    }

    #[test]
    fn local_variables_block_alone_returns_none_when_no_settings() {
        assert!(parse_modeline(&[], &["# Local Variables:", "# End:"]).is_none());
    }

    #[test]
    fn local_variables_block_in_last_lines_parses_even_with_first_lines() {
        let settings = parse_modeline(
            &["#!/bin/sh"],
            &["# Local Variables:", "# tab-width: 2", "# End:"],
        )
        .unwrap();
        assert_eq!(settings.tab_size, NonZeroU32::new(2));
    }

    macro_rules! vim_first_line_cases {
        ($($name:ident: $line:expr => |$settings:ident| $check:block)*) => {
            $(
                #[test]
                fn $name() {
                    let $settings = parse_modeline(&[$line], &[]).expect("vim modeline");
                    $check
                }
            )*
        };
    }

    vim_first_line_cases! {
        vim_set_command_form_parses_filetype:
            "# vim: set ft=rust ts=4 sw=4 et:" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("rust"));
                assert_eq!(settings.tab_size, NonZeroU32::new(4));
                assert_eq!(settings.indent_size, NonZeroU32::new(4));
                assert_eq!(settings.hard_tabs, Some(false));
            }
        vim_short_set_command_form_parses_options:
            "# vim: se filetype=python tabstop=2 shiftwidth=2:" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("python"));
                assert_eq!(settings.tab_size, NonZeroU32::new(2));
                assert_eq!(settings.indent_size, NonZeroU32::new(2));
            }
        vim_colon_separated_form_parses_options:
            "# vim:ft=xml:ts=2:sw=2:et" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("xml"));
                assert_eq!(settings.tab_size, NonZeroU32::new(2));
                assert_eq!(settings.hard_tabs, Some(false));
            }
        vim_capitalized_marker_is_recognized:
            "# Vim: set ft=go ts=8:" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("go"));
                assert_eq!(settings.tab_size, NonZeroU32::new(8));
            }
        vim_vi_marker_is_recognized:
            "# vi: set ft=sh ts=2 sw=2:" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("sh"));
                assert_eq!(settings.tab_size, NonZeroU32::new(2));
            }
        vim_ex_marker_requires_leading_whitespace:
            "  ex: set ft=lua ts=3:" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("lua"));
                assert_eq!(settings.tab_size, NonZeroU32::new(3));
            }
        vim_autoindent_and_noautoindent_toggle:
            "vim: set ai noai:" => |settings| {
                assert_eq!(settings.auto_indent, Some(false));
            }
        vim_noai_followed_by_ai_wins_last:
            "vim: set noai ai:" => |settings| {
                assert_eq!(settings.auto_indent, Some(true));
            }
        vim_noexpandtab_enables_hard_tabs:
            "vim: set noet:" => |settings| {
                assert_eq!(settings.hard_tabs, Some(true));
            }
        vim_expandtab_disables_hard_tabs:
            "vim: set noexpandtab expandtab:" => |settings| {
                assert_eq!(settings.hard_tabs, Some(false));
            }
        vim_eol_and_noeol_toggle_final_newline:
            "vim: set eol noeol:" => |settings| {
                assert_eq!(settings.ensure_final_newline, Some(false));
            }
        vim_noendofline_then_endofline_wins_last:
            "vim: set noendofline endofline:" => |settings| {
                assert_eq!(settings.ensure_final_newline, Some(true));
            }
        vim_textwidth_maps_preferred_line_length:
            "vim: set tw=88:" => |settings| {
                assert_eq!(settings.preferred_line_length, NonZeroU32::new(88));
            }
        vim_textwidth_long_name_maps_preferred_line_length:
            "vim: set textwidth=99:" => |settings| {
                assert_eq!(settings.preferred_line_length, NonZeroU32::new(99));
            }
        vim_unknown_flag_goes_to_extra_variables_without_value:
            "vim: set cindent:" => |settings| {
                assert_eq!(
                    settings.vim_extra_variables,
                    vec![("cindent".to_string(), None)]
                );
            }
        vim_unknown_key_value_goes_to_extra_variables_with_value:
            "vim: set colorcolumn=80:" => |settings| {
                assert_eq!(
                    settings.vim_extra_variables,
                    vec![("colorcolumn".to_string(), Some("80".to_string()))]
                );
            }
        vim_invalid_numeric_values_are_ignored:
            "vim: set ft=rust ts=0 sw=abc tw=:" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("rust"));
                assert_eq!(settings.tab_size, None);
                assert_eq!(settings.indent_size, None);
                assert_eq!(settings.preferred_line_length, None);
            }
        vim_max_nonzero_numeric_values_are_kept:
            "vim: set ts=100 sw=8:" => |settings| {
                assert_eq!(settings.tab_size, NonZeroU32::new(100));
                assert_eq!(settings.indent_size, NonZeroU32::new(8));
            }
        vim_escaped_colon_stays_in_option_value:
            "vim: set statusline=a\\:b ts=2:" => |settings| {
                assert_eq!(settings.tab_size, NonZeroU32::new(2));
                assert_eq!(
                    settings.vim_extra_variables,
                    vec![("statusline".to_string(), Some("a:b".to_string()))]
                );
            }
        vim_backslash_escapes_space_in_option_value:
            "vim: set statusline=abc\\ ts=2:" => |settings| {
                assert_eq!(settings.tab_size, NonZeroU32::new(2));
                assert_eq!(
                    settings.vim_extra_variables,
                    vec![("statusline".to_string(), Some("abc".to_string()))]
                );
            }
        vim_leading_text_before_marker_is_accepted:
            "/* some comment vim: set ft=javascript ts=2: */" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("javascript"));
                assert_eq!(settings.tab_size, NonZeroU32::new(2));
            }
        vim_first_form_without_terminating_colon_parses_options:
            "vim: set ft=rust ts=4" => |settings| {
                assert_eq!(settings.mode.as_deref(), Some("rust"));
                assert_eq!(settings.tab_size, NonZeroU32::new(4));
            }
    }

    #[test]
    fn vim_ex_marker_at_line_start_is_ignored() {
        assert!(parse_modeline(&["ex: set ft=lua ts=3:"], &[]).is_none());
    }

    #[test]
    fn vim_modeline_with_only_empty_options_returns_none() {
        assert!(parse_modeline(&["vim: set :"], &[]).is_none());
    }

    #[test]
    fn vim_first_form_with_only_spaces_is_ignored() {
        assert!(parse_modeline(&["vim:   :"], &[]).is_none());
    }

    #[test]
    fn parse_modeline_reads_last_lines_for_vim_when_first_lines_have_none() {
        let settings = parse_modeline(&["plain text"], &["# vim: set ft=rust ts=8:"]).unwrap();
        assert_eq!(settings.mode.as_deref(), Some("rust"));
        assert_eq!(settings.tab_size, NonZeroU32::new(8));
    }

    #[test]
    fn emacs_first_line_settings_prevent_last_line_vim_parsing() {
        let settings =
            parse_modeline(&["# -*- mode: python -*-"], &["# vim: set ft=rust ts=8:"]).unwrap();
        assert_eq!(settings.mode.as_deref(), Some("python"));
        assert_eq!(settings.tab_size, None);
    }

    #[test]
    fn last_lines_are_ignored_when_first_lines_already_have_vim_settings() {
        let settings = parse_modeline(&["# vim: set ts=2:"], &["# vim: set ts=8:"]).unwrap();
        assert_eq!(settings.tab_size, NonZeroU32::new(2));
    }

    #[test]
    fn multiple_first_lines_stop_checking_vim_after_emacs_match() {
        let settings = parse_modeline(
            &[
                "#!/usr/bin/env python3",
                "# -*- mode: python; tab-width: 4 -*-",
                "# vim: set ts=8:",
            ],
            &[],
        )
        .unwrap();
        assert_eq!(settings.mode.as_deref(), Some("python"));
        assert_eq!(settings.tab_size, NonZeroU32::new(4));
    }

    #[test]
    fn multiple_first_lines_check_vim_after_lines_without_modeline() {
        let settings =
            parse_modeline(&["line one", "line two", "# vim: set ft=c ts=4:"], &[]).unwrap();
        assert_eq!(settings.mode.as_deref(), Some("c"));
        assert_eq!(settings.tab_size, NonZeroU32::new(4));
    }

    #[test]
    fn parse_modeline_with_empty_inputs_returns_none() {
        assert!(parse_modeline(&[], &[]).is_none());
    }

    #[test]
    fn parse_modeline_ignores_plain_comment_mentions() {
        assert!(parse_modeline(&["// modeline: rust", "// not a directive"], &[]).is_none());
    }
}
