use std::time::Duration;

use db::kvp::KeyValueStore;
use gpui::{App, Context, Global, Task, px};

use super::*;

pub(crate) const TREE_WIDTH: f32 = 260.;
pub(crate) const TREE_MIN_WIDTH: f32 = 100.;
const FILE_MIN_WIDTH: f32 = 240.;
const TREE_MAX_FRACTION: f32 = 0.5;
const TREE_DEFAULT_FRACTION: f32 = 0.38;
pub(crate) const TREE_WIDTH_KEY: &str = "agents_window_tree_width";
pub(crate) const TREE_WIDTH_SAVE_DELAY: Duration = Duration::from_millis(300);

/// The width the user dragged the tree to, kept across sessions.
pub(crate) struct TreeWidth {
    width: Option<Pixels>,
    _save: Task<()>,
}

impl Global for TreeWidth {}

impl TreeWidth {
    fn load(cx: &mut App) {
        let width = KeyValueStore::global(cx)
            .read_kvp(TREE_WIDTH_KEY)
            .log_err()
            .flatten()
            .and_then(|width| width.parse::<f32>().log_err())
            .filter(|width| width.is_finite())
            .map(px);
        cx.set_global(Self {
            width,
            _save: Task::ready(()),
        });
    }

    fn current(cx: &App) -> Option<Pixels> {
        cx.try_global::<Self>()
            .and_then(|preference| preference.width)
    }

    pub(super) fn ensure_loaded(cx: &mut App) {
        if !cx.has_global::<Self>() {
            Self::load(cx);
        }
    }

    /// The width for a panel of `panel_width`, clamped so the file content keeps its room.
    pub(crate) fn at(panel_width: Pixels, cx: &App) -> Pixels {
        let preferred = Self::current(cx)
            .unwrap_or_else(|| (panel_width * TREE_DEFAULT_FRACTION).min(px(TREE_WIDTH)));
        clamped_tree_width(preferred, panel_width)
    }

    /// Stores `width` as the choice (saving it after a pause) and notifies the panel.
    pub(super) fn choose(width: Option<Pixels>, cx: &mut Context<super::super::Inspector>) {
        if Self::current(cx) == width {
            return;
        }
        let save = cx.spawn(async move |_, cx| {
            cx.background_executor().timer(TREE_WIDTH_SAVE_DELAY).await;
            cx.update(|cx| {
                let store = KeyValueStore::global(cx);
                db::write_and_log(cx, move || async move {
                    match width {
                        Some(width) => {
                            store
                                .write_kvp(TREE_WIDTH_KEY.to_string(), width.as_f32().to_string())
                                .await
                        }
                        None => store.delete_kvp(TREE_WIDTH_KEY.to_string()).await,
                    }
                });
            });
        });
        cx.set_global(Self { width, _save: save });
        cx.notify();
    }
}

pub(crate) fn load_tree_width(cx: &mut App) {
    TreeWidth::ensure_loaded(cx);
}

pub(crate) fn clamped_tree_width(width: Pixels, panel_width: Pixels) -> Pixels {
    let maximum = (panel_width * TREE_MAX_FRACTION)
        .min(panel_width - px(FILE_MIN_WIDTH))
        .max(px(TREE_MIN_WIDTH));
    width.clamp(px(TREE_MIN_WIDTH), maximum)
}
