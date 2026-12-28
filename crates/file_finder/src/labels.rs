use gpui::{App, Window};
use open_path_prompt::file_finder_settings::FileFinderSettings;
use picker::highlighted_match_with_paths::search_match_style;
use settings::Settings;
use ui::{HighlightedLabel, prelude::*};

use crate::{
    FileFinder, FileFinderDelegate, Match, PathComponentSlice, ProjectPanelOrdMatch,
    path_match_labels, project_path_for_search_match, should_hide_root_in_entry_path,
};

pub(super) fn match_is_ignored(
    delegate: &FileFinderDelegate,
    path_match: &Match,
    cx: &App,
) -> bool {
    let project = delegate.project.read(cx);
    match path_match {
        Match::History { path, .. } => project
            .entry_for_path(&path.project, cx)
            .is_some_and(|entry| entry.is_ignored),
        Match::Search(ProjectPanelOrdMatch(path_match)) => {
            let project_path = project_path_for_search_match(&delegate.project, path_match, cx);
            project
                .entry_for_path(&project_path, cx)
                .is_some_and(|entry| entry.is_ignored)
        }
        Match::CreateNew(_) => false,
    }
}

#[cfg(test)]
pub(super) fn labels_for_match(
    delegate: &FileFinderDelegate,
    path_match: &Match,
    window: &mut Window,
    cx: &App,
) -> (HighlightedLabel, HighlightedLabel) {
    let is_ignored = match_is_ignored(delegate, path_match, cx);
    labels_for_match_with_ignored(delegate, path_match, is_ignored, window, cx)
}

pub(super) fn labels_for_match_cached(
    delegate: &FileFinderDelegate,
    ix: usize,
    path_match: &Match,
    window: &mut Window,
    cx: &App,
) -> (HighlightedLabel, HighlightedLabel) {
    let is_ignored = if delegate.match_ignored.len() == delegate.matches.len() {
        delegate
            .match_ignored
            .get(ix)
            .copied()
            .unwrap_or_else(|| match_is_ignored(delegate, path_match, cx))
    } else {
        match_is_ignored(delegate, path_match, cx)
    };
    labels_for_match_with_ignored(delegate, path_match, is_ignored, window, cx)
}

fn labels_for_match_with_ignored(
    delegate: &FileFinderDelegate,
    path_match: &Match,
    is_ignored: bool,
    window: &mut Window,
    cx: &App,
) -> (HighlightedLabel, HighlightedLabel) {
    let path_style = delegate.project.read(cx).path_style(cx);
    let (file_name, file_name_positions, mut full_path, mut full_path_positions) = match &path_match
    {
        Match::History {
            path: entry_path,
            panel_match,
        } => {
            let worktree_id = entry_path.project.worktree_id;
            let worktree = delegate
                .project
                .read(cx)
                .worktree_for_id(worktree_id, cx)
                .filter(|worktree| worktree.read(cx).is_visible());

            if let Some(panel_match) = panel_match {
                path_match_labels(&panel_match.0, path_style)
            } else if let Some(worktree) = worktree {
                let worktree_store = delegate.project.read(cx).worktree_store();
                let full_path = if should_hide_root_in_entry_path(&worktree_store, cx) {
                    entry_path.project.path.clone()
                } else {
                    worktree
                        .read(cx)
                        .root_name()
                        .join(&entry_path.project.path)
                        .into()
                };
                let mut components = full_path.components();
                let filename = components.next_back().unwrap_or("");
                let prefix = components.rest();
                (
                    filename.to_string(),
                    Vec::new(),
                    prefix.display(path_style).to_string() + path_style.primary_separator(),
                    Vec::new(),
                )
            } else {
                (
                    entry_path
                        .absolute
                        .file_name()
                        .map_or(String::new(), |f| f.to_string_lossy().into_owned()),
                    Vec::new(),
                    entry_path.absolute.parent().map_or(String::new(), |path| {
                        path.to_string_lossy().into_owned() + path_style.primary_separator()
                    }),
                    Vec::new(),
                )
            }
        }
        Match::Search(path_match) => path_match_labels(&path_match.0, path_style),
        Match::CreateNew(project_path) => (
            format!("Create File: {}", project_path.path.display(path_style)),
            vec![],
            String::from(""),
            vec![],
        ),
    };

    if file_name_positions.is_empty() {
        let user_home_path = util::paths::home_dir().to_string_lossy();
        if !user_home_path.is_empty() && full_path.starts_with(&*user_home_path) {
            full_path.replace_range(0..user_home_path.len(), "~");
            full_path_positions.retain_mut(|pos| {
                if *pos >= user_home_path.len() {
                    *pos -= user_home_path.len();
                    *pos += 1;
                    true
                } else {
                    false
                }
            })
        }
    }

    if full_path.is_ascii() {
        let file_finder_settings = FileFinderSettings::get_global(cx);
        let max_width = FileFinder::modal_max_width(file_finder_settings.modal_max_width, window);
        let (normal_em, small_em) = {
            let style = window.text_style();
            let font_id = window.text_system().resolve_font(&style.font());
            let font_size = TextSize::Default.pixels(cx);
            let normal = cx
                .text_system()
                .em_width(font_id, font_size)
                .unwrap_or(px(16.));
            let font_size = TextSize::Small.pixels(cx);
            let small = cx
                .text_system()
                .em_width(font_id, font_size)
                .unwrap_or(px(10.));
            (normal, small)
        };
        let budget = full_path_budget(&file_name, normal_em, small_em, max_width);
        // If the computed budget is zero, we certainly won't be able to achieve it,
        // so no point trying to elide the path.
        if budget > 0 && full_path.len() > budget {
            let components = PathComponentSlice::new(&full_path);
            if let Some(elided_range) = components.elision_range(budget - 1, &full_path_positions) {
                let elided_len = elided_range.end - elided_range.start;
                let placeholder = "…";
                full_path_positions.retain_mut(|mat| {
                    if *mat >= elided_range.end {
                        *mat -= elided_len;
                        *mat += placeholder.len();
                    } else if *mat >= elided_range.start {
                        return false;
                    }
                    true
                });
                full_path.replace_range(elided_range, placeholder);
            }
        }
    }

    (
        HighlightedLabel::new(file_name, file_name_positions)
            .single_line()
            .color(if is_ignored {
                Color::Ignored
            } else {
                Color::Default
            })
            .highlight_style(search_match_style(cx)),
        HighlightedLabel::new(full_path, full_path_positions)
            .single_line()
            .size(LabelSize::Small)
            .color(if is_ignored {
                Color::Ignored
            } else {
                Color::Placeholder
            })
            .highlight_style(search_match_style(cx)),
    )
}

fn full_path_budget(
    file_name: &str,
    normal_em: Pixels,
    small_em: Pixels,
    max_width: Pixels,
) -> usize {
    (((max_width / 0.8) - file_name.len() * normal_em) / small_em) as usize
}
