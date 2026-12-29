//! What was shown of files before, so that a card drawn again has it at once.

use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::Arc,
};

use gpui::{App, Global, RenderImage, Size};

use super::preview::Preview;
use crate::thread::FileSource;

/// Frames kept for cards that are not drawn; the oldest goes first.
const KEPT_FRAME_BYTES: usize = 32 * 1024 * 1024;

#[derive(Default)]
struct Remembered {
    /// Kept without limit, so that a picture has its place even when its frame is gone.
    sizes: HashMap<u64, Size<f32>>,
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

pub(super) fn size(key: u64, cx: &App) -> Option<Size<f32>> {
    cx.try_global::<Remembered>()?.sizes.get(&key).copied()
}

pub(super) fn remember_size(key: u64, shown: Size<f32>, cx: &mut App) {
    cx.default_global::<Remembered>().sizes.insert(key, shown);
}

/// Whether the cache holds `frame`, and so keeps its place on the graphics card.
pub(super) fn keeps(key: u64, frame: &Arc<RenderImage>, cx: &App) -> bool {
    recall(key, cx)
        .and_then(|preview| preview.thumbnail)
        .is_some_and(|(kept, _)| Arc::ptr_eq(&kept, frame))
}

fn frame_bytes(preview: &Preview) -> usize {
    preview.thumbnail.as_ref().map_or(0, |(frame, _)| {
        frame.as_bytes(0).map_or(0, |bytes| bytes.len())
    })
}

pub(super) fn remember(key: u64, preview: &Preview, cx: &mut App) {
    let remembered = cx.default_global::<Remembered>();
    let mut dropped = Vec::new();
    match &preview.thumbnail {
        Some((_, shown)) => remembered.sizes.insert(key, *shown),
        None => remembered.sizes.remove(&key),
    };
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
