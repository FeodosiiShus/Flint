//! What a row of the tree says about its entry.

use super::{DragTarget, EntryDetails, ProjectPanel, ValidationState};
use editor::{Editor, EditorElement, EditorStyle};
use git::status::GitSummary;
use gpui::{
    App, Div, Entity, Hsla, Role, Stateful, StatefulInteractiveElement as _, TextStyle, Window, px,
};
use project::{ProjectEntryId, WorktreeId};
use settings::Settings as _;
use theme_settings::ThemeSettings;
use ui::{Color, prelude::*};

/// Tells assistive technology what the row stands for.
pub(super) fn describe(
    row: Stateful<Div>,
    details: &EntryDetails,
    is_selected: bool,
    window: &Window,
) -> Stateful<Div> {
    row.role(Role::TreeItem)
        .when(window.is_a11y_active(), |row| {
            row.aria_label(details.filename.clone())
        })
        .aria_selected(is_selected)
        .aria_level(details.depth + 1)
        .when(details.kind.is_dir(), |row| {
            row.aria_expanded(details.is_expanded)
        })
}

pub(super) fn git_status_indicator(
    git_status: GitSummary,
    cx: &App,
) -> Option<(&'static str, Color)> {
    if git_status.conflict > 0 {
        return Some(("!", ui::waiting_color(cx)));
    }
    if git_status.untracked > 0 {
        return Some(("U", Color::Created));
    }
    if git_status.worktree.deleted > 0 {
        return Some(("D", Color::Deleted));
    }
    if git_status.worktree.modified > 0 {
        return Some(("M", Color::Modified));
    }
    if git_status.index.deleted > 0 {
        return Some(("D", Color::Deleted));
    }
    if git_status.index.modified > 0 {
        return Some(("M", Color::Modified));
    }
    if git_status.index.added > 0 {
        return Some(("A", Color::Created));
    }
    None
}

pub(super) struct ValidationColors {
    pub ring: Hsla,
    pub border: Hsla,
    pub text: Color,
}

pub(super) fn validation_colors<'a>(
    state: &'a ValidationState,
    cx: &App,
) -> Option<(ValidationColors, &'a str)> {
    match state {
        ValidationState::Error(message) => Some((
            ValidationColors {
                ring: ui::danger_color(cx),
                border: ui::danger_color(cx).opacity(0.8),
                text: Color::Custom(ui::danger_color(cx)),
            },
            message.as_str(),
        )),
        ValidationState::Warning(message) => Some((
            ValidationColors {
                ring: ui::amber(),
                border: ui::amber().opacity(0.4),
                text: ui::waiting_color(cx),
            },
            message.as_str(),
        )),
        ValidationState::None => None,
    }
}

pub(super) fn filename_editor(editor: &Entity<Editor>, cx: &App) -> EditorElement {
    let ui_font = &ThemeSettings::get_global(cx).ui_font;
    EditorElement::new(
        editor,
        EditorStyle {
            background: gpui::transparent_black(),
            local_player: cx.theme().players().local(),
            text: TextStyle {
                color: ui::strong_text(cx),
                font_family: ui_font.family.clone(),
                font_features: ui_font.features.clone(),
                font_fallbacks: ui_font.fallbacks.clone(),
                font_weight: ui_font.weight,
                font_style: ui_font.style,
                font_size: TextSize::Default.pixels(cx).into(),
                line_height: px(20.).into(),
                ..Default::default()
            },
            ..Default::default()
        },
    )
}

pub(super) fn name_color(color: Color, selected: bool, cx: &App) -> Color {
    if selected && color == Color::Default {
        Color::Custom(ui::strong_text(cx))
    } else {
        color
    }
}

pub(super) fn accent_soft(cx: &App) -> Hsla {
    cx.theme().colors().text_accent.opacity(0.14)
}

impl ProjectPanel {
    /// Whether what is dragged would land in the root, so the space under the tree shows it.
    pub(super) fn drops_on_blank_area(&self) -> bool {
        self.drag_target_entry
            .as_ref()
            .is_some_and(|target| match target {
                DragTarget::Background => true,
                DragTarget::Entry {
                    highlight_entry_id, ..
                } => self.state.last_worktree_root_id == Some(*highlight_entry_id),
            })
    }

    pub(super) fn row_block_neighbours(
        &self,
        entry_id: ProjectEntryId,
        worktree_id: WorktreeId,
        is_marked: bool,
        is_drag_target: bool,
        show_editor: bool,
        is_sticky: bool,
        cx: &App,
    ) -> (bool, bool) {
        if show_editor || is_sticky {
            return (false, false);
        }
        if is_drag_target {
            self.drag_highlighted_neighbours(entry_id, worktree_id, cx)
        } else if is_marked {
            self.marked_neighbours(entry_id, worktree_id)
        } else {
            (false, false)
        }
    }

    fn drag_highlighted_neighbours(
        &self,
        entry_id: ProjectEntryId,
        worktree_id: WorktreeId,
        cx: &App,
    ) -> (bool, bool) {
        let Some((worktree_ix, entry_ix, _)) = self.index_for_entry(entry_id, worktree_id) else {
            return (false, false);
        };
        let Some(visible) = self.state.visible_entries.get(worktree_ix) else {
            return (false, false);
        };
        let highlight_entry_id = match self.drag_target_entry.as_ref() {
            Some(DragTarget::Entry {
                highlight_entry_id, ..
            }) => *highlight_entry_id,
            Some(DragTarget::Background) => {
                let Some(root_id) = self.state.last_worktree_root_id else {
                    return (false, false);
                };
                root_id
            }
            None => return (false, false),
        };
        let Some(worktree) = self.project.read(cx).worktree_for_id(worktree_id, cx) else {
            return (false, false);
        };
        let worktree = worktree.read(cx);
        let Some(highlight_entry) = worktree.entry_for_id(highlight_entry_id) else {
            return (false, false);
        };
        let highlight_path = &highlight_entry.path;
        let is_highlighted_at = |ix: Option<usize>| {
            ix.and_then(|ix| visible.entries.get(ix))
                .is_some_and(|entry| {
                    entry.id == highlight_entry_id || entry.path.starts_with(highlight_path)
                })
        };
        (
            is_highlighted_at(entry_ix.checked_sub(1)),
            is_highlighted_at(entry_ix.checked_add(1)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{name_color, validation_colors};
    use crate::{ProjectPanel, ValidationState, project_panel_tests::*};
    use gpui::{TestAppContext, VisualTestContext};
    use project::{FakeFs, Project};
    use serde_json::json;
    use ui::Color;
    use workspace::MultiWorkspace;

    #[gpui::test]
    async fn selected_plain_names_use_the_strong_text_color(cx: &mut TestAppContext) {
        init_test(cx);
        cx.update(|cx| {
            assert_eq!(
                name_color(Color::Default, true, cx),
                Color::Custom(ui::strong_text(cx))
            );
            assert_eq!(name_color(Color::Modified, true, cx), Color::Modified);
            assert_eq!(name_color(Color::Default, false, cx), Color::Default);
        });
    }

    #[gpui::test]
    async fn validation_colors_follow_the_severity(cx: &mut TestAppContext) {
        init_test(cx);
        cx.update(|cx| {
            let state = ValidationState::Error("taken".into());
            let (error, message) = validation_colors(&state, cx).unwrap();
            assert_eq!(message, "taken");
            assert_eq!(error.ring, ui::danger_color(cx));
            assert_eq!(error.text, Color::Custom(ui::danger_color(cx)));

            let state = ValidationState::Warning("spaces".into());
            let (warning, message) = validation_colors(&state, cx).unwrap();
            assert_eq!(message, "spaces");
            assert_eq!(warning.ring, ui::amber());
            assert_eq!(warning.text, ui::waiting_color(cx));
        });
    }

    #[gpui::test]
    async fn test_screen_readers_can_read_the_rows(cx: &mut gpui::TestAppContext) {
        init_test_with_editor(cx);

        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            "/project_root",
            json!({ "folder": { "inside.rs": "" }, "closed": { "hidden.rs": "" }, "notes.txt": "" }),
        )
        .await;
        let project = Project::test(fs.clone(), ["/project_root".as_ref()], cx).await;
        let window =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
        let workspace = window
            .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
            .unwrap();
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        let panel = workspace.update_in(cx, |workspace, window, cx| {
            let panel = ProjectPanel::new(workspace, window, cx);
            workspace.add_panel(panel.clone(), window, cx);
            workspace.open_panel::<ProjectPanel>(window, cx);
            panel
        });
        cx.run_until_parked();
        toggle_expand_dir(&panel, "project_root/folder", cx);
        select_path(&panel, "project_root/notes.txt", cx);
        cx.run_until_parked();

        let rows = cx.update(|window, cx| {
            window
                .read_accessibility_tree(cx)
                .iter()
                .filter(|node| node.role() == gpui::Role::TreeItem)
                .map(|node| {
                    (
                        node.label().unwrap_or_default().to_string(),
                        node.is_expanded(),
                        node.is_selected() == Some(true),
                    )
                })
                .collect::<Vec<_>>()
        });
        for row in [
            ("closed", Some(false), false),
            ("folder", Some(true), false),
            ("inside.rs", None, false),
            ("notes.txt", None, true),
        ] {
            let (name, is_expanded, is_selected) = row;
            assert!(
                rows.contains(&(name.to_string(), is_expanded, is_selected)),
                "{row:?} is not in {rows:?}"
            );
        }
    }
}
