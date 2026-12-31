use std::{ops::Range, sync::Arc};

use gpui::HighlightStyle;
use theme::SyntaxTheme;

use fuzzy_nucleo::StringMatch;
use text::Rope;

use crate::Language;

use super::OutlineSearchEntry;

pub fn highlight_ranges_from_text(
    text: &str,
    language: &Arc<Language>,
    syntax_theme: &SyntaxTheme,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let rope = Rope::from(text);
    let runs = language.highlight_text(&rope, 0..text.len());
    syntax_theme.resolve_runs(&runs).collect()
}

/// Interleaves synthetic [`OutlineSearchEntry::Ancestor`] rows before each match so callers
/// can render the parent chain as tree context above the match.
///
/// `matches` must be sorted ascending by `candidate_id` (which is what
/// [`Outline::search`] produces), this is so that we preserve the tree
/// structure of the outline. `depth_at` returns the tree depth for the item at
/// a given candidate index. Ancestors that already appear earlier in the output
/// either as their own match or as an ancestor of an earlier match, are not
/// duplicated.
pub(super) fn expand_tree(
    depth_at: impl Fn(usize) -> Option<usize>,
    matches: Vec<StringMatch>,
) -> Vec<OutlineSearchEntry> {
    debug_assert!(matches.is_sorted_by_key(|m| m.candidate_id));
    let mut out = Vec::with_capacity(matches.len());
    let mut prev_item_ix = 0;
    for string_match in matches {
        let insertion_ix = out.len();
        let mut cur_depth = depth_at(string_match.candidate_id).unwrap_or(0);
        for ix in (prev_item_ix..string_match.candidate_id).rev() {
            if cur_depth == 0 {
                break;
            }
            if depth_at(ix) == Some(cur_depth - 1) {
                out.insert(
                    insertion_ix,
                    OutlineSearchEntry::Ancestor { candidate_id: ix },
                );
                cur_depth -= 1;
            }
        }
        prev_item_ix = string_match.candidate_id.saturating_add(1);
        out.push(OutlineSearchEntry::Match(string_match));
    }
    out
}
