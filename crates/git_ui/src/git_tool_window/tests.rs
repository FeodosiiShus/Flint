use std::path::Path;
use std::sync::Arc;

use git::console::{GitConsoleChunk, GitConsoleContentType, GitConsoleLine};
use gpui::{
    Context, Entity, Modifiers, ParentElement, Render, SharedString, Styled, TestAppContext,
    VisualContext as _, VisualTestContext, Window, div, px,
};
use project::{FakeFs, Project};
use serde_json::json;
use settings::SettingsStore;
use util::path;
use workspace::MultiWorkspace;

use super::console::{console_color, console_document, kept_lines_start, line_length};
use super::content_tabs::{
    CONSOLE_TAB_ORDER_WEIGHT, ContentTabKey, ContentTabs, TabSlot, layout_tab_strip,
    order_weight_for_tab_name,
};
use super::header::{TabMenuCommand, TabMenuItem, tab_menu_items, tab_width};
use super::persistence::{self, PersistedLogTab, PersistedTabs, restore_plan, uuid_from_random};
use super::*;

fn log_key(id: &str) -> ContentTabKey {
    ContentTabKey::Log(SharedString::from(id.to_string()))
}

fn main_key() -> ContentTabKey {
    log_key(MAIN_LOG_TAB_ID)
}

fn console_line(text: &str, content_type: GitConsoleContentType) -> GitConsoleLine {
    GitConsoleLine::new(vec![GitConsoleChunk {
        text: SharedString::from(text.to_string()),
        content_type,
    }])
    .expect("non-blank console line")
}

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        cx.set_global(db::AppDatabase::test_new());
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        editor::init(cx);
        crate::init(cx);
    });
}

async fn tool_window_for_repository(
    cx: &mut TestAppContext,
) -> (Arc<FakeFs>, Entity<GitToolWindow>, VisualTestContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.background_executor.clone());
    fs.insert_tree(
        path!("/project"),
        json!({ ".git": {}, "file.txt": "content" }),
    )
    .await;
    let project = Project::test(fs.clone(), [Path::new(path!("/project"))], cx).await;
    let window_handle =
        cx.add_window(|window, cx| MultiWorkspace::test_new(project.clone(), window, cx));
    let workspace = window_handle
        .read_with(cx, |multi_workspace, _| multi_workspace.workspace().clone())
        .expect("the window has a workspace");
    let mut cx = VisualTestContext::from_window(window_handle.into(), cx);
    cx.run_until_parked();
    let tool_window = workspace.update_in(&mut cx, |workspace, window, cx| {
        let workspace_handle = workspace.weak_handle();
        let project = workspace.project().clone();
        cx.new(|cx| GitToolWindow::new(workspace_handle, project, window, cx))
    });
    cx.run_until_parked();
    (fs, tool_window, cx)
}

fn push_console_line(fs: &FakeFs, text: &str, content_type: GitConsoleContentType) {
    let sink = fs
        .with_git_state(Path::new(path!("/project/.git")), false, |state| {
            state.console.clone()
        })
        .expect("the fake repository exists")
        .expect("the git store installed its console sink");
    sink.push(console_line(text, content_type));
}

fn tab_keys(tool_window: &Entity<GitToolWindow>, cx: &VisualTestContext) -> Vec<ContentTabKey> {
    tool_window.read_with(cx, |tool_window, _| {
        tool_window.tabs.keys().cloned().collect()
    })
}

fn selected_key(
    tool_window: &Entity<GitToolWindow>,
    cx: &VisualTestContext,
) -> Option<ContentTabKey> {
    tool_window.read_with(cx, |tool_window, _| tool_window.tabs.selected().cloned())
}

#[test]
fn console_tab_is_placed_by_weight_like_changes_view_content_manager() {
    let mut tabs = ContentTabs::default();
    tabs.append(main_key(), order_weight_for_tab_name("Log"));
    tabs.append(log_key("filtered"), order_weight_for_tab_name("Log: HEAD"));
    tabs.insert_by_weight(ContentTabKey::Console, CONSOLE_TAB_ORDER_WEIGHT);
    assert_eq!(
        tabs.keys().cloned().collect::<Vec<_>>(),
        vec![main_key(), ContentTabKey::Console, log_key("filtered")],
        "a tab named 'Log: HEAD' weighs OTHER (100), so the console (60) goes before it"
    );

    let mut tabs = ContentTabs::default();
    tabs.append(main_key(), order_weight_for_tab_name("Log"));
    tabs.append(log_key("plain"), order_weight_for_tab_name("Log"));
    tabs.insert_by_weight(ContentTabKey::Console, CONSOLE_TAB_ORDER_WEIGHT);
    assert_eq!(
        tabs.keys().cloned().collect::<Vec<_>>(),
        vec![main_key(), log_key("plain"), ContentTabKey::Console],
        "a filterless extra tab keeps the VCS_LOG weight (50) and stays before the console"
    );
}

fn tabs_of(ids: &[&str]) -> ContentTabs {
    let mut tabs = ContentTabs::default();
    for id in ids {
        tabs.append(log_key(id), 50);
    }
    tabs
}

#[test]
fn a_tab_is_added_once_and_stays_where_it_was_appended() {
    let mut tabs = ContentTabs::default();
    tabs.append(log_key("heavy"), 100);
    tabs.append(log_key("light"), 1);
    tabs.append(log_key("heavy"), 1);
    tabs.insert_by_weight(log_key("light"), 100);
    assert_eq!(
        tabs.keys().cloned().collect::<Vec<_>>(),
        vec![log_key("heavy"), log_key("light")]
    );
}

#[test]
fn selecting_keeps_a_history_with_the_latest_tab_first() {
    let mut tabs = tabs_of(&["a", "b"]);
    assert!(!tabs.select(&log_key("missing")));
    assert_eq!(tabs.selected(), None);
    assert!(tabs.select(&log_key("a")));
    assert!(tabs.select(&log_key("b")));
    assert!(tabs.select(&log_key("a")));
    assert!(!tabs.select(&log_key("a")), "nothing changes");
    assert_eq!(
        tabs.selection_history().to_vec(),
        vec![log_key("a"), log_key("b")]
    );
}

#[test]
fn removing_a_tab_without_older_selections_selects_its_neighbour() {
    let cases: &[(&[&str], Option<&str>, &str, Option<&str>)] = &[
        (&["a", "b", "c"], Some("b"), "b", Some("a")),
        (&["a", "b"], Some("a"), "a", Some("b")),
        (&["a"], Some("a"), "a", None),
        (&["a"], None, "a", None),
        (&["a", "b", "c"], Some("c"), "a", Some("c")),
        (&["a", "b", "c"], Some("b"), "c", Some("b")),
    ];
    for (ids, selected, removed, expected) in cases {
        let mut tabs = tabs_of(ids);
        if let Some(selected) = selected {
            tabs.select(&log_key(selected));
        }
        let case = format!("{ids:?}, selected {selected:?}, removed {removed:?}");
        assert!(tabs.remove(&log_key(removed)), "{case}");
        assert_eq!(tabs.selected(), expected.map(log_key).as_ref(), "{case}");
    }
}

#[test]
fn next_and_previous_tab_follow_the_strip_order() {
    let cases = [
        (None, "a", "c"),
        (Some("a"), "b", "c"),
        (Some("b"), "c", "a"),
        (Some("c"), "a", "b"),
    ];
    for (selected, next, previous) in cases {
        let mut tabs = tabs_of(&["a", "b", "c"]);
        if let Some(selected) = selected {
            tabs.select(&log_key(selected));
        }
        assert_eq!(tabs.next_key(), Some(log_key(next)), "from {selected:?}");
        assert_eq!(
            tabs.previous_key(),
            Some(log_key(previous)),
            "from {selected:?}"
        );
    }
}

#[test]
fn removing_the_selected_tab_selects_the_most_recently_selected_one() {
    let mut tabs = ContentTabs::default();
    tabs.append(main_key(), 50);
    tabs.append(log_key("second"), 100);
    tabs.append(log_key("third"), 100);
    tabs.select(&main_key());
    tabs.select(&log_key("third"));
    tabs.select(&log_key("second"));

    assert!(tabs.remove(&log_key("second")));
    assert_eq!(
        tabs.selected(),
        Some(&log_key("third")),
        "ContentManagerImpl.doRemoveContent selects the head of the selection history"
    );
    assert!(tabs.remove(&log_key("third")));
    assert_eq!(tabs.selected(), Some(&main_key()));
    assert!(!tabs.remove(&log_key("third")), "removing twice is a no-op");
}

#[test]
fn next_and_previous_tab_wrap_around() {
    let mut tabs = ContentTabs::default();
    tabs.append(main_key(), 50);
    assert_eq!(tabs.next_key(), None, "navigation needs more than one tab");
    tabs.append(ContentTabKey::Console, 60);
    tabs.select(&main_key());
    assert_eq!(tabs.next_key(), Some(ContentTabKey::Console));
    assert_eq!(tabs.previous_key(), Some(ContentTabKey::Console));
    tabs.select(&ContentTabKey::Console);
    assert_eq!(tabs.next_key(), Some(main_key()));
}

#[test]
fn tab_menu_lists_the_intellij_content_actions_and_shows_their_shortcuts() {
    let several_tabs = TabMenuState {
        closeable: true,
        can_close_all: true,
        can_close_others: true,
        can_navigate: true,
    };
    let command =
        |command: TabMenuCommand, enabled: bool| TabMenuItem::Command { command, enabled };
    assert_eq!(
        tab_menu_items(&several_tabs),
        vec![
            command(TabMenuCommand::CloseTab, true),
            command(TabMenuCommand::CloseAllTabs, true),
            command(TabMenuCommand::CloseOtherTabs, true),
            TabMenuItem::Separator,
            command(TabMenuCommand::SelectNextTab, true),
            command(TabMenuCommand::SelectPreviousTab, true),
            command(TabMenuCommand::ShowListOfTabs, true),
        ]
    );
    assert_eq!(TabMenuCommand::ShowListOfTabs.label(), "Show List of Tabs");

    for (can_close_all, can_close_others) in [(true, false), (false, true)] {
        let items = tab_menu_items(&TabMenuState {
            closeable: false,
            can_close_all,
            can_close_others,
            can_navigate: false,
        });
        assert!(items.contains(&command(TabMenuCommand::CloseAllTabs, can_close_all)));
        assert!(items.contains(&command(TabMenuCommand::CloseOtherTabs, can_close_others)));
    }

    let single_tab = TabMenuState {
        closeable: false,
        can_close_all: false,
        can_close_others: false,
        can_navigate: false,
    };
    assert_eq!(
        tab_menu_items(&single_tab),
        vec![
            command(TabMenuCommand::CloseAllTabs, false),
            command(TabMenuCommand::CloseOtherTabs, false),
            TabMenuItem::Separator,
            command(TabMenuCommand::SelectNextTab, false),
            command(TabMenuCommand::SelectPreviousTab, false),
        ],
        "IntelliJ's ShowContent is hidden with a single tab"
    );

    let shortcut_of = |command: TabMenuCommand| command.shortcut_action();
    assert!(
        shortcut_of(TabMenuCommand::CloseTab)
            .is_some_and(|action| action.partial_eq(&CloseActiveTab))
    );
    assert!(
        shortcut_of(TabMenuCommand::SelectNextTab)
            .is_some_and(|action| action.partial_eq(&SelectNextTab))
    );
    assert!(
        shortcut_of(TabMenuCommand::SelectPreviousTab)
            .is_some_and(|action| action.partial_eq(&SelectPreviousTab))
    );
    assert!(
        shortcut_of(TabMenuCommand::ShowListOfTabs)
            .is_some_and(|action| action.partial_eq(&ShowListOfTabs))
    );
    assert!(shortcut_of(TabMenuCommand::CloseAllTabs).is_none());
    assert!(shortcut_of(TabMenuCommand::CloseOtherTabs).is_none());
}

#[gpui::test]
fn jetbrains_keymap_shows_the_list_of_tabs_on_ctrl_shift_down(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/macos/jetbrains.json",
            cx,
        )
        .expect("the JetBrains keymap loads");
        let binding = bindings
            .iter()
            .find(|binding| binding.action().partial_eq(&ShowListOfTabs))
            .expect("Show List of Tabs has a binding");
        let keystrokes: Vec<String> = binding
            .keystrokes()
            .iter()
            .map(|keystroke| keystroke.unparse())
            .collect();
        assert_eq!(keystrokes, vec!["ctrl-shift-down".to_string()]);
        assert_eq!(
            binding
                .predicate()
                .map(|predicate| predicate.to_string())
                .as_deref(),
            Some("GitToolWindow")
        );
    });
}

#[gpui::test]
fn the_tab_menu_shows_the_first_intellij_shortcut_of_each_tab_action(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let bindings = settings::KeymapFile::load_asset_allow_partial_failure(
            "keymaps/macos/jetbrains.json",
            cx,
        )
        .expect("the JetBrains keymap loads");
        let shown_shortcut = |action: &dyn gpui::Action| {
            bindings
                .iter()
                .rev()
                .find(|binding| binding.action().partial_eq(action))
                .map(|binding| {
                    binding
                        .keystrokes()
                        .iter()
                        .map(|keystroke| keystroke.unparse())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
        };
        assert_eq!(
            shown_shortcut(&SelectPreviousTab).as_deref(),
            Some(platform_keystroke("cmd-{").as_str()),
            "IntelliJ's PreviousTab lists ⇧⌘[ before ⌃←"
        );
        assert_eq!(
            shown_shortcut(&SelectNextTab).as_deref(),
            Some(platform_keystroke("cmd-}").as_str()),
            "IntelliJ's NextTab lists ⇧⌘] before ⌃→"
        );
        assert_eq!(
            shown_shortcut(&CloseActiveTab).as_deref(),
            Some("ctrl-shift-f4"),
            "IntelliJ's CloseActiveTab is ⌃⇧F4; ⌘W is CloseContent"
        );
    });
}

#[test]
fn tab_strip_drops_non_selected_tabs_from_the_edges_and_squeezes_the_last_one() {
    let widths = [px(100.), px(100.), px(100.)];
    let layout = layout_tab_strip(&widths, Some(1), Some(px(400.)), px(44.));
    assert_eq!(layout.slots, vec![TabSlot::Full; 3]);
    assert!(!layout.has_dropped_tabs);

    let layout = layout_tab_strip(&widths, Some(1), Some(px(243.)), px(44.));
    assert_eq!(
        layout.slots,
        vec![TabSlot::Hidden, TabSlot::Full, TabSlot::Squeezed(px(99.))],
        "the first non-selected tab is dropped, the last visible one is squeezed to the remaining width"
    );
    assert!(layout.has_dropped_tabs);
    assert_eq!(layout.hidden_indices(), vec![0]);

    let layout = layout_tab_strip(&widths, Some(0), None, px(44.));
    assert_eq!(
        layout.slots,
        vec![TabSlot::Full; 3],
        "unmeasured strips show every tab"
    );
}

#[test]
fn a_narrow_tab_strip_hides_and_squeezes_tabs() {
    use TabSlot::{Full, Hidden, Squeezed};
    let cases: &[(&[f32], usize, f32, f32, &[TabSlot])] = &[
        (&[], 0, 100., 20., &[]),
        (&[100., 100.], 0, 221., 20., &[Full, Full]),
        // A tab that fits exactly counts as not fitting.
        (&[100.], 0, 100., 0., &[Squeezed(px(100.))]),
        (&[100.], 0, 80., 10., &[Squeezed(px(70.))]),
        (&[200.], 0, 30., 50., &[Squeezed(px(0.))]),
        (&[100., 50.], 0, 150., 0., &[Full, Squeezed(px(50.))]),
        (&[100., 50., 60.], 0, 130., 10., &[Full, Hidden, Hidden]),
        (&[50., 50., 50.], 1, 105., 0., &[Hidden, Full, Full]),
    ];
    for (widths, selected, available, toolbar, expected) in cases {
        let widths: Vec<_> = widths.iter().map(|width| px(*width)).collect();
        let layout = layout_tab_strip(&widths, Some(*selected), Some(px(*available)), px(*toolbar));
        let case = format!("{widths:?}, selected {selected}, width {available}");
        assert_eq!(layout.slots, *expected, "{case}");
        assert_eq!(
            layout.has_dropped_tabs,
            expected.contains(&Hidden),
            "{case}"
        );
    }
    let widths = [px(100.), px(50.), px(60.)];
    let layout = layout_tab_strip(&widths, Some(0), Some(px(130.)), px(10.));
    assert_eq!(layout.hidden_indices(), [1, 2]);
    let widths = [px(100.); 4];
    let layout = layout_tab_strip(&widths, Some(2), Some(px(250.)), px(10.));
    assert!(layout.has_dropped_tabs);
    assert!(
        !layout.hidden_indices().contains(&2),
        "the selected tab stays"
    );
}

#[test]
fn tab_metrics_follow_content_label() {
    assert_eq!(tab_width(px(40.), false), px(60.));
    assert_eq!(tab_width(px(40.), true), px(78.));
    assert_eq!(tab_width(px(1000.), false), px(400.));
}

#[test]
fn restore_keeps_filtered_tabs_and_only_one_filterless_tab() {
    let saved = [
        PersistedLogTab {
            id: "first".to_string(),
            has_filters: false,
        },
        PersistedLogTab {
            id: "second".to_string(),
            has_filters: true,
        },
        PersistedLogTab {
            id: "third".to_string(),
            has_filters: false,
        },
    ];
    let plan = restore_plan(&saved);
    assert_eq!(
        plan.reopened,
        vec!["first".to_string(), "second".to_string()]
    );
    assert_eq!(plan.dropped, vec!["third".to_string()]);
}

#[test]
fn restore_reopens_tabs_in_their_saved_order() {
    let cases: &[(&[(&str, bool)], &[&str], &[&str])] = &[
        (&[], &[], &[]),
        (
            &[("a", false), ("b", false), ("c", false)],
            &["a"],
            &["b", "c"],
        ),
        (&[("a", true), ("b", true)], &["a", "b"], &[]),
        (
            &[("z", true), ("a", false), ("m", true), ("b", false)],
            &["z", "a", "m"],
            &["b"],
        ),
    ];
    for (saved, reopened, dropped) in cases {
        let saved: Vec<_> = saved
            .iter()
            .map(|(id, has_filters)| PersistedLogTab {
                id: id.to_string(),
                has_filters: *has_filters,
            })
            .collect();
        let plan = restore_plan(&saved);
        assert_eq!(plan.reopened, *reopened, "{saved:?}");
        assert_eq!(plan.dropped, *dropped, "{saved:?}");
    }
}

#[test]
fn new_tab_ids_are_random_version_four_uuids() {
    let id = uuid_from_random(u128::MAX);
    assert_eq!(id.len(), 36);
    assert_eq!(id, "ffffffff-ffff-4fff-bfff-ffffffffffff");
    assert_eq!(uuid_from_random(0), "00000000-0000-4000-8000-000000000000");
    assert_eq!(
        uuid_from_random(0x0123_4567_89ab_cdef_0011_2233_4455_6677),
        "01234567-89ab-4def-8011-223344556677",
        "only the version and variant bits are replaced"
    );
    let generated = persistence::new_log_tab_id(|candidate| candidate == MAIN_LOG_TAB_ID);
    assert_eq!(generated.chars().nth(14), Some('4'));
}

#[test]
fn console_document_prints_chunks_and_a_newline_in_the_last_chunk_type() {
    let line = GitConsoleLine::new(vec![
        GitConsoleChunk {
            text: "fatal: ".into(),
            content_type: GitConsoleContentType::ErrorOutput,
        },
        GitConsoleChunk {
            text: "out".into(),
            content_type: GitConsoleContentType::NormalOutput,
        },
    ])
    .expect("non-blank line");
    let document = console_document(&[line]);
    assert_eq!(document.text, "fatal: out\n");
    assert_eq!(document.ranges[1], vec![0..7]);
    assert_eq!(document.ranges[0], vec![7..11]);
}

#[test]
fn console_document_colors_each_run_of_one_type_as_one_range() {
    use GitConsoleContentType::{ErrorOutput, NormalOutput, SystemOutput};
    let line = |chunks: &[(&str, GitConsoleContentType)]| GitConsoleLine {
        chunks: chunks
            .iter()
            .map(|(text, content_type)| GitConsoleChunk {
                text: SharedString::from(text.to_string()),
                content_type: *content_type,
            })
            .collect(),
    };
    let cases = [
        (vec![], "", [vec![], vec![], vec![], vec![]]),
        (
            vec![line(&[("a", NormalOutput)]), line(&[("b", NormalOutput)])],
            "a\nb\n",
            [vec![0..4], vec![], vec![], vec![]],
        ),
        (
            vec![
                line(&[("a", NormalOutput)]),
                line(&[("b", ErrorOutput)]),
                line(&[("c", NormalOutput)]),
            ],
            "a\nb\nc\n",
            [vec![0..2, 4..6], vec![2..4], vec![], vec![]],
        ),
        (
            vec![line(&[("warn", SystemOutput)])],
            "warn\n",
            [vec![], vec![], vec![0..5], vec![]],
        ),
        // An empty chunk prints nothing, but the last one still types the newline.
        (
            vec![line(&[
                ("", ErrorOutput),
                ("a", NormalOutput),
                ("", SystemOutput),
            ])],
            "a\n",
            [vec![0..1], vec![], vec![1..2], vec![]],
        ),
        // Ranges are byte offsets.
        (
            vec![line(&[("é", NormalOutput)])],
            "é\n",
            [vec![0..3], vec![], vec![], vec![]],
        ),
    ];
    for (lines, text, ranges) in cases {
        let document = console_document(&lines);
        assert_eq!(document.text, text);
        assert_eq!(document.ranges, ranges, "{text:?}");
    }
}

#[test]
fn a_console_line_takes_its_text_and_a_newline() {
    let line = GitConsoleLine::new(vec![
        GitConsoleChunk {
            text: "ab".into(),
            content_type: GitConsoleContentType::NormalOutput,
        },
        GitConsoleChunk {
            text: "cde".into(),
            content_type: GitConsoleContentType::ErrorOutput,
        },
    ])
    .expect("non-blank line");
    assert_eq!(line_length(&line), 6);
}

#[gpui::test]
fn console_colors_follow_theme_tokens(cx: &mut TestAppContext) {
    use GitConsoleContentType::{CommandOutput, ErrorOutput, NormalOutput, SystemOutput};
    use ui::ActiveTheme as _;
    init_test(cx);
    cx.update(|cx| {
        assert_eq!(console_color(ErrorOutput, cx), cx.theme().status().error);
        assert_eq!(
            console_color(NormalOutput, cx),
            cx.theme().colors().editor_foreground
        );
        assert_eq!(console_color(SystemOutput, cx), cx.theme().status().ignored);
        assert_eq!(console_color(CommandOutput, cx), ui::link_color(cx));
    });
}

#[test]
fn console_keeps_the_overlap_when_the_oldest_lines_are_dropped() {
    let first = console_line("first", GitConsoleContentType::SystemOutput);
    let second = console_line("second", GitConsoleContentType::SystemOutput);
    let third = console_line("third", GitConsoleContentType::ErrorOutput);
    let shown = [first.clone(), second.clone()];
    assert_eq!(kept_lines_start(&shown, &[first, second.clone()]), 0);
    assert_eq!(kept_lines_start(&shown, &[second, third.clone()]), 1);
    assert_eq!(kept_lines_start(&shown, &[third]), 2);

    assert_eq!(kept_lines_start(&[], &shown), 0);
    assert_eq!(kept_lines_start(&shown, &[]), 2);
    let repeated = console_line("first", GitConsoleContentType::ErrorOutput);
    assert_eq!(
        kept_lines_start(&shown, std::slice::from_ref(&repeated)),
        2,
        "a line with another content type is another line"
    );
    let second_only = [console_line("second", GitConsoleContentType::SystemOutput)];
    assert_eq!(
        kept_lines_start(&second_only, &shown),
        1,
        "lines shown before the current ones are not kept"
    );
}

#[gpui::test]
async fn console_tab_appears_unselected_on_the_first_line_and_reappears_after_closing(
    cx: &mut TestAppContext,
) {
    let (fs, tool_window, mut cx) = tool_window_for_repository(cx).await;
    assert_eq!(tab_keys(&tool_window, &cx), vec![main_key()]);

    push_console_line(
        &fs,
        "12:00:00.000: [/project] git fetch",
        GitConsoleContentType::SystemOutput,
    );
    cx.run_until_parked();
    assert_eq!(
        tab_keys(&tool_window, &cx),
        vec![main_key(), ContentTabKey::Console]
    );
    assert_eq!(
        selected_key(&tool_window, &cx),
        Some(main_key()),
        "ShowConsoleSignal(focusLatest = false) must not select the console"
    );
    let text = tool_window.read_with(&cx, |tool_window, cx| {
        tool_window
            .console
            .as_ref()
            .map(|console| console.read(cx).text(cx))
    });
    assert_eq!(
        text.as_deref(),
        Some("12:00:00.000: [/project] git fetch\n")
    );

    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.close_tab(&ContentTabKey::Console, window, cx)
    });
    assert_eq!(tab_keys(&tool_window, &cx), vec![main_key()]);
    let show_console = tool_window.read_with(&cx, |tool_window, cx| {
        tool_window.dropdown_state(cx).show_console_tab
    });
    assert!(
        show_console,
        "a hidden console with messages offers Show VCS Console Tab"
    );

    push_console_line(&fs, "error: failed", GitConsoleContentType::ErrorOutput);
    cx.run_until_parked();
    assert_eq!(
        tab_keys(&tool_window, &cx),
        vec![main_key(), ContentTabKey::Console]
    );
    assert_eq!(selected_key(&tool_window, &cx), Some(main_key()));

    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.close_tab(&ContentTabKey::Console, window, cx);
        tool_window.show_console_tab(window, cx);
    });
    assert_eq!(
        selected_key(&tool_window, &cx),
        Some(ContentTabKey::Console)
    );
    let show_console = tool_window.read_with(&cx, |tool_window, cx| {
        tool_window.dropdown_state(cx).show_console_tab
    });
    assert!(
        !show_console,
        "a visible console hides Show VCS Console Tab"
    );
}

#[gpui::test]
async fn extra_log_tabs_get_unique_ids_and_close_back_to_the_previous_tab(cx: &mut TestAppContext) {
    let (_fs, tool_window, mut cx) = tool_window_for_repository(cx).await;
    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.open_another_log_tab(window, cx);
        tool_window.open_another_log_tab(window, cx);
    });
    let keys = tab_keys(&tool_window, &cx);
    assert_eq!(keys.len(), 3);
    assert_eq!(keys.first(), Some(&main_key()));
    let second = keys.get(1).cloned().expect("second tab");
    let third = keys.get(2).cloned().expect("third tab");
    assert_ne!(second, third);
    assert_eq!(selected_key(&tool_window, &cx), Some(third.clone()));
    if let ContentTabKey::Log(id) = &second {
        assert_eq!(
            id.len(),
            36,
            "tab ids are UUID strings like VcsLogManager.generateNewLogId"
        );
    }

    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.close_tab(&main_key(), window, cx);
        tool_window.close_tab(&third, window, cx);
    });
    assert_eq!(
        tab_keys(&tool_window, &cx),
        vec![main_key(), second.clone()]
    );
    assert_eq!(selected_key(&tool_window, &cx), Some(second.clone()));

    let persisted = tool_window.read_with(&cx, |tool_window, cx| tool_window.persisted_state(cx));
    let ContentTabKey::Log(second_id) = second else {
        panic!("extra tabs are log tabs");
    };
    assert_eq!(
        persisted.log_tabs,
        vec![PersistedLogTab {
            id: second_id.to_string(),
            has_filters: false,
        }]
    );
    assert_eq!(persisted.selected_tab, Some(second_id.to_string()));
}

#[gpui::test]
async fn selected_tab_survives_a_persistence_round_trip(cx: &mut TestAppContext) {
    let (_fs, tool_window, mut cx) = tool_window_for_repository(cx).await;
    let state = PersistedTabs {
        log_tabs: vec![
            PersistedLogTab {
                id: "restored".to_string(),
                has_filters: true,
            },
            PersistedLogTab {
                id: "plain".to_string(),
                has_filters: false,
            },
            PersistedLogTab {
                id: "dropped".to_string(),
                has_filters: false,
            },
        ],
        selected_tab: Some("restored".to_string()),
    };
    let key = "git-tool-window-test".to_string();
    cx.update(|_, cx| persistence::save_tabs(key.clone(), state.clone(), cx))
        .await;
    let loaded = cx
        .update(|_, cx| persistence::load_tabs(key, cx))
        .await
        .expect("the saved tabs are read back");
    assert_eq!(loaded, state);

    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.apply_restored_state(loaded, window, cx)
    });
    assert_eq!(
        tab_keys(&tool_window, &cx),
        vec![main_key(), log_key("restored"), log_key("plain")]
    );
    assert_eq!(selected_key(&tool_window, &cx), Some(log_key("restored")));
}

#[gpui::test]
async fn header_tab_titles_follow_log_tab_titles(cx: &mut TestAppContext) {
    let (_fs, tool_window, mut cx) = tool_window_for_repository(cx).await;
    let main_tab = tool_window.read_with(&cx, |tool_window, _| {
        tool_window
            .log_tab(MAIN_LOG_TAB_ID)
            .cloned()
            .expect("the main log tab exists")
    });
    main_tab.update_in(&mut cx, |tab, window, cx| {
        tab.set_filters(
            LogFilterState {
                branches: vec!["HEAD".to_string()],
                ..LogFilterState::default()
            },
            window,
            cx,
        )
    });
    cx.run_until_parked();
    let (log_title, header_title) = tool_window.update_in(&mut cx, |tool_window, _, cx| {
        let log_title = main_tab.read(cx).title();
        let header_title = tool_window
            .header_snapshot(cx)
            .tabs
            .first()
            .map(|tab| tab.title.clone());
        (log_title, header_title)
    });
    assert_eq!(header_title, Some(log_title.clone()));
    assert_eq!(log_title.as_ref(), "Log: HEAD");
}

struct HeaderProbe {
    header: Entity<super::header::GitToolWindowHeader>,
}

impl Render for HeaderProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.header.clone())
    }
}

#[gpui::test]
async fn a_click_on_the_neighbour_of_a_short_git_tab_hits_the_neighbour(cx: &mut TestAppContext) {
    let (_fs, tool_window, mut cx) = tool_window_for_repository(cx).await;
    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.open_another_log_tab(window, cx);
        tool_window.select_tab(&main_key(), true, window, cx);
    });
    let keys = tab_keys(&tool_window, &cx);
    let neighbour = keys.get(1).cloned().expect("the second tab");
    let header = tool_window.read_with(&cx, |tool_window, _| tool_window.header.clone());
    cx.replace_root_view(|_, _| HeaderProbe { header });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let short = cx
        .debug_bounds("GIT_TAB-0")
        .expect("the short tab is drawn");
    let neighbour_bounds = cx
        .debug_bounds("GIT_TAB-1")
        .expect("the neighbour tab is drawn");
    assert!(
        short.right() <= neighbour_bounds.left(),
        "the short tab does not run into its neighbour: {short:?}, {neighbour_bounds:?}"
    );
    cx.simulate_click(neighbour_bounds.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(selected_key(&tool_window, &cx), Some(neighbour));
}

#[gpui::test]
async fn show_list_of_tabs_opens_the_tab_list_only_when_there_are_several_tabs(
    cx: &mut TestAppContext,
) {
    let (_fs, tool_window, mut cx) = tool_window_for_repository(cx).await;
    let header = tool_window.read_with(&cx, |tool_window, _| tool_window.header.clone());
    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.show_list_of_tabs(window, cx)
    });
    assert!(
        !header.read_with(&cx, |header, _| header.has_open_menu()),
        "a single tab has no list"
    );

    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.open_another_log_tab(window, cx);
        tool_window.run_tab_menu_command(TabMenuCommand::ShowListOfTabs, &main_key(), window, cx)
    });
    assert!(header.read_with(&cx, |header, _| header.has_open_menu()));

    tool_window.update_in(&mut cx, |tool_window, window, cx| {
        tool_window.run_tab_menu_command(TabMenuCommand::SelectNextTab, &main_key(), window, cx)
    });
    assert_eq!(selected_key(&tool_window, &cx), Some(main_key()));
}

/// The keymap writes the platform modifier as `cmd`, which GPUI prints in
/// each platform's own spelling (`super` on Linux).
fn platform_keystroke(keystroke: &str) -> String {
    gpui::Keystroke::parse(keystroke)
        .expect("a valid keystroke")
        .unparse()
}
