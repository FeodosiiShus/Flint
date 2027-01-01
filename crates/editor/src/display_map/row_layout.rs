use crate::element::inlay_hint_pill::{InlayHintPiece, InlayHintPill};
use gpui::{LineLayout, Pixels, TextRun, WindowTextSystem};
use smallvec::SmallVec;
use std::sync::Arc;

#[derive(Debug, Default)]
pub struct DisplayRowLayout {
    pub width: Pixels,
    pub len: usize,
    pub(super) segments: SmallVec<[DisplayRowSegment; 1]>,
}

#[derive(Debug)]
pub(super) enum DisplayRowSegment {
    Text(Arc<LineLayout>),
    InlayHint {
        pill: InlayHintPill,
        content_layout: Arc<LineLayout>,
    },
}

impl DisplayRowLayout {
    pub fn x_for_index(&self, index: usize) -> Pixels {
        let mut segment_start_x = Pixels::ZERO;
        let mut segment_start_index = 0;
        let mut segments = self.segments.iter().peekable();
        while let Some(segment) = segments.next() {
            let segment_end_index = segment_start_index + segment.len();
            if index < segment_end_index {
                return segment_start_x + segment.x_for_index(index - segment_start_index);
            }
            if index == segment_end_index && segments.peek().is_none() {
                return segment_start_x
                    + match segment {
                        DisplayRowSegment::Text(_) => {
                            segment.x_for_index(index - segment_start_index)
                        }
                        DisplayRowSegment::InlayHint { .. } => segment.width(),
                    };
            }
            segment_start_x += segment.width();
            segment_start_index = segment_end_index;
        }
        segment_start_x
    }

    pub fn closest_index_for_x(&self, x: Pixels) -> usize {
        let mut segment_start_x = Pixels::ZERO;
        let mut segment_start_index = 0;
        for segment in &self.segments {
            let segment_end_x = segment_start_x + segment.width();
            if x < segment_end_x {
                return segment_start_index + segment.closest_index_for_x(x - segment_start_x);
            }
            segment_start_x = segment_end_x;
            segment_start_index += segment.len();
        }
        self.len
    }

    pub(super) fn push_text(
        &mut self,
        text: &mut String,
        runs: &mut Vec<TextRun>,
        font_size: Pixels,
        text_system: &WindowTextSystem,
    ) {
        if text.is_empty() {
            return;
        }
        let layout = text_system.layout_line(text.as_str(), font_size, runs.as_slice(), None);
        self.width += layout.width;
        self.len += layout.len;
        self.segments.push(DisplayRowSegment::Text(layout));
        text.clear();
        runs.clear();
    }

    pub(super) fn push_inlay_hint(
        &mut self,
        inlay_hint: &mut InlayHintPiece,
        font_size: Pixels,
        text_system: &WindowTextSystem,
    ) {
        let Some((pill, content_layout)) = inlay_hint.finish(|content_text, content_runs, _| {
            let content_layout =
                text_system.layout_line(content_text, font_size, content_runs, None);
            let content_width = content_layout.width;
            (content_layout, content_width)
        }) else {
            return;
        };
        self.width += pill.width();
        self.len += pill.len();
        self.segments.push(DisplayRowSegment::InlayHint {
            pill,
            content_layout,
        });
    }
}

impl DisplayRowSegment {
    fn len(&self) -> usize {
        match self {
            Self::Text(layout) => layout.len,
            Self::InlayHint { pill, .. } => pill.len(),
        }
    }

    fn width(&self) -> Pixels {
        match self {
            Self::Text(layout) => layout.width,
            Self::InlayHint { pill, .. } => pill.width(),
        }
    }

    fn x_for_index(&self, index: usize) -> Pixels {
        match self {
            Self::Text(layout) => layout.x_for_index(index),
            Self::InlayHint {
                pill,
                content_layout,
            } => pill.x_for_index(index, |content_index| {
                content_layout.x_for_index(content_index)
            }),
        }
    }

    fn closest_index_for_x(&self, x: Pixels) -> usize {
        match self {
            Self::Text(layout) => layout.closest_index_for_x(x),
            Self::InlayHint {
                pill,
                content_layout,
            } => pill.closest_index_for_x(
                x,
                content_layout
                    .runs
                    .iter()
                    .flat_map(|run| run.glyphs.iter())
                    .map(|glyph| (glyph.index, glyph.position.x)),
            ),
        }
    }
}
