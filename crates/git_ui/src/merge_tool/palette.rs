pub(crate) mod highlights;

use gpui::{App, Hsla};
use theme::{ActiveTheme, Theme};

pub(crate) const RESOLVED_OUTLINE_OPACITY: f32 = 0.6;
const LINE_FILL_OPACITY: f32 = 0.13;
const WORD_FILL_OPACITY: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum ChangeKind {
    Inserted = 0,
    Deleted = 1,
    Modified = 2,
    Conflict = 3,
}

impl ChangeKind {
    pub(crate) const ALL: [ChangeKind; 4] = [
        ChangeKind::Inserted,
        ChangeKind::Deleted,
        ChangeKind::Modified,
        ChangeKind::Conflict,
    ];

    pub(crate) fn index(self) -> usize {
        self as usize
    }

    pub(crate) fn from_index(index: u8) -> ChangeKind {
        match index {
            0 => ChangeKind::Inserted,
            1 => ChangeKind::Deleted,
            2 => ChangeKind::Modified,
            _ => ChangeKind::Conflict,
        }
    }
}

pub(crate) fn editor_background(cx: &App) -> Hsla {
    cx.theme().colors().editor_background.alpha(1.0)
}

pub(crate) fn comment_color(theme: &Theme) -> Hsla {
    theme
        .syntax()
        .style_for_name("comment")
        .filter(|style| style.background_color.is_none())
        .and_then(|style| style.color)
        .unwrap_or_else(|| theme.colors().text_muted)
}

pub(crate) fn wave_color(theme: &Theme) -> Hsla {
    theme.colors().editor_line_number
}

fn base_color(theme: &Theme, kind: ChangeKind) -> Hsla {
    let colors = theme.colors();
    match kind {
        ChangeKind::Inserted => colors.version_control_added,
        ChangeKind::Deleted | ChangeKind::Conflict => colors.version_control_deleted,
        ChangeKind::Modified => colors.version_control_modified,
    }
}

pub(crate) fn word_color(theme: &Theme, kind: ChangeKind) -> Hsla {
    let colors = theme.colors();
    match kind {
        ChangeKind::Inserted => colors.version_control_word_added,
        ChangeKind::Deleted | ChangeKind::Conflict => colors.version_control_word_deleted,
        ChangeKind::Modified => colors.version_control_modified.opacity(WORD_FILL_OPACITY),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChangeColors {
    pub solid: Hsla,
    pub faded: Hsla,
    pub stripe: Hsla,
}

pub(crate) fn change_colors(cx: &App, kind: ChangeKind, ai_resolved: bool) -> ChangeColors {
    let theme = cx.theme();
    let base = base_color(theme, kind);
    let solid = if ai_resolved {
        theme.accents().color_for_index(4)
    } else {
        base
    };
    ChangeColors {
        solid,
        faded: base.opacity(LINE_FILL_OPACITY),
        stripe: if ai_resolved {
            theme
                .accents()
                .color_for_index(4)
                .opacity(WORD_FILL_OPACITY)
        } else {
            word_color(theme, kind)
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use settings::SettingsStore;
    use theme::LoadThemes;

    fn init_theme(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(LoadThemes::JustBase, cx);
        });
    }

    #[gpui::test]
    fn merge_tool_change_colors_come_from_the_theme(cx: &mut TestAppContext) {
        init_theme(cx);
        cx.update(|cx| {
            let colors = cx.theme().colors();
            let inserted = change_colors(cx, ChangeKind::Inserted, false);
            assert_eq!(inserted.solid, colors.version_control_added);
            assert_eq!(
                inserted.faded,
                colors.version_control_added.opacity(LINE_FILL_OPACITY)
            );
            assert_eq!(inserted.stripe, colors.version_control_word_added);

            let deleted = change_colors(cx, ChangeKind::Deleted, false);
            assert_eq!(deleted.solid, colors.version_control_deleted);
            assert_eq!(deleted.stripe, colors.version_control_word_deleted);

            let modified = change_colors(cx, ChangeKind::Modified, false);
            assert_eq!(modified.solid, colors.version_control_modified);
            assert_eq!(
                modified.stripe,
                colors.version_control_modified.opacity(WORD_FILL_OPACITY)
            );

            let conflict = change_colors(cx, ChangeKind::Conflict, false);
            assert_eq!(conflict.solid, colors.version_control_deleted);
            assert_eq!(
                conflict.faded,
                colors.version_control_deleted.opacity(LINE_FILL_OPACITY)
            );
            assert_eq!(conflict.stripe, colors.version_control_word_deleted);
        });
    }

    #[gpui::test]
    fn merge_tool_ai_resolved_changes_use_an_accent_while_keeping_the_line_fill(
        cx: &mut TestAppContext,
    ) {
        init_theme(cx);
        cx.update(|cx| {
            let plain = change_colors(cx, ChangeKind::Inserted, false);
            let ai_resolved = change_colors(cx, ChangeKind::Inserted, true);
            assert_eq!(ai_resolved.solid, cx.theme().accents().color_for_index(4));
            assert_eq!(ai_resolved.faded, plain.faded);
            assert_eq!(
                ai_resolved.stripe,
                cx.theme()
                    .accents()
                    .color_for_index(4)
                    .opacity(WORD_FILL_OPACITY)
            );
        });
    }

    #[test]
    fn merge_tool_change_kind_index_round_trips() {
        for kind in ChangeKind::ALL {
            assert_eq!(ChangeKind::from_index(kind.index() as u8), kind);
        }
    }
}
