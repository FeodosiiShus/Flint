use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use collections::HashMap;
use gpui::{EntityId, Pixels, SharedString, Size};
use language::Capability;
use ui::{ActivityIndicatorKind, LabelSize};

pub(super) type NaturalSize = Rc<Cell<Option<Size<Pixels>>>>;

/// Everything that can change how wide a tab is by itself.
#[derive(PartialEq)]
pub(super) struct TabWidthKey {
    pub(super) title: SharedString,
    pub(super) detail: usize,
    pub(super) selected: bool,
    pub(super) pinned: bool,
    pub(super) preview: bool,
    pub(super) indicator: bool,
    pub(super) cross_beside_name: bool,
    pub(super) capability: Capability,
    pub(super) activity: Option<ActivityIndicatorKind>,
    pub(super) has_icon: bool,
    pub(super) label_size: LabelSize,
    pub(super) icon_scale: Option<f32>,
    pub(super) rem_size: Pixels,
    pub(super) font: SharedString,
}

/// The natural sizes of the tabs, so that a tab is measured once and not on every frame, which
/// would lay each one out twice.
#[derive(Default)]
pub(super) struct TabWidths(RefCell<HashMap<EntityId, (TabWidthKey, NaturalSize)>>);

impl TabWidths {
    pub(super) fn natural_size(&self, item_id: EntityId, key: TabWidthKey) -> NaturalSize {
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
