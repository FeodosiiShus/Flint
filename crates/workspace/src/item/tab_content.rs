use ui::{Color, LabelSize};

#[derive(Clone, Copy, Default, Debug)]
pub struct TabContentParams {
    pub detail: Option<usize>,
    pub selected: bool,
    pub preview: bool,
    /// Tab content should be deemphasized when active pane does not have focus.
    pub deemphasized: bool,
    /// Maximum character length for the title. None = use the item's own default (typically MAX_TAB_TITLE_LEN).
    pub max_title_len: Option<usize>,
    pub truncate_title_middle: bool,
    pub label_color: Option<Color>,
    pub label_size: Option<LabelSize>,
}

impl TabContentParams {
    /// Returns the text color to be used for the tab content.
    pub fn text_color(&self) -> Color {
        if let Some(label_color) = self.label_color {
            return label_color;
        }
        if self.deemphasized {
            if self.selected {
                Color::Muted
            } else {
                Color::Hidden
            }
        } else if self.selected {
            Color::Default
        } else {
            Color::Muted
        }
    }
}
