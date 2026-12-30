//! Shows a page an agent wrote, rendered and cut off from everything else.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

mod block;
#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(target_os = "macos")]
mod mac_viewer;
pub mod sandbox;

use std::{path::Path, rc::Rc};

use anyhow::Result;
use gpui::{App, Global, SharedString, Window};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub source: SharedString,
    pub title: SharedString,
}

/// What opens a page. The app sets one where it can show pages safely.
pub trait PageViewer {
    fn open(&self, page: Page, window: &mut Window, cx: &mut App) -> Result<()>;
}

struct Viewer(Rc<dyn PageViewer>);

impl Global for Viewer {}

pub fn set_viewer(viewer: Rc<dyn PageViewer>, cx: &mut App) {
    cx.set_global(Viewer(viewer));
}

pub fn viewer(cx: &App) -> Option<Rc<dyn PageViewer>> {
    cx.try_global::<Viewer>().map(|viewer| viewer.0.clone())
}

pub use block::page_in_block;

pub fn is_page_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")
        })
}

/// Makes the pages of this process open in windows of their own.
#[cfg(target_os = "macos")]
pub fn init(cx: &mut App) {
    if mac::can_isolate() {
        set_viewer(Rc::new(mac_viewer::MacViewer), cx);
    }
}

/// Flint cannot cut a page off from everything else here, so nothing offers to open one.
#[cfg(not(target_os = "macos"))]
pub fn init(_cx: &mut App) {}

#[cfg(test)]
mod tests;
