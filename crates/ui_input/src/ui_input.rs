//! This crate provides UI components that can be used for form-like scenarios, such as a input and number field.
//!
//! It can't be located in the `ui` crate because it depends on `editor`.
//!
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
mod input_field;

use std::{
    any::Any,
    sync::{Arc, OnceLock},
};

use gpui::{FocusHandle, Hsla, Pixels, Subscription};
pub use input_field::*;
use ui::{AnyElement, App, Window};

#[derive(Clone, Copy, PartialEq)]
pub struct FieldTextStyle {
    pub code_font: bool,
    pub font_size: Option<Pixels>,
    pub syntax: bool,
}

impl Default for FieldTextStyle {
    fn default() -> Self {
        Self {
            code_font: false,
            font_size: None,
            syntax: true,
        }
    }
}

pub trait ErasedEditor: 'static {
    fn text(&self, cx: &App) -> String;
    /// Whether there is any text, without copying it.
    fn has_text(&self, cx: &App) -> bool;
    fn set_text(&self, text: &str, window: &mut Window, cx: &mut App);
    fn clear(&self, window: &mut Window, cx: &mut App);
    fn set_placeholder_text(&self, text: &str, window: &mut Window, _: &mut App);
    fn move_selection_to_end(&self, window: &mut Window, _: &mut App);
    fn select_all(&self, window: &mut Window, cx: &mut App);
    fn set_masked(&self, masked: bool, window: &mut Window, cx: &mut App);
    fn set_read_only(&self, read_only: bool, cx: &mut App);
    fn set_multiline(&self, max_lines: Option<usize>, window: &mut Window, cx: &mut App);

    fn focus_handle(&self, cx: &App) -> FocusHandle;

    fn subscribe(
        &self,
        callback: Box<dyn FnMut(ErasedEditorEvent, &mut Window, &mut App) + 'static>,
        window: &mut Window,
        cx: &mut App,
    ) -> Subscription;
    fn render(&self, window: &mut Window, cx: &App) -> AnyElement;
    /// Renders the editor with its text in `_text_color` and the given font style instead of the
    /// theme's text style, like a search field that turns red when nothing matches.
    fn render_with_style(
        &self,
        _text_color: Hsla,
        _style: FieldTextStyle,
        window: &mut Window,
        cx: &App,
    ) -> AnyElement {
        self.render(window, cx)
    }
    fn as_any(&self) -> &dyn Any;
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ErasedEditorEvent {
    BufferEdited,
    Blurred,
}
pub static ERASED_EDITOR_FACTORY: OnceLock<fn(&mut Window, &mut App) -> Arc<dyn ErasedEditor>> =
    OnceLock::new();
