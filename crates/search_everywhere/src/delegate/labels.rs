use fuzzy_nucleo::PathMatch;
use gpui::{App, Hsla};
use ui::prelude::*;
use util::paths::PathStyle;

const DARK_LINK_LIGHTENING: f32 = 0.25;

pub(super) fn link_color(cx: &App) -> Hsla {
    let accent = cx.theme().colors().text_accent;
    if cx.theme().appearance().is_light() {
        accent
    } else {
        accent.blend(gpui::white().opacity(DARK_LINK_LIGHTENING))
    }
}

pub(super) fn path_match_positions(
    path_match: &PathMatch,
    file_name: &str,
    directory: &str,
    path_style: PathStyle,
) -> (Vec<usize>, Vec<usize>) {
    if path_match.positions.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let full_path = path_match.path_prefix.join(&path_match.path);
    let full_display = full_path.display(path_style).into_owned();
    let Some(file_name_start) = full_display.len().checked_sub(file_name.len()) else {
        return (Vec::new(), Vec::new());
    };
    let separator = path_style.primary_separator();
    let Some(directory_full) = full_display
        .get(..file_name_start)
        .and_then(|prefix| prefix.strip_suffix(separator))
    else {
        return (Vec::new(), Vec::new());
    };
    let Some(shift) = directory_full
        .len()
        .checked_sub(directory.len())
        .filter(|_| directory_full.ends_with(directory))
    else {
        return (Vec::new(), Vec::new());
    };
    let mut file_positions = Vec::new();
    let mut directory_positions = Vec::new();
    for &position in &path_match.positions {
        if position >= file_name_start {
            let relative = position - file_name_start;
            if relative < file_name.len() && file_name.is_char_boundary(relative) {
                file_positions.push(relative);
            }
        } else if position >= shift && position < directory_full.len() {
            let relative = position - shift;
            if directory.is_char_boundary(relative) {
                directory_positions.push(relative);
            }
        }
    }
    (file_positions, directory_positions)
}

#[cfg(test)]
mod tests {
    use fuzzy_nucleo::PathMatch;
    use util::{paths::PathStyle, rel_path::rel_path};

    use super::path_match_positions;

    #[test]
    fn path_positions_split_the_name_and_the_shown_directory() {
        let path_match = PathMatch {
            score: 0.,
            positions: vec![0, 2, 5, 6, 9, 10],
            worktree_id: 0,
            path: rel_path("src/app.ts").into(),
            path_prefix: rel_path("root").into(),
            is_dir: false,
            distance_to_relative_ancestor: 0,
        };

        assert_eq!(
            path_match_positions(&path_match, "app.ts", "src", PathStyle::Unix),
            (vec![0, 1], vec![0, 1])
        );
    }

    #[test]
    fn path_positions_drop_matches_outside_the_shown_labels() {
        let path_match = PathMatch {
            score: 0.,
            positions: vec![0, 4, 5],
            worktree_id: 0,
            path: rel_path("app.ts").into(),
            path_prefix: rel_path("root").into(),
            is_dir: false,
            distance_to_relative_ancestor: 0,
        };

        assert_eq!(
            path_match_positions(&path_match, "app.ts", "", PathStyle::Unix),
            (vec![0], vec![])
        );
    }
}
