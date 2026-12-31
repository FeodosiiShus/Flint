use std::num::NonZeroU32;

use super::ModelineSettings;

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
pub(super) fn parse_emacs_local_variables(lines: &[&str], settings: &mut ModelineSettings) {
    const LOCAL_VARIABLES: &str = "Local Variables:";

    let Some((start_idx, prefix, suffix)) = lines.iter().enumerate().find_map(|(i, line)| {
        let prefix_len = line.find(LOCAL_VARIABLES)?;
        let suffix_start = prefix_len + LOCAL_VARIABLES.len();
        Some((i, line.get(..prefix_len)?, line.get(suffix_start..)?))
    }) else {
        return;
    };

    let mut continuation = String::new();

    let Some(lines_after) = lines.get(start_idx + 1..) else {
        return;
    };
    for line in lines_after {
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

pub(super) fn parse_emacs_key_value(part: &str, settings: &mut ModelineSettings, bare: bool) {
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
