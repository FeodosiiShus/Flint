//! The size the rows ask of the popup.

use super::*;

impl BranchesDelegate {
    /// IntelliJ's `visibleRowCount`: the top-level rows plus the children of Recent (or of Local
    /// without recent branches) plus one.
    pub fn visible_row_count(&self) -> usize {
        let top_level = self
            .rows
            .iter()
            .filter(|row| matches!(row.tree_depth(), None | Some(0)))
            .count();
        let defaults = self.favorite_defaults();
        let favorites = self.state.resolve_favorites(&defaults);
        let expanded = HashSet::default();
        let input = TreeInput {
            local: &self.data.local,
            remote: &self.data.remote,
            tags: &self.data.tags,
            recent: &self.data.recent,
            current_branch: self.data.current_branch.as_deref(),
            head_tag: self.head_tag(),
            favorites: &favorites,
            options: self.state.toggles.tree_options(),
            expanded: &expanded,
            expand_all: false,
            query: "",
        };
        let section = if self.state.toggles.show_recent {
            SectionKind::Recent
        } else {
            SectionKind::Local
        };
        top_level + tree::section_child_count(&input, section) + 1
    }

    /// The width of the widest row, which IntelliJ's `pack` gives the popup.
    pub fn preferred_row_width(&self, window: &mut Window, cx: &App) -> Pixels {
        // Measured outside a draw, where the window's text style is GPUI's default font: the
        // rows are drawn in the UI font, so measure with it.
        let mut text_style = window.text_style();
        let ui_font = theme::theme_settings(cx).ui_font(cx).clone();
        text_style.font_family = ui_font.family;
        text_style.font_features = ui_font.features;
        text_style.font_fallbacks = ui_font.fallbacks;
        text_style.font_weight = ui_font.weight;
        let default_size = TextSize::Default.pixels(cx);
        let small_size = TextSize::Small.pixels(cx);
        let measure = |text: &str, small: bool, window: &mut Window| -> Pixels {
            let font_size = if small { small_size } else { default_size };
            text_width(text, font_size, &text_style, window)
        };
        let metrics = ui::PopupRowMetrics::for_style(ui::PopupRowStyle::Picker);
        let chrome = (metrics.pill_inset_x + metrics.content_padding_x) * 2.;
        let start_gap = DynamicSpacing::Base06.px(cx);
        let slot = px(ICON_SLOT_PX);
        let slot_gap = px(HEADER_ICON_GAP_PX);
        let arrow = px(ARROW_BOX_SIDE_PX);
        let counter_icon = px(COUNTER_ICON_SIDE_PX);
        let end_gap = px(4.);
        let tree_prefix = |depth: usize| {
            px(INDENT_STEP_PX * depth.saturating_sub(1) as f32) + slot + slot_gap + slot
        };
        let mut widest = px(0.);
        for row in &self.rows {
            let content = match row {
                PopupRow::Separator => px(0.),
                PopupRow::Action { action, .. } => {
                    let shortcut = action
                        .shortcut_action()
                        .and_then(|shortcut_action| {
                            KeyBinding::for_action_in(
                                shortcut_action.as_ref(),
                                &self.focus_handle,
                                cx,
                            )
                            .keyboard_shortcut_text(window, cx)
                        })
                        .map(|text| px(4.) + measure(&text, false, window) + end_gap)
                        .unwrap_or(px(0.));
                    slot + start_gap + measure(&action.label, false, window) + shortcut
                }
                PopupRow::Repository(repository_row) => {
                    let branch = repository_row
                        .choice
                        .branch
                        .as_deref()
                        .map(|branch| {
                            px(SECONDARY_TEXT_MARGIN_LEFT_PX) + measure(branch, false, window)
                        })
                        .unwrap_or(px(0.));
                    slot + start_gap
                        + measure(&repository_row.choice.name, false, window)
                        + branch
                        + arrow
                        + end_gap
                }
                PopupRow::Section(section) => {
                    let title = section.kind.title(self.section_repository_name.as_deref());
                    slot + start_gap + measure(&title, false, window)
                }
                PopupRow::Folder(folder) => {
                    tree_prefix(folder.depth) + start_gap + measure(&folder.label, false, window)
                }
                PopupRow::Ref(entry) => {
                    let ref_row = &entry.row;
                    let counter = |count: u32, margins: f32, window: &mut Window| {
                        if count == 0 {
                            return px(0.);
                        }
                        px(margins + COUNTER_ICON_TEXT_GAP_PX)
                            + counter_icon
                            + measure(&commit_count_label(count), true, window)
                    };
                    let incoming = counter(
                        ref_row.incoming,
                        INCOMING_MARGIN_LEFT_PX + INCOMING_MARGIN_RIGHT_PX,
                        window,
                    );
                    let outgoing = counter(
                        ref_row.outgoing,
                        OUTGOING_MARGIN_LEFT_PX + OUTGOING_MARGIN_RIGHT_PX,
                        window,
                    );
                    let tracked = ref_row
                        .tracked
                        .as_deref()
                        .map(|tracked| {
                            px(SECONDARY_TEXT_MARGIN_LEFT_PX) + measure(tracked, false, window)
                        })
                        .unwrap_or(px(0.));
                    tree_prefix(ref_row.depth)
                        + start_gap
                        + measure(&ref_row.label, false, window)
                        + incoming
                        + outgoing
                        + tracked
                        + arrow
                        + end_gap
                }
            };
            widest = widest.max(content + chrome);
        }
        widest
    }
}
