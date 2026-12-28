use gpui::{Modifiers, TestAppContext, VisualTestContext};
use settings::SettingsStore;

use super::*;

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
}

#[gpui::test]
async fn clicking_a_folder_chevron_toggles_it_without_selecting_the_row(cx: &mut TestAppContext) {
    init_test(cx);
    let window =
        cx.add_window(|window, cx| ChangesBrowser::new(WeakEntity::new_invalid(), window, cx));
    let browser = window.root(cx).expect("the window has a changes browser");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    browser.update(&mut cx, |browser, cx| {
        browser.tree = vec![TreeNode {
            id: "src".into(),
            kind: NodeKind::Directory {
                path: "src".into(),
                label: "src".into(),
            },
            children: vec![TreeNode {
                id: "src/a.txt".into(),
                kind: NodeKind::Change {
                    change: Change {
                        path: git::repository::repo_path("src/a.txt"),
                        kind: ChangeKind::Modified,
                        commit: Oid::from_bytes(&[7; 20]).expect("a valid oid"),
                    },
                    name: "a.txt".into(),
                    parent_path: Some("src".into()),
                },
                children: Vec::new(),
            }],
        }];
        browser.expanded.clear();
        browser.expanded.insert("src".into());
        browser.rows = flatten(&browser.tree, &browser.expanded);
        browser.selection.clear();
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(browser.read_with(&cx, |browser, _| browser.rows.len()), 2);
    let row = cx
        .debug_bounds("CHANGE_ROW-src")
        .expect("the directory row is rendered");
    cx.simulate_click(
        gpui::point(row.left() + px(16.), row.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    browser.read_with(&cx, |browser, _| {
        assert!(browser.selection.is_empty(), "the chevron selects no row");
        assert!(
            !browser.expanded.contains("src"),
            "the chevron collapses the folder"
        );
    });
}

#[gpui::test]
async fn a_long_file_name_ends_inside_its_row(cx: &mut TestAppContext) {
    init_test(cx);
    let window =
        cx.add_window(|window, cx| ChangesBrowser::new(WeakEntity::new_invalid(), window, cx));
    let browser = window.root(cx).expect("the window has a changes browser");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let name = "a-very-long-file-name-that-has-to-be-shortened".repeat(4);
    browser.update(&mut cx, |browser, cx| {
        browser.tree = vec![TreeNode {
            id: "long".into(),
            kind: NodeKind::Change {
                change: Change {
                    path: git::repository::repo_path("long.txt"),
                    kind: ChangeKind::Modified,
                    commit: Oid::from_bytes(&[7; 20]).expect("a valid oid"),
                },
                name: name.into(),
                parent_path: None,
            },
            children: Vec::new(),
        }];
        browser.rows = flatten(&browser.tree, &browser.expanded);
        cx.notify();
    });
    cx.run_until_parked();

    let row = cx
        .debug_bounds("CHANGE_ROW-long.txt")
        .expect("the file row is rendered");
    let shown = cx
        .debug_bounds("git-log-changes-name")
        .expect("the name is rendered");
    assert!(shown.right() <= row.right(), "{shown:?} in {row:?}");
}
