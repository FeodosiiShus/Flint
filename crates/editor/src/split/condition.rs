use gpui::{App, Context, Entity, Pixels, Window};
use multi_buffer::MultiBuffer;
use settings::{DiffViewStyle, Settings as _};

use super::{SplittableEditor, ToggleSplitDiff};
use crate::EditorSettings;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SplitCondition {
    Always,
    WithChanges,
}

impl SplittableEditor {
    pub fn without_workspace(
        style: DiffViewStyle,
        rhs_multibuffer: Entity<MultiBuffer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = Self::create(
            style,
            rhs_multibuffer,
            None,
            None,
            SplitCondition::WithChanges,
            window,
            cx,
        );
        this.rhs_editor.update(cx, |editor, _| {
            editor.set_delegate_open_excerpts(true);
        });
        this
    }

    pub(super) fn can_split(&self, cx: &App) -> bool {
        match self.split_condition {
            SplitCondition::Always => true,
            SplitCondition::WithChanges => self
                .rhs_multibuffer
                .read(cx)
                .snapshot(cx)
                .diff_hunks()
                .next()
                .is_some(),
        }
    }

    pub fn update_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let should_split = match self.diff_view_style {
            DiffViewStyle::Unified => false,
            DiffViewStyle::Split => !self.too_narrow_for_split && self.can_split(cx),
        };
        if should_split == self.is_split() {
            return;
        }
        if should_split {
            self.split(window, cx);
        } else {
            self.unsplit(window, cx);
        }
    }

    pub fn toggle_split(
        &mut self,
        _: &ToggleSplitDiff,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.diff_view_style = match self.diff_view_style {
            DiffViewStyle::Unified => DiffViewStyle::Split,
            DiffViewStyle::Split => DiffViewStyle::Unified,
        };
        self.update_split(window, cx);
    }

    pub(super) fn width_changed(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.last_width = Some(width);

        let min_ems = EditorSettings::get_global(cx).minimum_split_diff_width;

        let style = self.rhs_editor.read(cx).create_style(cx);
        let font_id = window.text_system().resolve_font(&style.text.font());
        let font_size = style.text.font_size.to_pixels(window.rem_size());
        let em_advance = window
            .text_system()
            .em_advance(font_id, font_size)
            .unwrap_or(font_size);
        let min_width = em_advance * min_ems;

        self.too_narrow_for_split = min_ems > 0.0 && width < min_width;
        match self.diff_view_style {
            DiffViewStyle::Unified => {}
            DiffViewStyle::Split => self.update_split(window, cx),
        }
    }
}
