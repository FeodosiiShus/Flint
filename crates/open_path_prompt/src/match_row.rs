use std::path::Path;

use file_icons::FileIcons;
use gpui::{AnyElement, App, Context, HighlightStyle, StyledText, Window};
use picker::Picker;
use picker::highlighted_match_with_paths::search_match_style;
use settings::Settings;
use ui::{HighlightedLabel, LabelLike, ListItem, ListItemSpacing, PopupRowStyle, prelude::*};

use super::file_finder_settings::FileFinderSettings;
use super::{CandidateInfo, DirectoryState, OpenPathDelegate, UserInput};

impl OpenPathDelegate {
    pub(super) fn render_path_row(
        &self,
        index: usize,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<ListItem> {
        let candidate = self.get_entry(index)?;
        let match_positions = self.match_positions(index, &candidate);
        let is_current_dir_candidate = candidate.path.string == self.current_dir();
        let start_slot = path_start_slot(path_row_icon(&candidate, is_current_dir_candidate, cx));
        match &self.directory_state {
            DirectoryState::List { parent_path, .. } => self.render_list_item(
                index,
                candidate,
                parent_path,
                match_positions,
                is_current_dir_candidate,
                start_slot,
                selected,
                cx,
            ),
            DirectoryState::Create {
                parent_path,
                user_input,
                ..
            } => self.render_create_item(
                index,
                candidate,
                parent_path,
                user_input.as_ref(),
                match_positions,
                start_slot,
                selected,
                window,
                cx,
            ),
            DirectoryState::None { .. } => None,
        }
    }

    fn match_positions(&self, index: usize, candidate: &CandidateInfo) -> Vec<usize> {
        let string_match = match &self.directory_state {
            DirectoryState::List { .. } => self.string_matches.get(index),
            DirectoryState::Create { user_input, .. } => {
                if let Some(user_input) = user_input
                    && (!user_input.exists || !user_input.is_dir)
                {
                    if index == 0 {
                        None
                    } else {
                        self.string_matches.get(index - 1)
                    }
                } else {
                    self.string_matches.get(index)
                }
            }
            DirectoryState::None { .. } => None,
        };
        string_match
            .filter(|string_match| {
                string_match.candidate_id == candidate.path.id
                    && string_match.string == candidate.path.string
            })
            .map(|string_match| string_match.positions.clone())
            .unwrap_or_default()
    }

    fn render_list_item(
        &self,
        index: usize,
        candidate: CandidateInfo,
        parent_path: &str,
        mut match_positions: Vec<usize>,
        is_current_dir_candidate: bool,
        start_slot: AnyElement,
        selected: bool,
        cx: &App,
    ) -> Option<ListItem> {
        let (label, indices) = if is_current_dir_candidate {
            ("open this directory".to_string(), Vec::new())
        } else if parent_path == self.prompt_root.as_str() {
            for position in &mut match_positions {
                *position += self.prompt_root.len();
            }
            (
                format!("{}{}", self.prompt_root, candidate.path.string),
                match_positions,
            )
        } else {
            (candidate.path.string, match_positions)
        };
        Some(
            ListItem::new(index)
                .popup_row_style(PopupRowStyle::Picker)
                .spacing(ListItemSpacing::Dense)
                .start_slot(start_slot)
                .inset(true)
                .toggle_state(selected)
                .child(
                    HighlightedLabel::new(label, indices)
                        .color(if selected {
                            Color::Custom(ui::strong_text(cx))
                        } else {
                            Color::Default
                        })
                        .highlight_style(search_match_style(cx)),
                ),
        )
    }

    fn render_create_item(
        &self,
        index: usize,
        candidate: CandidateInfo,
        parent_path: &str,
        user_input: Option<&UserInput>,
        mut match_positions: Vec<usize>,
        start_slot: AnyElement,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Option<ListItem> {
        let (label, delta) = if parent_path == self.prompt_root.as_str() {
            for position in &mut match_positions {
                *position += self.prompt_root.len();
            }
            (
                format!("{}{}", self.prompt_root, candidate.path.string),
                self.prompt_root.len(),
            )
        } else {
            (candidate.path.string.clone(), 0)
        };
        let content = create_label(
            &candidate,
            user_input,
            label,
            delta,
            match_positions,
            selected,
            window,
            cx,
        );
        Some(
            ListItem::new(index)
                .popup_row_style(PopupRowStyle::Picker)
                .spacing(ListItemSpacing::Dense)
                .start_slot(start_slot)
                .inset(true)
                .toggle_state(selected)
                .child(LabelLike::new().child(content)),
        )
    }
}

fn path_row_icon(
    candidate: &CandidateInfo,
    is_current_dir_candidate: bool,
    cx: &App,
) -> Option<Icon> {
    let settings = FileFinderSettings::get_global(cx);
    if !settings.file_icons {
        return None;
    }
    let path = Path::new(&candidate.path.string);
    if candidate.is_dir {
        if is_current_dir_candidate {
            return Some(Icon::new(IconName::ReplyArrowRight).color(Color::Muted));
        }
        let icon = FileIcons::get_folder_icon(false, path, cx)?;
        return Some(Icon::from_path(icon).color(Color::Muted));
    }
    let icon = FileIcons::get_icon(path, cx)?;
    Some(Icon::from_path(icon).color(Color::Muted))
}

fn path_start_slot(icon: Option<Icon>) -> AnyElement {
    match icon {
        Some(icon) => icon.into_any_element(),
        None => div().flex_none().size(px(16.)).into_any_element(),
    }
}

fn create_label(
    candidate: &CandidateInfo,
    user_input: Option<&UserInput>,
    label: String,
    delta: usize,
    match_positions: Vec<usize>,
    selected: bool,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let Some(user_input) = user_input.filter(|input| input.file.string == candidate.path.string)
    else {
        return HighlightedLabel::new(label, match_positions)
            .color(if selected {
                Color::Custom(ui::strong_text(cx))
            } else {
                Color::Default
            })
            .highlight_style(search_match_style(cx))
            .into_any_element();
    };
    if user_input.exists && user_input.is_dir {
        return styled_label(label, delta, Color::Conflict, window, cx);
    }
    let color = if user_input.exists {
        Color::Conflict
    } else {
        Color::Created
    };
    let suffix = if user_input.exists {
        "(replace)"
    } else {
        "(create)"
    };
    h_flex()
        .min_w_0()
        .gap(px(6.))
        .child(styled_label(label, delta, color, window, cx))
        .child(
            Label::new(suffix)
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
        .into_any_element()
}

fn styled_label(
    label: String,
    delta: usize,
    color: Color,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let label_len = label.len();
    StyledText::new(label)
        .with_default_highlights(
            &window.text_style(),
            vec![(delta..label_len, HighlightStyle::color(color.color(cx)))],
        )
        .into_any_element()
}
