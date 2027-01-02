use super::*;
#[cfg(test)]
mod rename_undo_tab;
#[cfg(test)]
mod selection;
#[cfg(test)]
mod system_open;
pub(crate) mod undo;

thread_local! {
    pub(crate) static FULL_PASSES_OVER_VISIBLE_ENTRIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl VisibleEntries {
    /// Takes the place of the slice's `iter` in tests, to count the passes that drawing makes.
    pub(crate) fn iter(&self) -> std::slice::Iter<'_, GitEntry> {
        FULL_PASSES_OVER_VISIBLE_ENTRIES.set(FULL_PASSES_OVER_VISIBLE_ENTRIES.get() + 1);
        self.0.iter()
    }
}

mod panel_chrome_tests {
    use super::super::*;

    #[test]
    fn project_panel_rows_keep_right_inset_at_every_density() {
        for density in [
            UiDensity::Compact,
            UiDensity::Default,
            UiDensity::Comfortable,
        ] {
            let metrics = TreeRowMetrics::for_density(density);
            assert!(
                metrics.end_slot_padding() >= ui::SIDEBAR_INSET + px(4.),
                "an end slot stays inside the selection fill at {density:?}"
            );
            assert!(
                metrics.control_left(px(16.), 0) >= ui::SIDEBAR_INSET,
                "a row starts inside the selection fill at {density:?}"
            );
        }
    }
}
