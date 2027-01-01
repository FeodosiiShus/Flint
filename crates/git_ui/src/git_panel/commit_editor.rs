use super::GitPanel;
use editor::Editor;
use gpui::{App, Context, Entity, Focusable, Pixels, Window, px};
use project::Project;
use settings::{Settings, update_settings_file};
use theme_settings::ThemeSettings;
use ui::ContextMenu;
use zed_actions::{DecreaseBufferFontSize, IncreaseBufferFontSize, ResetBufferFontSize};

pub(crate) fn configure_commit_message_editor(
    editor: &mut Editor,
    project: Entity<Project>,
    cx: &mut Context<Editor>,
) {
    editor.set_collaboration_hub(Box::new(project));
    editor.set_use_autoclose(false);
    editor.set_show_gutter(false, cx);
    editor.set_use_modal_editing(true);
    editor.set_show_wrap_guides(false, cx);
    editor.set_show_indent_guides(false, cx);
    editor.set_custom_context_menu(|editor, _point, window, cx| {
        let has_selection = editor.has_non_empty_selection(&editor.display_snapshot(cx));
        let focus_handle = editor.focus_handle(cx);

        Some(ContextMenu::build(window, cx, |menu, _, _| {
            menu.context(focus_handle)
                .action_disabled_when(!has_selection, "Cut", Box::new(editor::actions::Cut))
                .action_disabled_when(!has_selection, "Copy", Box::new(editor::actions::Copy))
                .action("Paste", Box::new(editor::actions::Paste))
        }))
    });
}

/// The commit message font size: bigger, smaller, or back to the theme's size.
pub(crate) struct CommitFont;

impl CommitFont {
    pub(crate) fn increase_font_size(
        &self,
        panel: &GitPanel,
        action: &IncreaseBufferFontSize,
        _window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        self.handle_font_size_action(panel, action.persist, px(1.0), cx);
    }

    pub(crate) fn decrease_font_size(
        &self,
        panel: &GitPanel,
        action: &DecreaseBufferFontSize,
        _window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        self.handle_font_size_action(panel, action.persist, px(-1.0), cx);
    }

    fn handle_font_size_action(
        &self,
        panel: &GitPanel,
        persist: bool,
        delta: Pixels,
        cx: &mut Context<GitPanel>,
    ) {
        if persist {
            update_settings_file(panel.fs.clone(), cx, move |settings, cx| {
                let git_commit_buffer_font_size =
                    ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx) + delta;

                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "The error has to be handled"
                )]
                let _ = settings.theme.git_commit_buffer_font_size.insert(
                    f32::from(theme_settings::clamp_font_size(git_commit_buffer_font_size)).into(),
                );
            });
        } else {
            theme_settings::adjust_git_commit_buffer_font_size(cx, |size| size + delta);
        }
    }

    pub(crate) fn reset_font_size(
        &self,
        panel: &GitPanel,
        action: &ResetBufferFontSize,
        _window: &mut Window,
        cx: &mut Context<GitPanel>,
    ) {
        if action.persist {
            update_settings_file(panel.fs.clone(), cx, move |settings, _| {
                settings.theme.git_commit_buffer_font_size = None;
            });
        } else {
            theme_settings::reset_git_commit_buffer_font_size(cx);
        }
    }
}
