//! The transcript with the composer floating over its end. The composer is measured before the
//! transcript is placed, so both move in the same frame, and either is drawn again only when it
//! changed itself or its size did.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Style, StyleRefinement, WeakEntity, Window,
    point, px, relative, size,
};
use settings::{Settings as _, SettingsStore as _};
use theme_settings::ThemeSettings;
use ui::prelude::*;

use super::composer::ComposerArea;
use super::find::FindBar;
use super::jump_to_latest;
use super::permission_prompts::PermissionPrompts;
use super::pulse::Pulses;
use super::timeline::Timeline;
use super::{COMPOSER_MAX_FRACTION, COMPOSER_MIN_MAX_HEIGHT, JUMP_TO_LATEST_GAP, ThreadView};

/// How the parts of the conversation were placed last.
#[derive(Default)]
pub(super) struct ConversationLayout {
    /// How high the composer and its cards may get; the composer's view reads it.
    pub(super) composer_max_height: Rc<Cell<Pixels>>,
    pub(super) composer_width: Rc<Cell<Pixels>>,
    /// How high they are; the transcript ends that far above the bottom.
    pub(super) composer_height: Rc<Cell<Pixels>>,
    /// What the composer's height was measured for, `None` once it may have changed.
    pub(super) measured_for: Cell<Option<MeasuredFor>>,
}

/// Everything outside the composer's view that its height depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct MeasuredFor {
    pub(super) width: Pixels,
    pub(super) max_height: Pixels,
    pub(super) rem_size: Pixels,
    pub(super) ui_font_size: Pixels,
    pub(super) buffer_font_size: Pixels,
}

/// The transcript with the composer floating over its end. The composer is measured before the
/// transcript is placed, so both move in the same frame, and either is drawn again only when it
/// changed itself or its size did.
pub(super) struct Conversation {
    pub(super) view: WeakEntity<ThreadView>,
    pub(super) timeline: Entity<Timeline>,
    pub(super) composer_area: Entity<ComposerArea>,
    pub(super) permission_prompts: Entity<PermissionPrompts>,
    pub(super) layout: Rc<ConversationLayout>,
    pub(super) pulses: Pulses,
    pub(super) find: Option<Entity<FindBar>>,
}

pub(super) struct PlacedConversation {
    timeline: AnyElement,
    composer_area: AnyElement,
    jump_to_latest: Option<AnyElement>,
    find: Option<AnyElement>,
}

impl Conversation {
    /// The composer's element, laid out, and whether its height is another than before.
    fn lay_out_composer(
        &self,
        available: gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, bool) {
        let layout = &self.layout;
        let max_height = (available.height * COMPOSER_MAX_FRACTION)
            .max(COMPOSER_MIN_MAX_HEIGHT)
            .min(available.height);
        let settings = ThemeSettings::get_global(cx);
        let measured_for = MeasuredFor {
            width: available.width,
            max_height,
            rem_size: window.rem_size(),
            ui_font_size: settings.ui_font_size(cx),
            buffer_font_size: settings.buffer_font_size(cx),
        };
        let previous_height = layout.composer_height.get();
        // A window that draws everything again shows changes that the composer has not told of yet.
        if layout.measured_for.get() == Some(measured_for) && !window.is_refreshing() {
            let mut composer_area = self
                .composer_area
                .clone()
                .cached(
                    StyleRefinement::default()
                        .w(available.width)
                        .h(previous_height),
                )
                .into_any_element();
            composer_area.layout_as_root(available.map(AvailableSpace::Definite), window, cx);
            return (composer_area, false);
        }
        layout.composer_max_height.set(max_height);
        layout.composer_width.set(available.width);
        let mut composer_area = self.composer_area.clone().into_any_element();
        let height = composer_area
            .layout_as_root(
                size(
                    AvailableSpace::Definite(available.width),
                    AvailableSpace::MinContent,
                ),
                window,
                cx,
            )
            .height;
        layout.composer_height.set(height);
        layout.measured_for.set(Some(measured_for));
        (composer_area, height != previous_height)
    }
}

impl IntoElement for Conversation {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Conversation {
    type RequestLayoutState = ();
    type PrepaintState = PlacedConversation;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> PlacedConversation {
        let available = bounds.size;
        let (mut composer_area, composer_resized) = self.lay_out_composer(available, window, cx);
        let composer_top = bounds.bottom() - self.layout.composer_height.get();

        let mut timeline = if composer_resized {
            div()
                .size_full()
                .child(self.timeline.clone())
                .into_any_element()
        } else {
            self.timeline
                .clone()
                .cached(StyleRefinement::default().size_full())
                .into_any_element()
        };
        timeline.layout_as_root(available.map(AvailableSpace::Definite), window, cx);
        timeline.prepaint_at(bounds.origin, window, cx);

        PermissionPrompts::transcript_was_placed(
            &self.permission_prompts,
            bounds.top()..composer_top,
            cx,
        );

        let jump_to_latest = self.timeline.read(cx).is_scrolled_back().then(|| {
            let mut jump_to_latest = jump_to_latest::render_jump_to_latest(self.view.clone(), cx);
            let size = jump_to_latest.layout_as_root(AvailableSpace::min_size(), window, cx);
            jump_to_latest.prepaint_at(
                point(
                    bounds.center().x - size.width / 2.,
                    composer_top - JUMP_TO_LATEST_GAP - size.height,
                ),
                window,
                cx,
            );
            jump_to_latest
        });
        composer_area.prepaint_at(point(bounds.left(), composer_top), window, cx);
        let find = self.find.as_ref().map(|find| {
            let mut find = find.clone().into_any_element();
            let size = find.layout_as_root(
                size(
                    AvailableSpace::Definite(px(380.)),
                    AvailableSpace::MinContent,
                ),
                window,
                cx,
            );
            find.prepaint_at(
                point(bounds.right() - size.width - px(8.), bounds.top() + px(8.)),
                window,
                cx,
            );
            find
        });
        PlacedConversation {
            timeline,
            composer_area,
            jump_to_latest,
            find,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        placed: &mut PlacedConversation,
        window: &mut Window,
        cx: &mut App,
    ) {
        placed.timeline.paint(window, cx);
        self.pulses.paint(self.view.entity_id(), window, cx);
        placed.composer_area.paint(window, cx);
        let composer_pulses = self.composer_area.read(cx).pulses.clone();
        composer_pulses.paint(self.view.entity_id(), window, cx);
        if let Some(jump_to_latest) = &mut placed.jump_to_latest {
            jump_to_latest.paint(window, cx);
        }
        if let Some(find) = &mut placed.find {
            find.paint(window, cx);
        }
    }
}
