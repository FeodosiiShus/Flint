//! What was shown of files before, so that a card drawn again has it at once, and keeping what is
//! read where it is when a picture takes the place of its line.

use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash as _, Hasher as _},
};

use gpui::{App, Bounds, Global, ListOffset, Pixels, Size, WeakEntity};
use ui::prelude::*;

use super::{Preview, Timeline};
use crate::{
    design::{BLOCK_GAP, COLUMN_INSET, COLUMN_WIDTH},
    thread::FileSource,
};

/// Frames kept for cards that are not drawn; the oldest goes first.
const KEPT_FRAME_BYTES: usize = 32 * 1024 * 1024;

#[derive(Default)]
struct Remembered {
    previews: HashMap<u64, Preview>,
    /// The keys of the previews that hold a frame, oldest first.
    frames: VecDeque<u64>,
    bytes: usize,
}

impl Global for Remembered {}

/// A hash, so that what came with a message is not kept for as long as the app runs.
pub(super) fn key(source: &FileSource) -> u64 {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

pub(super) fn recall(key: u64, cx: &App) -> Option<Preview> {
    cx.try_global::<Remembered>()?.previews.get(&key).cloned()
}

fn frame_bytes(preview: &Preview) -> usize {
    preview.thumbnail.as_ref().map_or(0, |(frame, _)| {
        frame.as_bytes(0).map_or(0, |bytes| bytes.len())
    })
}

pub(super) fn remember(key: u64, preview: &Preview, cx: &mut App) {
    let remembered = cx.default_global::<Remembered>();
    let mut dropped = Vec::new();
    if let Some(old) = remembered.previews.remove(&key) {
        remembered.bytes -= frame_bytes(&old);
        remembered.frames.retain(|kept| *kept != key);
        dropped.extend(old.thumbnail);
    }
    if preview.thumbnail.is_some() {
        remembered.bytes += frame_bytes(preview);
        remembered.frames.push_back(key);
        remembered.previews.insert(key, preview.clone());
    }
    while remembered.bytes > KEPT_FRAME_BYTES && remembered.frames.len() > 1 {
        if let Some(old) = remembered
            .frames
            .pop_front()
            .and_then(|key| remembered.previews.remove(&key))
        {
            remembered.bytes -= frame_bytes(&old);
            dropped.extend(old.thumbnail);
        }
    }
    for (frame, _) in dropped {
        cx.drop_image(frame, None);
    }
}

/// How high cards of these sizes are in a row `width` wide.
fn wrapped_height(sizes: &[Size<Pixels>], width: Pixels) -> Pixels {
    let mut total = px(0.);
    let mut line = gpui::Size::<Pixels>::default();
    for size in sizes {
        if line.width > px(0.) && line.width + BLOCK_GAP + size.width > width {
            total += line.height + BLOCK_GAP;
            line = gpui::Size::default();
        }
        if line.width > px(0.) {
            line.width += BLOCK_GAP;
        }
        line.width += size.width;
        line.height = line.height.max(size.height);
    }
    total + line.height
}

/// Where a card stands in the conversation.
pub(super) struct Slot {
    pub timeline: WeakEntity<Timeline>,
    pub row: usize,
    pub card: usize,
}

impl Slot {
    /// Before the card's line becomes a picture: scrolls by what the row grows, unless the list
    /// stays at its end anyway, or the card is low enough that what is read is above it.
    pub(super) fn keep_read_in_place(
        &self,
        drawn: &[Bounds<Pixels>],
        shown: Size<f32>,
        cx: &mut App,
    ) {
        let Some(timeline) = self.timeline.upgrade() else {
            return;
        };
        let list = timeline.read(cx).list.clone();
        let top = list.logical_scroll_top();
        let viewport = list.viewport_bounds();
        let Some(first) = drawn.first() else {
            return;
        };
        if list.is_following_tail() || self.row < top.item_ix || first.top() >= viewport.center().y
        {
            return;
        }
        let width = viewport.size.width.min(COLUMN_WIDTH) - COLUMN_INSET * 2.;
        let mut sizes: Vec<_> = drawn.iter().map(|bounds| bounds.size).collect();
        let before = wrapped_height(&sizes, width);
        let Some(size) = sizes.get_mut(self.card) else {
            return;
        };
        let scale = (f32::from(width) / shown.width).min(1.);
        *size = gpui::size(px(shown.width * scale), px(shown.height * scale));
        let grown = wrapped_height(&sizes, width) - before;
        list.scroll_to(ListOffset {
            item_ix: top.item_ix,
            offset_in_item: (top.offset_in_item + grown).max(px(0.)),
        });
        timeline.update(cx, |_, cx| cx.notify());
    }
}
