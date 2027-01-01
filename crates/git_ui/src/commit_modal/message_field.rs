use crate::git_panel::GitPanel;
use crate::git_panel::commit_editor::configure_commit_message_editor;
use editor::{Editor, EditorEvent, EditorMode, MultiBuffer, MultiBufferOffset};
use gpui::*;
use settings::{Settings, SettingsStore};
use theme_settings::{GitCommitBufferFontSize, ThemeSettings};
use ui_input::{FieldTextStyle, InputField};

use super::COMMIT_MESSAGE_LINES;

/// The commit message field and the editor behind it, with the subscriptions
/// that keep it in step with the panel's buffer and the text style. The editor
/// and field are replaced together when the panel's buffer changes.
pub(super) struct MessageField {
    field: Entity<InputField>,
    editor: Entity<Editor>,
    editor_subscription: Subscription,
}

impl MessageField {
    pub(super) fn new(
        git_panel: &Entity<GitPanel>,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<super::CommitModal>,
    ) -> Self {
        let (editor, field) = build(git_panel, placeholder, window, cx);
        let editor_subscription = subscribe(&editor, cx);
        Self {
            field,
            editor,
            editor_subscription,
        }
    }

    /// The subscription that refreshes the text style when the settings change.
    pub(super) fn text_style_subscription(cx: &mut Context<super::CommitModal>) -> Subscription {
        Subscription::join(
            cx.observe_global::<SettingsStore>(|this, cx| {
                this.message_field.refresh_text_style(cx);
            }),
            cx.observe_global::<GitCommitBufferFontSize>(|this, cx| {
                this.message_field.refresh_text_style(cx);
            }),
        )
    }

    pub(super) fn entity(&self) -> Entity<InputField> {
        self.field.clone()
    }

    pub(super) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }

    pub(super) fn set_disabled(&self, disabled: bool, cx: &mut App) {
        self.field
            .update(cx, |field, cx| field.set_disabled(disabled, cx));
    }

    pub(super) fn text(&self, cx: &App) -> String {
        self.field.read(cx).text(cx)
    }

    pub(super) fn line_range(&self, cx: &App) -> Option<(usize, usize)> {
        self.field.read(cx).line_range()
    }

    pub(super) fn set_lines(&self, lines: std::ops::RangeInclusive<usize>, cx: &mut App) {
        self.field
            .update(cx, |field, cx| field.set_lines(lines, cx));
    }

    pub(super) fn refresh_text_style(&self, cx: &mut App) {
        let style = text_style(cx);
        self.field
            .update(cx, |field, cx| field.set_text_style(style, cx));
    }

    pub(super) fn set_placeholder(&self, placeholder: &str, window: &mut Window, cx: &mut App) {
        self.editor.update(cx, |editor, cx| {
            editor.set_placeholder_text(placeholder, window, cx);
        });
    }

    /// Whether the editor shows the panel buffer.
    pub(super) fn shows_buffer(&self, buffer: &Entity<language::Buffer>, cx: &App) -> bool {
        self.editor.read(cx).buffer().read(cx).as_singleton() == Some(buffer.clone())
    }

    /// Replaces editor and field with ones for the panel's current buffer,
    /// keeping the typed text and caret where the new buffer holds them.
    pub(super) fn follow_panel_buffer(
        &mut self,
        git_panel: &Entity<GitPanel>,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<super::CommitModal>,
    ) {
        let (old_text, selections) = self.editor.update(cx, |editor, cx| {
            let snapshot = editor.display_snapshot(cx);
            let selections = editor
                .selections
                .all::<MultiBufferOffset>(&snapshot)
                .into_iter()
                .map(|selection| selection.range())
                .collect::<Vec<_>>();
            (editor.text(cx), selections)
        });
        let (editor, field) = build(git_panel, placeholder, window, cx);
        self.editor_subscription = subscribe(&editor, cx);
        self.editor = editor;
        self.field = field;
        self.editor.update(cx, |editor, cx| {
            let text = editor.text(cx);
            if text == old_text || !old_text.is_empty() && text.starts_with(&old_text) {
                editor.change_selections(Default::default(), window, cx, |editor_selections| {
                    editor_selections.select_ranges(selections)
                });
            } else {
                editor.move_to_end(&Default::default(), window, cx);
            }
        });
    }
}

fn build(
    git_panel: &Entity<GitPanel>,
    placeholder: &str,
    window: &mut Window,
    cx: &mut Context<super::CommitModal>,
) -> (Entity<Editor>, Entity<InputField>) {
    let panel_buffer = git_panel.read(cx).commit_message.buffer().clone();
    let panel_editor = git_panel.read(cx).commit_message.editor().clone();
    let project = git_panel.read(cx).project.clone();
    let style = text_style(cx);
    let editor = cx.new(|cx| {
        let buffer = cx.new(|cx| MultiBuffer::singleton(panel_buffer, cx));
        let mut editor = Editor::new(
            EditorMode::AutoHeight {
                min_lines: 1,
                max_lines: Some(COMMIT_MESSAGE_LINES),
            },
            buffer,
            None,
            window,
            cx,
        );
        configure_commit_message_editor(&mut editor, project, cx);
        editor.set_soft_wrap();
        editor.sync_selections(panel_editor, cx).detach();
        editor
    });
    let erased = editor.update(cx, |editor, cx| editor.erased(cx));
    let field = cx.new(|cx| {
        InputField::with_editor(erased, placeholder, window, cx)
            .lines(COMMIT_MESSAGE_LINES..=COMMIT_MESSAGE_LINES)
            .text_style(style)
    });
    (editor, field)
}

fn subscribe(editor: &Entity<Editor>, cx: &mut Context<super::CommitModal>) -> Subscription {
    cx.subscribe(editor, |_, _, event: &EditorEvent, cx| {
        if matches!(event, EditorEvent::BufferEdited) {
            cx.notify();
        }
    })
}

fn text_style(cx: &App) -> FieldTextStyle {
    FieldTextStyle {
        code_font: false,
        font_size: Some(ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx)),
        syntax: true,
    }
}
