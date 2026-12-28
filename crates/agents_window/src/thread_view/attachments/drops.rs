use std::{path::PathBuf, rc::Rc};

use gpui::{App, Div, ExternalPaths, StyleRefinement, Window};
use theme::ActiveTheme as _;
use ui::prelude::*;

use crate::inspector::DraggedFiles;

pub(crate) fn accept_file_drops(
    card: Div,
    on_drop: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static,
) -> Div {
    let on_drop = Rc::new(on_drop);
    let on_drop_from_tree = on_drop.clone();
    card.drag_over::<ExternalPaths>(|style, _, _, cx| drop_target(style, cx))
        .drag_over::<DraggedFiles>(|style, _, _, cx| drop_target(style, cx))
        .on_drop::<ExternalPaths>(move |files, window, cx| on_drop(files.paths(), window, cx))
        .on_drop::<DraggedFiles>(move |files, window, cx| {
            on_drop_from_tree(&files.paths, window, cx)
        })
}

fn drop_target(style: StyleRefinement, cx: &App) -> StyleRefinement {
    let colors = cx.theme().colors();
    style
        .border_color(colors.border_focused)
        .bg(colors.drop_target_background)
}
