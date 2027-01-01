//! A link or an agent's answer usually writes a file name composed (NFC),
//! while the name on disk can be stored decomposed (NFD). Opening such a
//! link finds the file under the name it has on disk.

use std::path::{Path, PathBuf};

use fs::{FakeFs, Fs as _};
use gpui::{BorrowAppContext as _, TestAppContext};
use language::File as _;
use serde_json::json;
use settings::{ExtendingVec, SettingsStore, SplicingVec, WorktreeId};
use util::rel_path::rel_path;
use worktree::{EntryKind, Worktree};

use super::init_test;

#[gpui::test]
async fn test_opening_a_file_by_a_differently_normalized_name(cx: &mut TestAppContext) {
    init_test(cx);
    // The file on disk and in its folder is decomposed (NFD): "e" + U+0301.
    // A link usually writes the composed (NFC) form, U+00E9.
    let decomposed_folder = "Cafe\u{301}";
    let decomposed_file = "Cafe\u{301} file.ts";
    let composed_folder = "Caf\u{e9}";
    let composed_file = "Caf\u{e9} file.ts";
    let fs = FakeFs::new(cx.background_executor.clone());
    let mut inner = serde_json::Map::new();
    inner.insert(decomposed_file.to_string(), json!("decomposed"));
    let mut root = serde_json::Map::new();
    root.insert(
        decomposed_folder.to_string(),
        serde_json::Value::Object(inner),
    );
    fs.insert_tree("/root", serde_json::Value::Object(root))
        .await;

    let tree = Worktree::local(
        Path::new("/root"),
        true,
        fs.clone(),
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();
    cx.read(|cx| tree.read(cx).as_local().unwrap().scan_complete())
        .await;

    // The composed link opens the decomposed file, under the name on disk.
    let loaded = tree
        .update(cx, |tree, cx| {
            tree.load_file(rel_path(&format!("{composed_folder}/{composed_file}")), cx)
        })
        .await
        .unwrap();
    assert_eq!(
        loaded.file.path.as_ref(),
        rel_path(&format!("{decomposed_folder}/{decomposed_file}"))
    );
    assert_eq!(loaded.text.to_string(), "decomposed");

    // With both spellings on disk, each link opens its own file.
    let composed_fs_path = PathBuf::from("/root")
        .join(composed_folder)
        .join(composed_file);
    fs.write(&composed_fs_path, b"composed").await.unwrap();
    cx.executor().run_until_parked();

    let composed = tree
        .update(cx, |tree, cx| {
            tree.load_file(rel_path(&format!("{composed_folder}/{composed_file}")), cx)
        })
        .await
        .unwrap();
    assert_eq!(
        composed.file.path.as_ref(),
        rel_path(&format!("{composed_folder}/{composed_file}"))
    );
    assert_eq!(composed.text.to_string(), "composed");

    let decomposed = tree
        .update(cx, |tree, cx| {
            tree.load_file(
                rel_path(&format!("{decomposed_folder}/{decomposed_file}")),
                cx,
            )
        })
        .await
        .unwrap();
    assert_eq!(
        decomposed.file.path.as_ref(),
        rel_path(&format!("{decomposed_folder}/{decomposed_file}"))
    );
    assert_eq!(decomposed.text.to_string(), "decomposed");

    // A name that differs in more than normalization is still not found:
    // the read fails with the I/O not-found error, as it does on main for
    // a file that does not exist.
    let missing = tree
        .update(cx, |tree, cx| {
            tree.load_file(rel_path(&format!("{composed_folder}/missing.ts")), cx)
        })
        .await;
    assert!(missing.is_err(), "expected an error, got {missing:?}");
    assert!(
        missing.as_ref().err().is_some_and(|error| error
            .root_cause()
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)),
        "expected the I/O not-found error, got {missing:?}"
    );
}

#[gpui::test]
async fn test_opening_a_file_by_a_differently_normalized_name_in_an_unloaded_folder(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    // The folder on disk is decomposed (NFD) and gitignored, so the scan
    // holds it as an unloaded directory without any children. The link
    // writes both the folder and the file composed (NFC).
    let decomposed_folder = "Cafe\u{301}";
    let decomposed_file = "Cafe\u{301} file.ts";
    let composed_folder = "Caf\u{e9}";
    let composed_file = "Caf\u{e9} file.ts";
    let fs = FakeFs::new(cx.background_executor.clone());
    let mut inner = serde_json::Map::new();
    inner.insert(decomposed_file.to_string(), json!("decomposed"));
    let mut root = serde_json::Map::new();
    root.insert(
        ".gitignore".to_string(),
        json!(format!("{decomposed_folder}\n")),
    );
    root.insert(
        decomposed_folder.to_string(),
        serde_json::Value::Object(inner),
    );
    fs.insert_tree("/root", serde_json::Value::Object(root))
        .await;

    let tree = Worktree::local(
        Path::new("/root"),
        true,
        fs,
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();
    cx.read(|cx| tree.read(cx).as_local().unwrap().scan_complete())
        .await;

    tree.read_with(cx, |tree, _| {
        let folder = tree
            .entry_for_path(rel_path(decomposed_folder))
            .expect("the gitignored folder is in the tree");
        assert_eq!(folder.kind, EntryKind::UnloadedDir);
        assert!(
            tree.entry_for_path(rel_path(&format!("{decomposed_folder}/{decomposed_file}")))
                .is_none(),
            "the contents of the unloaded folder are not loaded"
        );
    });

    let loaded = tree
        .update(cx, |tree, cx| {
            tree.load_file(rel_path(&format!("{composed_folder}/{composed_file}")), cx)
        })
        .await
        .unwrap();
    assert_eq!(
        loaded.file.path.as_ref(),
        rel_path(&format!("{decomposed_folder}/{decomposed_file}"))
    );
    assert_eq!(loaded.text.to_string(), "decomposed");
}

#[gpui::test]
async fn test_opening_a_file_by_a_differently_normalized_name_in_an_excluded_folder(
    cx: &mut TestAppContext,
) {
    init_test(cx);
    // The folder on disk is decomposed (NFD) and excluded, so the scan
    // never loads its contents. The link writes both the folder and the
    // file composed (NFC); the file must open under its name on disk.
    let decomposed_folder = "Cafe\u{301}";
    let decomposed_file = "Cafe\u{301} file.ts";
    let composed_folder = "Caf\u{e9}";
    let composed_file = "Caf\u{e9} file.ts";
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project.worktree.excluded_directories =
                    Some(SplicingVec::from(vec![decomposed_folder.to_string()]));
            });
        });
    });
    let fs = FakeFs::new(cx.background_executor.clone());
    let mut inner = serde_json::Map::new();
    inner.insert(decomposed_file.to_string(), json!("decomposed"));
    let mut root = serde_json::Map::new();
    root.insert(
        decomposed_folder.to_string(),
        serde_json::Value::Object(inner),
    );
    fs.insert_tree("/root", serde_json::Value::Object(root))
        .await;

    let tree = Worktree::local(
        Path::new("/root"),
        true,
        fs,
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();
    cx.read(|cx| tree.read(cx).as_local().unwrap().scan_complete())
        .await;

    tree.read_with(cx, |tree, _| {
        let folder = tree
            .entry_for_path(rel_path(decomposed_folder))
            .expect("an excluded folder stays in the tree");
        assert_eq!(folder.kind, EntryKind::UnloadedDir);
    });

    let loaded = tree
        .update(cx, |tree, cx| {
            tree.load_file(rel_path(&format!("{composed_folder}/{composed_file}")), cx)
        })
        .await
        .unwrap();
    assert_eq!(
        loaded.file.path.as_ref(),
        rel_path(&format!("{decomposed_folder}/{decomposed_file}"))
    );
    assert_eq!(loaded.text.to_string(), "decomposed");
}

#[gpui::test]
async fn test_a_private_file_opened_by_a_normalized_link_stays_private(cx: &mut TestAppContext) {
    init_test(cx);
    // The file on disk is decomposed and matches the private pattern; the
    // link writes it composed. Privacy is judged by the on-disk name.
    let decomposed_file = "Cafe\u{301}.ts";
    let composed_file = "Caf\u{e9}.ts";
    cx.update(|cx| {
        cx.update_global::<SettingsStore, _>(|store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.project.worktree.private_files =
                    Some(ExtendingVec::from(vec![format!("**/{decomposed_file}")]));
            });
        });
    });
    let fs = FakeFs::new(cx.background_executor.clone());
    let mut root = serde_json::Map::new();
    root.insert(decomposed_file.to_string(), json!("decomposed"));
    fs.insert_tree("/root", serde_json::Value::Object(root))
        .await;

    let tree = Worktree::local(
        Path::new("/root"),
        true,
        fs,
        Default::default(),
        true,
        WorktreeId::from_proto(0),
        &mut cx.to_async(),
    )
    .await
    .unwrap();
    cx.read(|cx| tree.read(cx).as_local().unwrap().scan_complete())
        .await;

    let loaded = tree
        .update(cx, |tree, cx| tree.load_file(rel_path(composed_file), cx))
        .await
        .unwrap();
    assert_eq!(loaded.file.path.as_ref(), rel_path(decomposed_file));
    assert!(
        loaded.file.is_private(),
        "a file matching a private pattern under its on-disk name stays private"
    );
}
