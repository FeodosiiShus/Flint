//! What following a link in a file or a notification does.

use fs::FakeFs;
use gpui::{ClipboardItem, TestAppContext, VisualTestContext};
use project::Project;
use settings::SettingsStore;

use crate::Workspace;

async fn follow<'a>(link: &str, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    let project = Project::test(FakeFs::new(cx.executor()), [], cx).await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| Workspace::test_new(project.clone(), window, cx));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_url_or_file(link, None, window, cx);
    });
    cx.run_until_parked();
    cx
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

#[gpui::test]
async fn an_address_of_an_unfamiliar_kind_is_shown_and_asked_about(cx: &mut TestAppContext) {
    let cx = follow("x-app://run", cx).await;
    assert_eq!(cx.opened_url(), None);
    let (_, shown) = cx.pending_prompt().expect("the user is asked");
    assert_eq!(shown, "x-app://run");

    cx.simulate_prompt_answer("Open");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("x-app://run"));
}

#[gpui::test]
async fn an_address_that_connects_or_runs_can_only_be_copied(cx: &mut TestAppContext) {
    let cx = follow("SMB://host/share", cx).await;
    assert!(cx.has_pending_prompt(), "the user is told");
    cx.write_to_clipboard(ClipboardItem::new_string(String::new()));

    cx.simulate_prompt_answer("Copy Address");
    cx.run_until_parked();
    assert_eq!(clipboard(cx).as_deref(), Some("SMB://host/share"));
    assert_eq!(cx.opened_url(), None);
}

#[gpui::test]
async fn hidden_characters_in_a_web_address_are_written_out(cx: &mut TestAppContext) {
    let cx = follow("https://exa\u{43c}ple.com/a\u{202e}b", cx).await;
    let opened = cx.opened_url().expect("a web page opens at once");
    assert!(opened.is_ascii(), "{opened}");
    assert!(opened.starts_with("https://xn--"), "{opened}");
    assert!(opened.ends_with("/a%E2%80%AEb"), "{opened}");
}

#[gpui::test]
async fn a_file_name_with_a_line_is_not_taken_for_an_address(cx: &mut TestAppContext) {
    let cx = follow("main.rs:12", cx).await;
    assert!(!cx.has_pending_prompt());
}
