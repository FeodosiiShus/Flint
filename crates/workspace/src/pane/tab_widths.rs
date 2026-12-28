use std::{
    cell::{Cell, RefCell},
    mem,
    rc::Rc,
};

use collections::HashMap;
use gpui::{
    Div, EntityId, IntoElement, ParentElement, Pixels, ScrollHandle, SharedString, Styled, div,
    prelude::FluentBuilder, px,
};
use language::Capability;
use ui::{ActivityIndicatorKind, LabelSize};

const TAB_SHRUNK_MIN_WIDTH: Pixels = px(120.);

/// The flex item of the tab row. The wrapper of the tab's context menu would otherwise stay as
/// wide as the whole name, whatever floor the tab itself has.
pub(super) fn tab_slot(
    tab: impl IntoElement,
    shrink_floor: Option<Pixels>,
    has_the_row_to_itself: bool,
) -> Div {
    match shrink_floor {
        Some(floor) => div().min_w(floor),
        None => div().flex_none(),
    }
    // A name longer than the whole row is cut off, so that the cross stays in view. Beside pinned
    // tabs the rest of the row can be a sliver, so there the tab keeps its width and scrolls.
    .when(has_the_row_to_itself, |slot| slot.max_w_full())
    .child(tab)
}

#[derive(PartialEq)]
pub(super) struct TabWidthKey {
    pub(super) title: SharedString,
    pub(super) detail: usize,
    pub(super) preview: bool,
    pub(super) indicator: bool,
    pub(super) capability: Capability,
    pub(super) activity: Option<ActivityIndicatorKind>,
    pub(super) has_icon: bool,
    pub(super) label_size: LabelSize,
}

struct TabWidthMeasurement {
    key: TabWidthKey,
    width: Rc<Cell<Option<Pixels>>>,
}

#[derive(Clone, Default)]
pub(super) struct TabWidths {
    measured: Rc<RefCell<HashMap<EntityId, TabWidthMeasurement>>>,
    pending: Rc<RefCell<Vec<(usize, EntityId)>>>,
}

impl TabWidths {
    pub(super) fn shrink_floor(
        &self,
        item_id: EntityId,
        index: usize,
        pinned_tab_count: usize,
        key: TabWidthKey,
    ) -> Option<Pixels> {
        let cell = {
            let mut widths = self.measured.borrow_mut();
            if widths.get(&item_id).is_none_or(|entry| entry.key != key) {
                widths.insert(
                    item_id,
                    TabWidthMeasurement {
                        key,
                        width: Rc::new(Cell::new(None)),
                    },
                );
            }
            widths.get(&item_id).map(|entry| entry.width.clone())
        };
        match cell {
            Some(cell) => match cell.get() {
                Some(width) => Some(width.min(TAB_SHRUNK_MIN_WIDTH)),
                None => {
                    let index = index.saturating_sub(pinned_tab_count);
                    self.pending.borrow_mut().push((index, item_id));
                    None
                }
            },
            None => None,
        }
    }

    pub(super) fn record_measured(&self, scroll_handle: &ScrollHandle) -> bool {
        let pending = mem::take(&mut *self.pending.borrow_mut());
        let mut measured = false;
        if !pending.is_empty() {
            let widths = self.measured.borrow();
            for (index, id) in pending {
                let Some(width) = scroll_handle
                    .bounds_for_item(index)
                    .map(|bounds| bounds.size.width)
                else {
                    continue;
                };
                if let Some(entry) = widths.get(&id) {
                    entry.width.set(Some(width));
                    measured = true;
                }
            }
        }
        measured
    }

    pub(super) fn measurement_count(&self) -> usize {
        self.measured.borrow().len()
    }

    pub(super) fn retain(&self, keep: impl Fn(EntityId) -> bool) {
        self.measured.borrow_mut().retain(|id, _| keep(*id));
    }

    pub(super) fn clear_pending(&self) {
        self.pending.borrow_mut().clear();
    }
}
