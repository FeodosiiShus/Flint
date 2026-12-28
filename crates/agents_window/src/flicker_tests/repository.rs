use std::path::Path;

use workspace::AppState;

use super::{TestWindow, lines};

const FOLDER: &str = "/code/app";

pub(super) async fn insert_repository(app_state: &AppState) {
    let committed = [
        ("src/main.rs", lines(0..4)),
        ("src/lib.rs", lines(0..4)),
        ("src/menu.rs", String::new()),
        ("README.md", String::new()),
    ];
    let fs = app_state.fs.as_fake();
    fs.insert_tree(FOLDER, serde_json::json!({".git": {}, "src": {}}))
        .await;
    for (file, text) in &committed {
        fs.insert_file(Path::new(FOLDER).join(file), text.clone().into_bytes())
            .await;
    }
    fs.set_head_and_index_for_repo(&Path::new(FOLDER).join(".git"), &committed);
}

pub(super) async fn write_lines(app_state: &AppState, file: &str, count: usize) {
    app_state
        .fs
        .as_fake()
        .insert_file(Path::new(FOLDER).join(file), lines(0..count).into_bytes())
        .await;
}

pub(super) async fn write_main(window: &TestWindow, count: usize) {
    write_lines(&window.app_state, "src/main.rs", count).await;
}
