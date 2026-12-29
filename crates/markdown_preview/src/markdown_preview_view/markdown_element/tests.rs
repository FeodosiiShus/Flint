use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

use gpui::TestAppContext;
use serde_json::json;
use util::{path, rel_path::rel_path};
use workspace::{AppState, MultiWorkspace, open_paths};

use super::*;

#[gpui::test]
async fn a_relative_link_opens_the_file_next_to_the_document(cx: &mut TestAppContext) {
    let previews = Rc::new(RefCell::new(Vec::new()));
    let app_state = cx.update(|cx| {
        cx.set_global(db::AppDatabase::test_new());
        let state = AppState::test(cx);
        editor::init(cx);
        crate::init(cx);
        let previews = previews.clone();
        cx.observe_new(move |_: &mut MarkdownPreview, _, cx| {
            previews.borrow_mut().push(cx.entity());
        })
        .detach();
        state
    });
    app_state.languages.add(Arc::new(language::Language::new(
        language::LanguageConfig {
            name: "Markdown".into(),
            matcher: Arc::new(language::LanguageMatcher {
                path_suffixes: vec!["md".into()],
                ..Default::default()
            }),
            ..Default::default()
        },
        None,
    )));
    app_state
        .fs
        .as_fake()
        .insert_tree(
            path!("/dir"),
            json!({ "note.md": "[next](other.txt)\n", "other.txt": "" }),
        )
        .await;
    cx.update(|cx| {
        open_paths(
            &[
                PathBuf::from(path!("/dir")),
                PathBuf::from(path!("/dir/note.md")),
            ],
            app_state.clone(),
            workspace::OpenOptions::default(),
            cx,
        )
    })
    .await
    .expect("the note opens");
    cx.run_until_parked();

    let window = cx
        .update(|cx| cx.windows()[0].downcast::<MultiWorkspace>())
        .expect("a workspace window");
    let preview = previews.borrow()[0].downgrade();
    window
        .update(cx, |_, window, cx| {
            handle_url_click("other.txt".into(), &preview, window, cx)
        })
        .expect("the window is open");
    cx.run_until_parked();

    let active = window
        .read_with(cx, |multi_workspace, cx| {
            let item = multi_workspace.workspace().read(cx).active_item(cx);
            item.and_then(|item| item.project_path(cx))
                .map(|project_path| project_path.path)
        })
        .expect("the window is open");
    assert_eq!(active.as_deref(), Some(rel_path("other.txt")));
}
