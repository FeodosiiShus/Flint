use std::ops::Range;

use gpui::{
    AppContext as _, ClipboardItem, Entity, Focusable as _, Modifiers, MouseButton, MouseDownEvent,
    Pixels, Point, TestAppContext, UpdateGlobal as _, VisualTestContext, point, px, size,
};
use project::{FakeFs, Project};
use settings::SettingsStore;
use terminal::{
    Terminal, TerminalBuilder,
    terminal_settings::{AlternateScroll, CursorShape},
};
use util::paths::PathStyle;
use workspace::{MultiWorkspace, Pane, SplitDirection, Workspace};

use crate::{
    TerminalView,
    terminal_panel::{TerminalPanel, new_terminal_pane},
};

const UNTOUCHED: &str = "untouched";
const PLACEMENTS: [Placement; 2] = [Placement::CenterTab, Placement::Dock];
const SMALL_SCROLLBACK: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Placement {
    CenterTab,
    Dock,
}

#[derive(Clone)]
struct Session {
    terminal: Entity<Terminal>,
    view: Entity<TerminalView>,
    pane: Entity<Pane>,
    placement: Placement,
}

struct Harness {
    workspace: Entity<Workspace>,
    panel: Entity<TerminalPanel>,
    cx: VisualTestContext,
}

fn numbered_lines(range: Range<usize>, separator: &str) -> String {
    range
        .map(|index| format!("line {index:03}"))
        .collect::<Vec<_>>()
        .join(separator)
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Modifiers::default()
    }
}

impl Harness {
    async fn new(cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(|cx| {
            let store = SettingsStore::test(cx);
            cx.set_global(store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
            crate::init(cx);
        });

        let fs = FakeFs::new(cx.executor());
        let project = Project::test(fs, [], cx).await;
        let window_handle =
            cx.add_window(|window, cx| MultiWorkspace::test_new(project, window, cx));
        let (workspace, panel) = window_handle
            .update(cx, |multi_workspace, window, cx| {
                let workspace = multi_workspace.workspace().clone();
                let panel = workspace.update(cx, |workspace, cx| {
                    let panel = cx.new(|cx| TerminalPanel::new(workspace, window, cx));
                    workspace.add_panel(panel.clone(), window, cx);
                    panel
                });
                (workspace, panel)
            })
            .expect("the workspace window is open");
        let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
        cx.update(|window, cx| {
            cx.bind_keys(
                settings::KeymapFile::load_asset_allow_partial_failure(
                    settings::DEFAULT_KEYMAP_PATH,
                    cx,
                )
                .expect("the shipped keymap loads"),
            );
            window.activate_window();
        });
        cx.run_until_parked();

        Self {
            workspace,
            panel,
            cx,
        }
    }

    fn primary_pane(&mut self, placement: Placement) -> Entity<Pane> {
        match placement {
            Placement::CenterTab => self
                .workspace
                .read_with(&self.cx, |workspace, _| workspace.active_pane().clone()),
            Placement::Dock => self
                .panel
                .read_with(&self.cx, |panel, _| panel.active_pane.clone()),
        }
    }

    fn open(&mut self, placement: Placement, output: &[u8]) -> Session {
        let pane = self.primary_pane(placement);
        self.open_in(pane, placement, None, output)
    }

    fn open_with_small_scrollback(&mut self, placement: Placement) -> Session {
        let pane = self.primary_pane(placement);
        self.open_in(pane, placement, Some(SMALL_SCROLLBACK), b"")
    }

    fn open_in(
        &mut self,
        pane: Entity<Pane>,
        placement: Placement,
        scrollback: Option<usize>,
        output: &[u8],
    ) -> Session {
        let (terminal, view) = self
            .workspace
            .update_in(&mut self.cx, |workspace, window, cx| {
                let terminal = cx.new(|cx| {
                    TerminalBuilder::new_display_only(
                        CursorShape::default(),
                        AlternateScroll::On,
                        scrollback,
                        0,
                        cx.background_executor(),
                        PathStyle::local(),
                    )
                    .subscribe(cx)
                });
                let view = cx.new(|cx| {
                    TerminalView::new(
                        terminal.clone(),
                        workspace.weak_handle(),
                        workspace.database_id(),
                        workspace.project().downgrade(),
                        window,
                        cx,
                    )
                });
                pane.update(cx, |pane, cx| {
                    pane.add_item(Box::new(view.clone()), true, true, None, window, cx)
                });
                (terminal, view)
            });
        if placement == Placement::Dock {
            self.workspace
                .update_in(&mut self.cx, |workspace, window, cx| {
                    workspace
                        .focus_panel::<TerminalPanel>(window, cx)
                        .expect("the terminal panel is docked");
                });
        }
        self.cx.run_until_parked();
        let session = Session {
            terminal,
            view,
            pane,
            placement,
        };
        self.focus(&session);
        self.write(&session, output);
        self.reset_clipboard();
        session
    }

    fn split_right(&mut self, session: &Session, output: &[u8]) -> Session {
        let pane = match session.placement {
            Placement::CenterTab => {
                self.workspace
                    .update_in(&mut self.cx, |workspace, window, cx| {
                        workspace.split_pane(
                            session.pane.clone(),
                            SplitDirection::Right,
                            window,
                            cx,
                        )
                    })
            }
            Placement::Dock => {
                let (workspace, project) = self.workspace.read_with(&self.cx, |workspace, _| {
                    (workspace.weak_handle(), workspace.project().clone())
                });
                let panel = self.panel.clone();
                self.cx.update(|window, cx| {
                    panel.update(cx, |panel, cx| {
                        let pane = new_terminal_pane(workspace, project, false, window, cx);
                        panel
                            .center
                            .split(&session.pane, &pane, SplitDirection::Right, cx);
                        cx.notify();
                        pane
                    })
                })
            }
        };
        self.open_in(pane, session.placement, None, output)
    }

    fn focus(&mut self, session: &Session) {
        self.cx.update(|window, cx| {
            window.focus(&session.view.focus_handle(cx), cx);
        });
        self.cx.run_until_parked();
    }

    fn activate_tab(&mut self, session: &Session) {
        session.pane.update_in(&mut self.cx, |pane, window, cx| {
            let index = pane
                .index_for_item(&session.view)
                .expect("the terminal is a tab of its pane");
            pane.activate_item(index, true, true, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn write(&mut self, session: &Session, output: &[u8]) {
        session.terminal.update(&mut self.cx, |terminal, cx| {
            terminal.write_output(output, cx)
        });
        self.cx.run_until_parked();
    }

    fn screen(&mut self, session: &Session) -> (usize, usize) {
        session.terminal.read_with(&self.cx, |terminal, _| {
            (
                terminal.last_content.columns,
                terminal.last_content.screen_lines,
            )
        })
    }

    fn display_offset(&mut self, session: &Session) -> usize {
        session
            .terminal
            .read_with(&self.cx, |terminal, _| terminal.last_content.display_offset)
    }

    fn scroll_to_top(&mut self, session: &Session) {
        session.terminal.update(&mut self.cx, |terminal, cx| {
            terminal.scroll_to_top();
            cx.notify();
        });
        self.cx.run_until_parked();
    }

    fn draw(&mut self) {
        self.cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        self.cx.run_until_parked();
    }

    fn at(&mut self, session: &Session, column: f32, row: f32) -> Point<Pixels> {
        self.draw();
        let bounds = session.terminal.read_with(&self.cx, |terminal, _| {
            terminal.last_content.terminal_bounds
        });
        bounds.bounds.origin + point(bounds.cell_width * column, bounds.line_height * row)
    }

    fn right_of(&mut self, session: &Session, row: f32) -> Point<Pixels> {
        let right = session.terminal.read_with(&self.cx, |terminal, _| {
            terminal.last_content.terminal_bounds.bounds.right()
        });
        point(right + px(100.), self.at(session, 0., row).y)
    }

    fn press(&mut self, position: Point<Pixels>, modifiers: Modifiers) {
        self.cx
            .simulate_mouse_down(position, MouseButton::Left, modifiers);
    }

    fn move_held(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_move(position, Some(MouseButton::Left), Modifiers::default());
    }

    fn release(&mut self, position: Point<Pixels>, modifiers: Modifiers) {
        self.cx
            .simulate_mouse_up(position, MouseButton::Left, modifiers);
    }

    fn multi_click_press(
        &mut self,
        position: Point<Pixels>,
        click_count: usize,
        modifiers: Modifiers,
    ) {
        self.cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count,
            first_mouse: false,
        });
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.press(from, Modifiers::default());
        self.move_held(to);
        self.release(to, Modifiers::default());
    }

    fn drag_cells(&mut self, session: &Session, from: (f32, f32), to: (f32, f32)) {
        let from = self.at(session, from.0, from.1);
        let to = self.at(session, to.0, to.1);
        self.drag(from, to);
    }

    fn shift_click(&mut self, position: Point<Pixels>) {
        self.press(position, shift());
        self.release(position, shift());
    }

    fn context_menu_copy(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
        self.cx
            .simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
        self.cx.run_until_parked();
        let item = self
            .cx
            .debug_bounds("MENU_ITEM-Copy")
            .expect("the context menu offers Copy");
        self.cx.simulate_click(item.center(), Modifiers::default());
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keystrokes: &str) {
        self.cx.simulate_keystrokes(keystrokes);
        self.cx.run_until_parked();
    }

    fn reset_clipboard(&mut self) {
        self.cx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(UNTOUCHED.to_string()))
        });
    }

    fn assert_clipboard(&mut self, expected: &str, placement: Placement) {
        let actual = self
            .cx
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(actual.as_deref(), Some(expected), "{placement:?}");
    }

    fn set_copy_on_select(&mut self, enabled: bool) {
        self.cx.update(|_, cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.terminal.get_or_insert_default().copy_on_select = Some(enabled);
                });
            });
        });
        self.cx.run_until_parked();
    }

    fn set_keep_selection_on_copy(&mut self, enabled: bool) {
        self.cx.update(|_, cx| {
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings
                        .terminal
                        .get_or_insert_default()
                        .keep_selection_on_copy = Some(enabled);
                });
            });
        });
        self.cx.run_until_parked();
    }

    fn resize_window(&mut self, width_change: f32, height_change: f32) {
        let viewport = self.cx.update(|window, _| window.viewport_size());
        self.cx.simulate_resize(size(
            viewport.width + px(width_change),
            viewport.height + px(height_change),
        ));
        self.cx.run_until_parked();
    }
}

#[gpui::test]
async fn a_drag_within_one_line_copies_exactly_the_dragged_cells_in_both_directions(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");

        harness.drag_cells(&session, (0.1, 0.5), (4.9, 0.5));
        harness.assert_clipboard("hello", placement);

        harness.drag_cells(&session, (10.9, 0.5), (6.1, 0.5));
        harness.assert_clipboard("world", placement);
    }
}

#[gpui::test]
async fn a_multi_line_drag_copies_the_same_text_forwards_and_backwards(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"alpha one\r\nbravo two\r\ncharlie three");

        harness.drag_cells(&session, (6.1, 0.5), (4.9, 2.5));
        harness.assert_clipboard("one\nbravo two\ncharl", placement);

        harness.reset_clipboard();
        harness.drag_cells(&session, (4.9, 2.5), (6.1, 0.5));
        harness.assert_clipboard("one\nbravo two\ncharl", placement);
    }
}

#[gpui::test]
async fn a_drag_released_outside_the_terminal_copies_up_to_its_edge(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");
        let start = harness.at(&session, 0.1, 0.5);
        let outside = harness.right_of(&session, 0.5);

        harness.drag(start, outside);

        harness.assert_clipboard("hello world", placement);
    }
}

#[gpui::test]
async fn dragging_above_the_terminal_scrolls_into_scrollback_and_copies_it(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, numbered_lines(0..300, "\r\n").as_bytes());
        let (_, rows) = harness.screen(&session);
        let start = harness.at(&session, 7.9, 2.5);

        harness.press(start, Modifiers::default());
        for _ in 0..4 {
            let above = harness.at(&session, 0.1, -3.5);
            harness.move_held(above);
        }
        assert_eq!(harness.display_offset(&session), 12, "{placement:?}");
        let above = harness.at(&session, 0.1, -3.5);
        harness.release(above, Modifiers::default());

        let top = 300 - rows;
        harness.assert_clipboard(&numbered_lines(top - 12..top + 3, "\n"), placement);
    }
}

#[gpui::test]
async fn dragging_below_a_scrolled_back_terminal_scrolls_down_and_copies(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, numbered_lines(0..300, "\r\n").as_bytes());
        let (_, rows) = harness.screen(&session);
        harness.scroll_to_top(&session);
        let start = harness.at(&session, 0.1, 0.5);

        harness.press(start, Modifiers::default());
        for _ in 0..3 {
            let below = harness.at(&session, 7.9, rows as f32 + 3.5);
            harness.move_held(below);
        }
        let below = harness.at(&session, 7.9, rows as f32 + 3.5);
        harness.release(below, Modifiers::default());

        harness.assert_clipboard(&numbered_lines(0..rows + 6, "\n"), placement);
    }
}

#[gpui::test]
async fn a_selection_made_while_scrolled_back_is_not_moved_by_arriving_output(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, numbered_lines(0..300, "\r\n").as_bytes());
        harness.scroll_to_top(&session);

        harness.drag_cells(&session, (0.1, 1.5), (7.9, 1.5));
        harness.assert_clipboard("line 001", placement);
        harness.write(&session, b"\r\nmore output\r\neven more");
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard("line 001", placement);

        harness.reset_clipboard();
        let start = harness.at(&session, 0.1, 2.5);
        let end = harness.at(&session, 7.9, 2.5);
        harness.press(start, Modifiers::default());
        harness.move_held(end);
        harness.write(&session, b"\r\nstill streaming");
        harness.release(end, Modifiers::default());
        harness.assert_clipboard("line 002", placement);
    }
}

#[gpui::test]
async fn soft_wrapped_rows_are_joined_and_hard_line_breaks_are_kept(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"");
        let (columns, _) = harness.screen(&session);
        let long_line = format!("{}bcd", "a".repeat(columns));
        harness.write(&session, format!("{long_line}\r\nhard").as_bytes());

        harness.drag_cells(&session, (0.1, 0.5), (3.9, 2.5));
        harness.assert_clipboard(&format!("{long_line}\nhard"), placement);

        let wrapped_row = harness.at(&session, 1.5, 1.5);
        harness.multi_click_press(wrapped_row, 3, Modifiers::default());
        harness.release(wrapped_row, Modifiers::default());
        harness.assert_clipboard(&format!("{long_line}\n"), placement);
    }
}

#[gpui::test]
async fn trailing_blanks_are_not_copied(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"ab      \r\ncd      \r\nef      ");

        harness.drag_cells(&session, (0.1, 0.5), (6.9, 2.5));
        harness.assert_clipboard("ab\ncd\nef", placement);

        harness.drag_cells(&session, (0.1, 1.5), (20.9, 1.5));
        harness.assert_clipboard("cd", placement);
    }
}

#[gpui::test]
async fn wide_characters_and_emoji_are_copied_whole(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, "漢字 ok\r\n🦀 crab".as_bytes());

        harness.drag_cells(&session, (0.1, 0.5), (6.9, 0.5));
        harness.assert_clipboard("漢字 ok", placement);

        harness.drag_cells(&session, (1.1, 0.5), (3.9, 0.5));
        harness.assert_clipboard("漢字", placement);

        harness.drag_cells(&session, (0.1, 1.5), (6.9, 1.5));
        harness.assert_clipboard("🦀 crab", placement);
    }
}

#[gpui::test]
async fn tabs_are_copied_as_tabs(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"a\tb");

        harness.drag_cells(&session, (0.1, 0.5), (8.9, 0.5));

        harness.assert_clipboard("a\tb", placement);
    }
}

#[gpui::test]
async fn box_drawing_is_copied_and_its_bars_separate_words(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, "┌──┐\r\n│hi│\r\n└──┘".as_bytes());

        harness.drag_cells(&session, (0.1, 0.5), (3.9, 2.5));
        harness.assert_clipboard("┌──┐\n│hi│\n└──┘", placement);

        let inside = harness.at(&session, 1.5, 1.5);
        harness.multi_click_press(inside, 2, Modifiers::default());
        harness.release(inside, Modifiers::default());
        harness.assert_clipboard("hi", placement);
    }
}

#[gpui::test]
async fn a_double_click_copies_the_word_and_dragging_extends_by_words(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"alpha bravo charlie");
        let inside_bravo = harness.at(&session, 8.5, 0.5);
        let inside_charlie = harness.at(&session, 14.5, 0.5);
        let inside_alpha = harness.at(&session, 1.5, 0.5);

        harness.multi_click_press(inside_bravo, 2, Modifiers::default());
        harness.release(inside_bravo, Modifiers::default());
        harness.assert_clipboard("bravo", placement);

        harness.multi_click_press(inside_bravo, 2, Modifiers::default());
        harness.move_held(inside_charlie);
        harness.release(inside_charlie, Modifiers::default());
        harness.assert_clipboard("bravo charlie", placement);

        harness.multi_click_press(inside_bravo, 2, Modifiers::default());
        harness.move_held(inside_alpha);
        harness.release(inside_alpha, Modifiers::default());
        harness.assert_clipboard("alpha bravo", placement);
    }
}

#[gpui::test]
async fn a_triple_click_copies_the_line_and_dragging_extends_by_lines(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"one two\r\nthree\r\nfour");
        let first_row = harness.at(&session, 1.5, 0.5);
        let second_row = harness.at(&session, 1.5, 1.5);

        harness.multi_click_press(first_row, 3, Modifiers::default());
        harness.release(first_row, Modifiers::default());
        harness.assert_clipboard("one two\n", placement);

        harness.multi_click_press(first_row, 3, Modifiers::default());
        harness.move_held(second_row);
        harness.release(second_row, Modifiers::default());
        harness.assert_clipboard("one two\nthree\n", placement);
    }
}

#[gpui::test]
async fn a_shift_click_extends_and_shrinks_the_selection_from_its_start(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");
        harness.drag_cells(&session, (0.1, 0.5), (4.9, 0.5));

        let end_of_world = harness.at(&session, 10.9, 0.5);
        harness.shift_click(end_of_world);
        harness.assert_clipboard("hello world", placement);

        let inside_hello = harness.at(&session, 3.9, 0.5);
        harness.shift_click(inside_hello);
        harness.assert_clipboard("hell", placement);
    }
}

#[gpui::test]
async fn the_alternate_screen_is_copyable_and_leaving_it_drops_the_selection(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"shell history");
        harness.write(&session, b"\x1b[?1049h\x1b[Hfull screen app");

        harness.drag_cells(&session, (0.1, 0.5), (10.9, 0.5));
        harness.assert_clipboard("full screen", placement);

        harness.write(&session, b"\x1b[?1049l");
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard(UNTOUCHED, placement);
    }
}

#[gpui::test]
async fn a_mouse_reporting_app_receives_a_plain_drag_and_the_clipboard_is_left_alone(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"\x1b[?1002h\x1b[?1006hhello world");
        session
            .terminal
            .update(&mut harness.cx, |terminal, _| terminal.take_pty_write_log());

        harness.drag_cells(&session, (0.1, 0.5), (4.9, 0.5));

        let reports = session
            .terminal
            .update(&mut harness.cx, |terminal, _| terminal.take_pty_write_log());
        assert_eq!(
            reports,
            vec![
                b"\x1b[<0;1;1M".to_vec(),
                b"\x1b[<32;5;1M".to_vec(),
                b"\x1b[<0;5;1m".to_vec(),
            ],
            "{placement:?}"
        );
        harness.assert_clipboard(UNTOUCHED, placement);
    }
}

#[gpui::test]
async fn a_shift_double_click_copies_a_word_from_a_mouse_reporting_app(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"\x1b[?1002h\x1b[?1006hhello world");
        session
            .terminal
            .update(&mut harness.cx, |terminal, _| terminal.take_pty_write_log());
        let inside_hello = harness.at(&session, 1.5, 0.5);

        harness.multi_click_press(inside_hello, 2, shift());
        harness.release(inside_hello, shift());

        harness.assert_clipboard("hello", placement);
        let reports = session
            .terminal
            .update(&mut harness.cx, |terminal, _| terminal.take_pty_write_log());
        assert!(reports.is_empty(), "{placement:?}: {reports:?}");
    }
}

#[gpui::test]
async fn with_copy_on_select_off_only_cmd_c_writes_the_clipboard(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    harness.set_copy_on_select(false);
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");

        harness.drag_cells(&session, (0.1, 0.5), (4.9, 0.5));
        harness.assert_clipboard(UNTOUCHED, placement);

        harness.keys("cmd-c");
        harness.assert_clipboard("hello", placement);
    }
}

#[gpui::test]
async fn with_keep_selection_on_copy_off_cmd_c_copies_once_and_clears_the_selection(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    harness.set_keep_selection_on_copy(false);
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");
        harness.drag_cells(&session, (0.1, 0.5), (4.9, 0.5));
        harness.assert_clipboard("hello", placement);

        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard("hello", placement);

        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard(UNTOUCHED, placement);
    }
}

#[gpui::test]
async fn cmd_c_without_a_selection_leaves_the_clipboard_alone(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");

        harness.keys("cmd-c");
        harness.assert_clipboard(UNTOUCHED, placement);

        let position = harness.at(&session, 2.5, 0.5);
        harness.press(position, Modifiers::default());
        harness.release(position, Modifiers::default());
        harness.keys("cmd-c");
        harness.assert_clipboard(UNTOUCHED, placement);
    }
}

#[gpui::test]
async fn context_menu_copy_takes_the_selection_or_else_the_word_under_the_pointer(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");
        let inside_world = harness.at(&session, 8.5, 0.5);

        harness.context_menu_copy(inside_world);
        harness.assert_clipboard("world", placement);

        harness.drag_cells(&session, (0.1, 0.5), (4.9, 0.5));
        harness.reset_clipboard();
        harness.context_menu_copy(inside_world);
        harness.assert_clipboard("hello", placement);

        let blank = harness.at(&session, 2.5, 3.5);
        harness.press(blank, Modifiers::default());
        harness.release(blank, Modifiers::default());
        harness.reset_clipboard();
        harness.context_menu_copy(blank);
        harness.assert_clipboard(UNTOUCHED, placement);
    }
}

#[gpui::test]
async fn a_blank_selection_does_not_stop_context_menu_copy_taking_the_next_word(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");
        let blank = harness.at(&session, 2.5, 3.5);
        let inside_world = harness.at(&session, 8.5, 0.5);
        let inside_hello = harness.at(&session, 1.5, 0.5);

        harness.context_menu_copy(blank);
        harness.assert_clipboard(UNTOUCHED, placement);
        harness.context_menu_copy(inside_world);
        harness.assert_clipboard("world", placement);

        harness.multi_click_press(blank, 2, Modifiers::default());
        harness.release(blank, Modifiers::default());
        harness.context_menu_copy(inside_hello);
        harness.assert_clipboard("hello", placement);
    }
}

#[gpui::test]
async fn select_all_then_copy_takes_the_scrollback_and_the_screen(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"");
        let (_, rows) = harness.screen(&session);
        harness.write(&session, numbered_lines(0..rows + 5, "\r\n").as_bytes());

        harness.keys("cmd-a");
        harness.keys("cmd-c");

        harness.assert_clipboard(&numbered_lines(0..rows + 5, "\n"), placement);
    }
}

#[gpui::test]
async fn a_drag_in_one_tab_never_copies_from_the_other(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let first = harness.open(placement, b"alpha one");
        let second = harness.open(placement, b"bravo two");

        harness.activate_tab(&first);
        harness.drag_cells(&first, (0.1, 0.5), (4.9, 0.5));
        harness.assert_clipboard("alpha", placement);

        harness.activate_tab(&second);
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard(UNTOUCHED, placement);
        harness.drag_cells(&second, (0.1, 0.5), (4.9, 0.5));
        harness.assert_clipboard("bravo", placement);

        harness.activate_tab(&first);
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard("alpha", placement);
    }
}

#[gpui::test]
async fn a_drag_across_splits_copies_only_from_the_terminal_it_started_in(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let left = harness.open(placement, b"");
        let right = harness.split_right(&left, b"bravo two");
        harness.write(&left, b"alpha one");

        harness.focus(&left);
        let start = harness.at(&left, 0.1, 0.5);
        let inside_right = harness.at(&right, 3.9, 0.5);
        harness.drag(start, inside_right);
        harness.assert_clipboard("alpha one", placement);
        right.terminal.read_with(&harness.cx, |terminal, _| {
            assert_eq!(terminal.last_content.selection, None, "{placement:?}");
        });

        harness.reset_clipboard();
        harness.release(inside_right, Modifiers::default());
        harness.assert_clipboard(UNTOUCHED, placement);

        harness.focus(&right);
        harness.drag_cells(&right, (0.1, 0.5), (4.9, 0.5));
        harness.assert_clipboard("bravo", placement);

        harness.focus(&left);
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard("alpha one", placement);
    }
}

#[gpui::test]
async fn switching_tabs_during_a_drag_never_copies_either_terminal(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let first = harness.open(placement, b"alpha one");
        let second = harness.open(placement, b"bravo two");
        harness.activate_tab(&first);
        let start = harness.at(&first, 0.1, 0.5);
        let end = harness.at(&first, 4.9, 0.5);

        harness.press(start, Modifiers::default());
        harness.move_held(end);
        harness.activate_tab(&second);
        harness.release(end, Modifiers::default());
        harness.assert_clipboard(UNTOUCHED, placement);

        harness.activate_tab(&first);
        harness
            .cx
            .simulate_mouse_move(start, None, Modifiers::default());
        harness.release(start, Modifiers::default());
        harness.assert_clipboard(UNTOUCHED, placement);
    }
}

#[gpui::test]
async fn a_height_change_keeps_the_selection_during_and_after_a_drag(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");
        let (columns, rows) = harness.screen(&session);
        let start = harness.at(&session, 0.1, 0.5);

        harness.press(start, Modifiers::default());
        let middle = harness.at(&session, 2.9, 0.5);
        harness.move_held(middle);
        harness.resize_window(0., -200.);
        let end = harness.at(&session, 4.9, 0.5);
        harness.move_held(end);
        harness.release(end, Modifiers::default());
        harness.assert_clipboard("hello", placement);

        harness.resize_window(0., 200.);
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard("hello", placement);

        let (columns_after, rows_after) = harness.screen(&session);
        assert_eq!(
            (columns_after, rows_after),
            (columns, rows),
            "{placement:?}"
        );
    }
}

#[gpui::test]
async fn a_width_change_drops_the_selection_instead_of_copying_reflowed_cells(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");
        let (columns, _) = harness.screen(&session);
        harness.drag_cells(&session, (0.1, 0.5), (4.9, 0.5));
        harness.assert_clipboard("hello", placement);

        harness.resize_window(-300., 0.);
        assert!(harness.screen(&session).0 < columns, "{placement:?}");
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard(UNTOUCHED, placement);

        let start = harness.at(&session, 0.1, 0.5);
        harness.press(start, Modifiers::default());
        let middle = harness.at(&session, 2.9, 0.5);
        harness.move_held(middle);
        harness.resize_window(300., 0.);
        let end = harness.at(&session, 4.9, 0.5);
        harness.move_held(end);
        harness.release(end, Modifiers::default());
        harness.assert_clipboard(UNTOUCHED, placement);
    }
}

#[gpui::test]
async fn a_drag_still_copies_when_the_window_loses_focus(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"hello world");
        let start = harness.at(&session, 0.1, 0.5);
        let end = harness.at(&session, 4.9, 0.5);

        harness.press(start, Modifiers::default());
        harness.move_held(end);
        harness.cx.deactivate_window();
        harness.release(end, Modifiers::default());
        harness.assert_clipboard("hello", placement);

        harness.cx.update(|window, _| window.activate_window());
        harness.cx.run_until_parked();
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard("hello", placement);
    }
}

#[gpui::test]
async fn a_selection_survives_an_agent_redrawing_its_status_lines(cx: &mut TestAppContext) {
    const REDRAW: &[u8] = b"\x1b[2;1H\x1b[2Kspinner\r\n\x1b[2K> prompt";
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"transcript line\r\nspinner\r\n> prompt");

        harness.drag_cells(&session, (0.1, 0.5), (9.9, 0.5));
        harness.assert_clipboard("transcript", placement);
        harness.write(&session, REDRAW);
        harness.reset_clipboard();
        harness.keys("cmd-c");
        harness.assert_clipboard("transcript", placement);

        harness.reset_clipboard();
        let start = harness.at(&session, 0.1, 0.5);
        let end = harness.at(&session, 6.9, 1.5);
        harness.press(start, Modifiers::default());
        harness.move_held(end);
        harness.write(&session, REDRAW);
        harness.release(end, Modifiers::default());
        harness.assert_clipboard("transcript line\nspinner", placement);
    }
}

fn fill_and_drag_line_023(harness: &mut Harness, session: &Session) -> Point<Pixels> {
    let (_, rows) = harness.screen(session);
    harness.write(session, numbered_lines(0..rows + 20, "\r\n").as_bytes());
    let start = harness.at(session, 0.1, 3.5);
    let end = harness.at(session, 7.9, 3.5);
    harness.press(start, Modifiers::default());
    harness.move_held(end);
    end
}

#[gpui::test]
async fn a_redraw_after_a_scroll_in_a_full_scrollback_copies_the_dragged_line(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open_with_small_scrollback(placement);
        let end = fill_and_drag_line_023(&mut harness, &session);

        harness.write(&session, b"\r\nmore 1\r\nmore 2\x1b[2;1H\x1b[2Kline 023");
        harness.release(end, Modifiers::default());

        harness.assert_clipboard("line 023", placement);
    }
}

#[gpui::test]
async fn a_redraw_without_a_scroll_in_a_full_scrollback_keeps_the_drag(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open_with_small_scrollback(placement);
        let end = fill_and_drag_line_023(&mut harness, &session);

        harness.write(&session, b"\x1b[4;1H\x1b[2Kline 023");
        harness.release(end, Modifiers::default());

        harness.assert_clipboard("line 023", placement);
    }
}

#[gpui::test]
async fn a_redraw_that_clears_the_scrollback_never_copies_other_lines(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open_with_small_scrollback(placement);
        let end = fill_and_drag_line_023(&mut harness, &session);

        harness.write(&session, b"\x1b[3J\x1b[4;1H\x1b[2Kline 023");
        harness.release(end, Modifiers::default());

        harness.assert_clipboard(UNTOUCHED, placement);
    }
}

#[gpui::test]
async fn a_redraw_after_the_first_scroll_into_scrollback_follows_the_dragged_line(
    cx: &mut TestAppContext,
) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, b"");
        let (_, rows) = harness.screen(&session);
        harness.write(&session, numbered_lines(0..rows, "\r\n").as_bytes());
        let start = harness.at(&session, 0.1, 4.5);
        let end = harness.at(&session, 7.9, 4.5);
        harness.press(start, Modifiers::default());
        harness.move_held(end);

        harness.write(&session, b"\r\nmore 1\r\nmore 2\x1b[3;1H\x1b[2Kline 004");
        harness.release(end, Modifiers::default());

        harness.assert_clipboard("line 004", placement);
    }
}

#[gpui::test]
async fn pasting_a_copied_selection_sends_the_same_text_back(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    for placement in PLACEMENTS {
        let session = harness.open(placement, "naïve 漢字\r\nsecond line".as_bytes());
        harness.drag_cells(&session, (0.1, 0.5), (10.9, 1.5));
        harness.assert_clipboard("naïve 漢字\nsecond line", placement);
        session
            .terminal
            .update(&mut harness.cx, |terminal, _| terminal.take_input_log());

        harness.keys("cmd-v");
        let input = session
            .terminal
            .update(&mut harness.cx, |terminal, _| terminal.take_input_log());
        assert_eq!(
            input,
            vec!["naïve 漢字\rsecond line".as_bytes().to_vec()],
            "{placement:?}"
        );

        harness.write(&session, b"\x1b[?2004h");
        harness.keys("cmd-v");
        let input = session
            .terminal
            .update(&mut harness.cx, |terminal, _| terminal.take_input_log());
        assert_eq!(
            input,
            vec![
                "\x1b[200~naïve 漢字\nsecond line\x1b[201~"
                    .as_bytes()
                    .to_vec()
            ],
            "{placement:?}"
        );
    }
}

#[gpui::test]
async fn a_clicked_address_that_connects_is_not_opened(cx: &mut TestAppContext) {
    let mut harness = Harness::new(cx).await;
    let session = harness.open(Placement::CenterTab, b"");
    session.terminal.update(&mut harness.cx, |_, cx| {
        cx.emit(terminal::Event::Open(terminal::MaybeNavigationTarget::Url(
            "smb://host/share".into(),
        )));
    });
    harness.cx.run_until_parked();
    assert_eq!(harness.cx.opened_url(), None);
    assert!(harness.cx.has_pending_prompt(), "the user is told");
}
