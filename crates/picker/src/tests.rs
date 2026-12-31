use super::*;
use gpui::TestAppContext;
use std::cell::Cell;

struct TestDelegate {
    items: Vec<bool>,
    selected_index: usize,
    confirmed_index: Rc<Cell<Option<usize>>>,
    confirmations: Vec<(usize, bool)>,
    match_update: Option<(Duration, usize)>,
    supports_multi_select: bool,
    selected_items: Vec<usize>,
    multi_confirmed: Rc<Cell<Option<Vec<usize>>>>,
    confirmed_input: Rc<Cell<Option<bool>>>,
}

impl TestDelegate {
    fn new(items: Vec<bool>) -> Self {
        Self {
            items,
            selected_index: 0,
            confirmed_index: Rc::new(Cell::new(None)),
            confirmations: Vec::new(),
            match_update: None,
            supports_multi_select: false,
            selected_items: Vec::new(),
            multi_confirmed: Rc::new(Cell::new(None)),
            confirmed_input: Rc::new(Cell::new(None)),
        }
    }

    fn with_multi_select(mut self) -> Self {
        self.supports_multi_select = true;
        self
    }
}

impl PickerDelegate for TestDelegate {
    type ListItem = ui::ListItem;

    fn name() -> &'static str {
        "test"
    }

    fn match_count(&self) -> usize {
        self.items.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = ix;
    }

    fn can_select(&self, ix: usize, _window: &mut Window, _cx: &mut Context<Picker<Self>>) -> bool {
        self.items.get(ix).copied().unwrap_or(false)
    }

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        "Test".into()
    }

    fn update_matches(
        &mut self,
        _query: String,
        _window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        let Some((delay, selected_index)) = self.match_update.take() else {
            return Task::ready(());
        };
        let timer = cx.background_executor().timer(delay);
        cx.spawn(async move |picker, cx| {
            timer.await;
            picker
                .update(cx, |picker, _| {
                    picker.delegate.selected_index = selected_index;
                })
                .expect("picker should exist until matches finish");
        })
    }

    fn confirm(&mut self, secondary: bool, _window: &mut Window, _cx: &mut Context<Picker<Self>>) {
        self.confirmed_index.set(Some(self.selected_index));
        self.confirmations.push((self.selected_index, secondary));
    }

    fn confirm_input(
        &mut self,
        secondary: bool,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        self.confirmed_input.set(Some(secondary));
    }

    fn supports_multi_select(&self) -> bool {
        self.supports_multi_select
    }

    fn is_item_selected(&self, ix: usize) -> bool {
        self.selected_items.contains(&ix)
    }

    fn toggle_item_selected(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        if let Some(position) = self.selected_items.iter().position(|&item| item == ix) {
            self.selected_items.remove(position);
        } else {
            self.selected_items.push(ix);
        }
    }

    fn selected_item_count(&self) -> usize {
        self.selected_items.len()
    }

    fn clear_selection(&mut self, _cx: &mut Context<Picker<Self>>) {
        self.selected_items.clear();
    }

    fn confirm_multi(
        &mut self,
        _secondary: bool,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        self.multi_confirmed
            .set(Some(std::mem::take(&mut self.selected_items)));
    }

    fn dismissed(&mut self, _window: &mut Window, _cx: &mut Context<Picker<Self>>) {}

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        Some(
            ui::ListItem::new(ix)
                .inset(true)
                .toggle_state(selected)
                .child(ui::Label::new(format!("Item {ix}"))),
        )
    }
}

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = settings::SettingsStore::test(cx);
        cx.set_global(store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
    });
}

#[gpui::test]
async fn test_refresh_waits_for_latest_matches_before_confirming(cx: &mut TestAppContext) {
    init_test(cx);

    for secondary in [false, true] {
        let (picker, cx) = cx.add_window_view(|window, cx| {
            Picker::uniform_list(TestDelegate::new(vec![true, true, true]), window, cx)
        });
        cx.run_until_parked();

        picker.update_in(cx, |picker, window, cx| {
            picker.delegate.match_update = Some((Duration::from_millis(100), 1));
            picker.set_query("new query", window, cx);
        });
        cx.run_until_parked();

        picker.update_in(cx, |picker, window, cx| {
            if secondary {
                picker.secondary_confirm(&menu::SecondaryConfirm, window, cx);
            } else {
                picker.confirm(&menu::Confirm, window, cx);
            }
            assert_eq!(picker.confirm_on_update, Some(secondary));
            assert_eq!(picker.delegate.confirmations, Vec::new());

            picker.delegate.match_update = Some((Duration::from_millis(50), 2));
            picker.refresh(window, cx);
            assert_eq!(picker.delegate.confirmations, Vec::new());
            assert_eq!(picker.confirm_on_update, Some(secondary));
        });
        cx.run_until_parked();

        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.confirmations, vec![(2, secondary)]);
            assert_eq!(picker.confirm_on_update, None);
            assert!(picker.pending_update_matches.is_none());
        });

        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.delegate.selected_index(), 2);
            assert_eq!(picker.delegate.confirmations, vec![(2, secondary)]);
        });
    }
}

#[gpui::test]
async fn test_clicking_non_selectable_item_does_not_confirm(cx: &mut TestAppContext) {
    init_test(cx);

    let confirmed_index = Rc::new(Cell::new(None));
    let (picker, cx) = cx.add_window_view(|window, cx| {
        let mut delegate = TestDelegate::new(vec![true, false, true]);
        delegate.confirmed_index = confirmed_index.clone();
        Picker::uniform_list(delegate, window, cx)
    });

    picker.update(cx, |picker, _cx| {
        assert_eq!(picker.delegate.selected_index(), 0);
    });

    picker.update_in(cx, |picker, window, cx| {
        picker.handle_click(1, false, window, cx);
    });
    assert!(
        confirmed_index.get().is_none(),
        "clicking a non-selectable item should not confirm"
    );

    picker.update_in(cx, |picker, window, cx| {
        picker.handle_click(0, false, window, cx);
    });
    assert_eq!(
        confirmed_index.get(),
        Some(0),
        "clicking a selectable item should confirm"
    );
}

#[gpui::test]
async fn test_keyboard_navigation_skips_non_selectable_items(cx: &mut TestAppContext) {
    init_test(cx);

    let (picker, cx) = cx.add_window_view(|window, cx| {
        Picker::uniform_list(TestDelegate::new(vec![true, false, true]), window, cx)
    });

    picker.update(cx, |picker, _cx| {
        assert_eq!(picker.delegate.selected_index(), 0);
    });

    picker.update_in(cx, |picker, window, cx| {
        picker.select_next(&menu::SelectNext, window, cx);
    });
    picker.update(cx, |picker, _cx| {
        assert_eq!(
            picker.delegate.selected_index(),
            2,
            "select_next should skip non-selectable item at index 1"
        );
    });

    picker.update_in(cx, |picker, window, cx| {
        picker.select_previous(&menu::SelectPrevious, window, cx);
    });
    picker.update(cx, |picker, _cx| {
        assert_eq!(
            picker.delegate.selected_index(),
            0,
            "select_previous should skip non-selectable item at index 1"
        );
    });
}

#[gpui::test]
async fn a_picker_in_a_popover_fades_in_and_takes_keys_from_its_first_frame(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    cx.update(|cx| {
        cx.bind_keys([gpui::KeyBinding::new("down", menu::SelectNext, None)]);
        ui::enable_surface_motion(true, cx);
    });
    let (picker, cx) = cx.add_window_view(|window, cx| {
        Picker::uniform_list(TestDelegate::new(vec![true, true]), window, cx).popover()
    });
    picker.update_in(cx, |picker, window, cx| picker.focus(window, cx));
    let glass_opacity = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window
                .painted_backdrops()
                .into_iter()
                .map(|backdrop| backdrop.opacity)
                .fold(0., f32::max)
        })
    };
    let entering = glass_opacity(cx);
    assert!(entering < 0.5, "it does not pop in: {entering}");

    cx.simulate_keystrokes("down");
    assert_eq!(
        picker.read_with(cx, |picker, _| picker.delegate.selected_index),
        1
    );
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(glass_opacity(cx), 1.);
}

#[gpui::test]
async fn test_multi_select_mode_routes_clicks(cx: &mut TestAppContext) {
    init_test(cx);

    let confirmed_index = Rc::new(Cell::new(None));
    let multi_confirmed = Rc::new(Cell::new(None));
    let (picker, cx) = cx.add_window_view(|window, cx| {
        let mut delegate = TestDelegate::new(vec![true, true, true]).with_multi_select();
        delegate.confirmed_index = confirmed_index.clone();
        delegate.multi_confirmed = multi_confirmed.clone();
        Picker::uniform_list(delegate, window, cx)
    });

    // A plain click confirms just like in any picker.
    picker.update_in(cx, |picker, window, cx| {
        picker.handle_click(1, false, window, cx);
    });
    assert_eq!(confirmed_index.take(), Some(1));
    picker.update(cx, |picker, _cx| {
        assert_eq!(picker.delegate.selected_item_count(), 0);
    });

    // A secondary (cmd) click starts multi-select mode and toggles the
    // clicked item into the selection instead of confirming.
    picker.update_in(cx, |picker, window, cx| {
        picker.handle_click(2, true, window, cx);
    });
    assert_eq!(confirmed_index.take(), None, "cmd+click must not confirm");
    picker.update(cx, |picker, _cx| {
        assert!(
            picker.select_instead_of_open,
            "cmd+click should start multi-select mode"
        );
        assert!(picker.delegate.is_item_selected(2));
    });

    // While the mode is on, plain clicks toggle items too.
    picker.update_in(cx, |picker, window, cx| {
        picker.handle_click(0, false, window, cx);
    });
    assert_eq!(
        confirmed_index.take(),
        None,
        "in-mode clicks must not confirm"
    );
    picker.update(cx, |picker, _cx| {
        assert!(picker.delegate.is_item_selected(0));
        assert!(picker.delegate.is_item_selected(2));
        assert!(!picker.delegate.is_item_selected(1));
    });

    // Confirming opens the whole selection and exits the mode.
    picker.update_in(cx, |picker, window, cx| {
        picker.do_confirm(false, window, cx);
    });
    assert_eq!(multi_confirmed.take(), Some(vec![2, 0]));
    picker.update_in(cx, |picker, window, cx| {
        picker.handle_click(1, false, window, cx);
    });
    assert_eq!(
        confirmed_index.take(),
        Some(1),
        "the mode should be off again after confirming"
    );
}

#[gpui::test]
async fn test_multi_select_next_starts_multi_select_mode(cx: &mut TestAppContext) {
    init_test(cx);

    let (picker, cx) = cx.add_window_view(|window, cx| {
        Picker::uniform_list(
            TestDelegate::new(vec![true, true, true]).with_multi_select(),
            window,
            cx,
        )
    });

    picker.update_in(cx, |picker, window, cx| {
        picker.multi_select_next(&MultiSelectNext, window, cx);
    });
    picker.update(cx, |picker, _cx| {
        assert!(
            picker.select_instead_of_open,
            "selecting an item should start multi-select mode"
        );
        assert!(picker.delegate.is_item_selected(0));
        assert_eq!(
            picker.delegate.selected_index(),
            1,
            "selecting should advance the cursor to the next item"
        );
    });

    // In pickers without multi-select the action does nothing.
    let (plain_picker, cx) = cx.add_window_view(|window, cx| {
        Picker::uniform_list(TestDelegate::new(vec![true, true]), window, cx)
    });
    plain_picker.update_in(cx, |picker, window, cx| {
        picker.multi_select_next(&MultiSelectNext, window, cx);
    });
    plain_picker.update(cx, |picker, _cx| {
        assert!(!picker.select_instead_of_open);
        assert_eq!(picker.delegate.selected_item_count(), 0);
    });
}

#[gpui::test]
async fn selecting_a_row_not_yet_drawn_brings_it_into_view(cx: &mut TestAppContext) {
    init_test(cx);

    let (picker, cx) = cx
        .add_window_view(|window, cx| Picker::list(TestDelegate::new(vec![true; 200]), window, cx));
    cx.run_until_parked();

    picker.update_in(cx, |picker, window, cx| {
        picker.select_last(&menu::SelectLast, window, cx);
    });
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });

    picker.read_with(cx, |picker, _| {
        let ElementContainer::List(state) = &picker.element_container else {
            panic!("a list picker");
        };
        let viewport = state.viewport_bounds();
        let row = state
            .bounds_for_item(199)
            .expect("the selected row is drawn");
        assert!(
            row.top() >= viewport.top() && row.bottom() <= viewport.bottom(),
            "{row:?} in {viewport:?}"
        );
    });
}

#[gpui::test]
async fn test_exiting_multi_select_mode_clears_selection(cx: &mut TestAppContext) {
    init_test(cx);

    let (picker, cx) = cx.add_window_view(|window, cx| {
        Picker::uniform_list(
            TestDelegate::new(vec![true, true]).with_multi_select(),
            window,
            cx,
        )
    });

    picker.update_in(cx, |picker, window, cx| {
        picker.toggle_multi_select(&ToggleMultiSelect, window, cx);
        picker.handle_click(0, false, window, cx);
        picker.toggle_multi_select(&ToggleMultiSelect, window, cx);
    });
    picker.update(cx, |picker, _cx| {
        assert_eq!(
            picker.delegate.selected_item_count(),
            0,
            "leaving the mode should clear the selection"
        );
    });
}

/// With the JetBrains keymap loaded after the default, ⌥⌘Enter still confirms
/// the typed input instead of inserting a line break above it.
#[gpui::test]
async fn cmd_alt_enter_confirms_the_input_with_the_jetbrains_keymap(cx: &mut TestAppContext) {
    init_test(cx);
    cx.update(|cx| {
        for asset_path in [
            "keymaps/default-macos.json",
            "keymaps/macos/jetbrains.json",
            "keymaps/specific-overrides-macos.json",
        ] {
            cx.bind_keys(
                settings::KeymapFile::load_asset_allow_partial_failure(asset_path, cx)
                    .expect("shipped keymap"),
            );
        }
    });

    let confirmed_input = Rc::new(Cell::new(None));
    let (picker, cx) = cx.add_window_view(|window, cx| {
        let mut delegate = TestDelegate::new(vec![true, true]);
        delegate.confirmed_input = confirmed_input.clone();
        Picker::uniform_list(delegate, window, cx)
    });
    picker.update_in(cx, |picker, window, cx| picker.focus(window, cx));
    cx.simulate_input("ab");
    cx.run_until_parked();
    assert_eq!(picker.read_with(cx, |picker, cx| picker.query(cx)), "ab");

    cx.simulate_keystrokes("cmd-alt-enter");
    cx.run_until_parked();
    assert_eq!(
        confirmed_input.get(),
        Some(true),
        "⌥⌘Enter confirms the input, secondary, with the JetBrains keymap"
    );
    assert_eq!(
        picker.read_with(cx, |picker, cx| picker.query(cx)),
        "ab",
        "⌥⌘Enter puts no line break in the picker input"
    );
}
