//! Opens pages for the app: in the theme's colors, over the window they were asked from.

use anyhow::{Context as _, Result};
use gpui::{App, Window};
use objc2_foundation::MainThreadMarker;
use theme::ActiveTheme as _;

use crate::{
    Page, PageViewer,
    mac::{self, PageSettings},
    sandbox::{self, Protections},
};

/// How much of the asking window the page's window covers.
const SHARE_OF_WINDOW: f64 = 0.8;

pub(crate) struct MacViewer;

impl PageViewer for MacViewer {
    fn open(&self, page: Page, window: &mut Window, cx: &mut App) -> Result<()> {
        let mtm = MainThreadMarker::new().context("pages open on the main thread only")?;
        let theme = cx.theme();
        let dark = !theme.appearance().is_light();
        let background = gpui::Rgba::from(theme.colors().background);
        let [red, green, blue] = [background.r, background.g, background.b].map(f64::from);
        let size = window.viewport_size();
        let settings = PageSettings {
            title: page.title.to_string(),
            document: sandbox::document(
                &page.source,
                dark,
                &format!(
                    "rgb({:.0} {:.0} {:.0})",
                    red * 255.,
                    green * 255.,
                    blue * 255.
                ),
                Protections::ALL,
            ),
            dark,
            background: [red, green, blue],
            size: (
                f64::from(f32::from(size.width)) * SHARE_OF_WINDOW,
                f64::from(f32::from(size.height)) * SHARE_OF_WINDOW,
            ),
            protections: Protections::ALL,
        };
        // Outside this update of the app: showing a window makes AppKit call into GPUI's.
        cx.foreground_executor()
            .spawn(async move {
                mac::open(settings, None, mtm);
            })
            .detach();
        Ok(())
    }
}
