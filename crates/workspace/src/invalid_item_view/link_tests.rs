//! What following a link in a file or a notification does.

use fs::FakeFs;
use gpui::{
    AppContext as _, ClipboardItem, Context, Entity, IntoElement, Modifiers, ParentElement as _,
    Render, Styled as _, TestAppContext, VisualTestContext, Window, div, point, px,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use project::Project;
use settings::SettingsStore;

use crate::{AppState, Workspace};

async fn follow<'a>(link: &str, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
    follow_with_system_prompts(link, false, cx).await
}

async fn follow_with_system_prompts<'a>(
    link: &str,
    use_system_prompts: bool,
    cx: &'a mut TestAppContext,
) -> &'a mut VisualTestContext {
    cx.update(|cx| {
        let settings_store = SettingsStore::test(cx);
        cx.set_global(settings_store);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
    });
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, |settings| {
            settings.workspace.use_system_prompts = Some(use_system_prompts);
        });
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
    assert_eq!(
        util::markdown::strip_markdown_detail(&shown).unwrap_or(shown.as_str()),
        "```\nx-app://run\n```"
    );

    cx.simulate_prompt_answer("Open");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("x-app://run"));
}

#[gpui::test]
async fn an_address_question_is_plain_text_with_system_prompts(cx: &mut TestAppContext) {
    let cx = follow_with_system_prompts("x-app://run", true, cx).await;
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

struct Document(Entity<Markdown>);

impl Render for Document {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(MarkdownElement::new(
            self.0.clone(),
            MarkdownStyle::default(),
        ))
    }
}

/// Shows `source` the way a commit message or a diagnostic is shown, and clicks its first word.
fn click_in_document(source: String, cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        let app_state = AppState::test(cx);
        crate::init(app_state, cx);
    });
    let (_, cx) = cx.add_window_view(|_, cx| {
        Document(cx.new(|cx| Markdown::new(source.into(), None, None, cx)))
    });
    cx.run_until_parked();
    cx.simulate_click(point(px(6.), px(8.)), Modifiers::none());
    cx.run_until_parked();
    cx
}

#[gpui::test]
fn a_web_link_in_a_document_still_opens(cx: &mut TestAppContext) {
    let cx = click_in_document("[the site](https://gpui.rs)".to_string(), cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://gpui.rs"));
}

#[cfg(unix)]
#[gpui::test]
fn a_file_link_in_a_document_does_not_run_the_file(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let program = directory.path().join("x.command");
    std::fs::write(&program, "#!/bin/sh\n").expect("the program can be written");
    let program = std::fs::canonicalize(program).expect("the program is there");

    let cx = click_in_document(format!("[the file](file://{})", program.display()), cx);

    assert_eq!(cx.opened_url(), None);
    assert_eq!(cx.revealed_paths(), [program]);
}

#[gpui::test]
async fn flints_own_kinds_of_address_in_a_document_are_only_copied(cx: &mut TestAppContext) {
    let cx = follow("flint://settings/theme", cx).await;
    cx.simulate_prompt_answer("Copy Address");
    cx.run_until_parked();
    assert_eq!(clipboard(cx).as_deref(), Some("flint://settings/theme"));
    assert_eq!(cx.opened_url(), None);
}
