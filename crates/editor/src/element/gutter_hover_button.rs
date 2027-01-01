//! The button in the gutter of the line under the mouse. It is owned by the
//! editor but rendered from a callback set by whoever hosts the editor: the
//! editor's own breakpoint/bookmark button, or a host's button (such as a
//! note button in a diff) in the place where the editor's button would go.

use std::rc::Rc;

use gpui::{Action, Context, Window};
use ui::prelude::*;

use crate::{DisplayRow, Editor};

/// What a host's gutter button looks like and what its tooltip says.
pub struct GutterHoverButtonStyle {
    pub tooltip: String,
    pub action: Option<Box<dyn Action>>,
}

impl GutterHoverButtonStyle {
    /// The tooltip of a custom button: `label`, with its action's keybinding
    /// filled in when the button is rendered.
    pub fn new(tooltip: impl Into<String>, action: Option<Box<dyn Action>>) -> Self {
        Self {
            tooltip: tooltip.into(),
            action,
        }
    }
}

pub(crate) struct GutterHoverButtonKind {
    pub(super) custom:
        Rc<dyn Fn(&Editor, DisplayRow, &mut Window, &mut Context<Editor>) -> Option<IconButton>>,
    pub(super) style: GutterHoverButtonStyle,
    pub(super) clicked:
        Option<Rc<dyn Fn(&mut Editor, DisplayRow, &mut Window, &mut Context<Editor>)>>,
}

/// Sets a custom gutter hover button for this editor. The callback renders
/// the button, or returns `None` to draw nothing. While a button is set, the
/// editor's own breakpoint and bookmark button is not shown.
pub fn set_custom_gutter_hover_button(
    editor: &mut Editor,
    style: GutterHoverButtonStyle,
    button: impl 'static
    + Fn(&Editor, DisplayRow, &mut Window, &mut Context<Editor>) -> Option<IconButton>,
) {
    editor.custom_gutter_hover_button = Some(Rc::new(GutterHoverButtonKind {
        custom: Rc::new(button),
        style,
        clicked: None,
    }));
}

/// Sets what a click on the custom gutter button does. The button is
/// prepainted as a root element, so its own click listeners never fire; the
/// editor calls this instead when the mouse comes up on the button. Must be
/// called after [`set_custom_gutter_hover_button`].
pub fn set_custom_gutter_hover_button_clicked(
    editor: &mut Editor,
    clicked: impl 'static + Fn(&mut Editor, DisplayRow, &mut Window, &mut Context<Editor>),
) {
    if let Some(kind_slot) = editor.custom_gutter_hover_button.as_mut()
        && let Some(kind) = Rc::get_mut(kind_slot)
    {
        kind.clicked = Some(Rc::new(clicked));
    }
}

pub(super) fn gutter_hover_button_clicked(
    editor: &mut Editor,
    row: DisplayRow,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    let Some(clicked) = editor
        .custom_gutter_hover_button
        .as_ref()
        .and_then(|kind| kind.clicked.clone())
    else {
        return;
    };
    clicked(editor, row, window, cx);
}

/// The deferred click for the editor that hosts the button: runs its
/// callback outside that editor's own update.
pub(super) fn gutter_hover_deferred_click(
    editor_entity: gpui::Entity<Editor>,
    row: DisplayRow,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let _ = editor_entity
        .downgrade()
        .update_in(cx, |editor, window, cx| {
            gutter_hover_button_clicked(editor, row, window, cx);
        });
    let _ = window;
}

pub(super) fn render_gutter_hover_button(
    editor: &Editor,
    row: DisplayRow,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<IconButton> {
    let kind = editor.custom_gutter_hover_button.clone()?;
    let focus_handle = editor.focus_handle.clone();
    let has_context_menu = editor.has_mouse_context_menu();
    let callback = kind.custom.clone();
    let mut button = (callback)(editor, row, window, cx)?;
    if !has_context_menu {
        let tooltip = kind.style.tooltip.clone();
        let action = kind
            .style
            .action
            .as_ref()
            .map(|action| action.boxed_clone());
        button = button.tooltip(move |_window, cx| match &action {
            Some(action) => {
                ui::Tooltip::for_action_in(tooltip.clone(), action.as_ref(), &focus_handle, cx)
            }
            None => cx.new(|_| ui::Tooltip::new(tooltip.clone())).into(),
        });
    }
    Some(button)
}

pub(super) fn layout_gutter_hover_button(
    gutter: &super::Gutter,
    editor: &mut Editor,
    position: multi_buffer::Anchor,
    row: DisplayRow,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<(gpui::AnyElement, Option<gpui::Bounds<gpui::Pixels>>)> {
    if editor.custom_gutter_hover_button.is_some() {
        return gutter
            .layout_item_skipping_folds_including_deleted(
                row,
                super::GutterButtonPlacement::LineNumbers,
                |cx, window| {
                    render_gutter_hover_button(editor, row, window, cx)
                        .map(|button| button.into_any_element())
                        .unwrap_or_else(|| gpui::Empty.into_any_element())
                },
                window,
                cx,
            )
            .map(|(button, bounds)| (button, Some(bounds)));
    }
    gutter
        .layout_item_skipping_folds(
            row,
            super::GutterButtonPlacement::LineNumbers,
            |cx, window| {
                editor
                    .render_gutter_hover_button(position, row, window, cx)
                    .into_any_element()
            },
            window,
            cx,
        )
        .map(|button| (button, None))
}
