use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use collections::HashMap;
use gpui::{EntityId, Font, Pixels, SharedString, Size};
use language::Capability;
use theme_settings::UiDensity;
use ui::{ActivityIndicatorKind, LabelSize};

pub(super) type NaturalSize = Rc<Cell<Option<Size<Pixels>>>>;

/// Where the cross stands, which each gives the tab another width: under the mouse it takes no
/// room, but the tab has a least width for it.
#[derive(PartialEq)]
pub(super) enum CrossPlace {
    None,
    BesideName,
    UnderMouse,
}

/// Everything that can change how wide a tab is by itself.
#[derive(PartialEq)]
pub(super) struct TabWidthKey {
    /// From [`crate::Item::tab_width_text`].
    pub(super) text: SharedString,
    pub(super) detail: usize,
    pub(super) selected: bool,
    pub(super) pinned: bool,
    pub(super) preview: bool,
    pub(super) indicator: bool,
    pub(super) cross: CrossPlace,
    pub(super) capability: Capability,
    pub(super) activity: Option<ActivityIndicatorKind>,
    pub(super) has_icon: bool,
    pub(super) has_leading: bool,
    pub(super) label_size: LabelSize,
    pub(super) icon_scale: Option<f32>,
    pub(super) rem_size: Pixels,
    pub(super) font: Font,
    pub(super) density: UiDensity,
    pub(super) scale_factor: f32,
}

/// The natural sizes of the tabs, so that a tab is measured once and not on every frame, which
/// would lay each one out twice.
#[derive(Default)]
pub(super) struct TabWidths(RefCell<HashMap<EntityId, (TabWidthKey, NaturalSize)>>);

impl TabWidths {
    /// Without a key nothing is kept: the tab is measured in this frame.
    pub(super) fn natural_size(&self, item_id: EntityId, key: Option<TabWidthKey>) -> NaturalSize {
        let Some(key) = key else {
            return NaturalSize::default();
        };
        let mut widths = self.0.borrow_mut();
        if let Some((known, natural)) = widths.get(&item_id)
            && *known == key
        {
            return natural.clone();
        }
        let natural = NaturalSize::default();
        widths.insert(item_id, (key, natural.clone()));
        natural
    }

    pub(super) fn len(&self) -> usize {
        self.0.borrow().len()
    }

    pub(super) fn retain(&self, keep: impl Fn(EntityId) -> bool) {
        self.0.borrow_mut().retain(|id, _| keep(*id));
    }
}
