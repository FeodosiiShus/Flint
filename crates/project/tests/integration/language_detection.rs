use super::init_test;
use fs::{FakeFs, Fs as _};
use gpui::Entity;
use language::{Buffer, BufferEvent, LanguageConfig, LanguageMatcher};
use project::Project;
use serde_json::json;
use std::{cell::Cell, rc::Rc, sync::Arc};
use util::{ResultExt as _, path};

fn register_languages_to_detect(registry: &language::LanguageRegistry) {
    for (name, path_suffix, first_line_pattern) in [
        ("Shell Script", "sh", Some(r"^#!.*\bbash\b")),
        ("Rust", "rs", None),
        ("Python", "py", None),
    ] {
        registry.register_test_language(LanguageConfig {
            name: name.into(),
            matcher: Arc::new(LanguageMatcher {
                path_suffixes: vec![path_suffix.to_string()],
                first_line_pattern: first_line_pattern
                    .and_then(|pattern| regex::Regex::new(pattern).log_err()),
                ..LanguageMatcher::default()
            }),
            ..LanguageConfig::default()
        });
    }
}

fn language_name(buffer: &Entity<Buffer>, cx: &mut gpui::TestAppContext) -> Option<String> {
    buffer.read_with(cx, |buffer, _| {
        buffer
            .language()
            .map(|language| language.name().to_string())
    })
}

#[gpui::test]
async fn test_language_is_detected_when_an_empty_file_gets_its_content(
    cx: &mut gpui::TestAppContext,
) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/dir"), json!({ "deploy": "", "notes": "" }))
        .await;
    let project = Project::test(fs.clone(), [path!("/dir").as_ref()], cx).await;
    project.read_with(cx, |project, _| {
        register_languages_to_detect(project.languages())
    });

    let mut buffers = Vec::new();
    for path in [path!("/dir/deploy"), path!("/dir/notes")] {
        let open = project.update(cx, |project, cx| project.open_local_buffer(path, cx));
        buffers.push(open.await.unwrap());
    }
    let [detected, chosen] = <[Entity<Buffer>; 2]>::try_from(buffers).unwrap();
    cx.run_until_parked();
    assert_eq!(language_name(&detected, cx), None);

    let language_changes = Rc::new(Cell::new(0));
    cx.update(|cx| {
        let language_changes = language_changes.clone();
        cx.subscribe(&detected, move |_, event, _| {
            if matches!(event, BufferEvent::LanguageChanged(_)) {
                language_changes.set(language_changes.get() + 1);
            }
        })
        .detach();
    });
    project.update(cx, |project, cx| {
        project.set_language_for_buffer(&chosen, language::PLAIN_TEXT.clone(), cx);
    });

    for text in ["#!/usr/bin/env bash\n", "#!/usr/bin/env bash\necho 1\n"] {
        for path in [path!("/dir/deploy"), path!("/dir/notes")] {
            fs.save(path.as_ref(), &text.into(), Default::default())
                .await
                .unwrap();
        }
        cx.run_until_parked();
        detected.read_with(cx, |buffer, _| assert_eq!(buffer.text(), text));
        assert_eq!(
            language_name(&detected, cx).as_deref(),
            Some("Shell Script")
        );
        assert_eq!(
            language_name(&chosen, cx).as_deref(),
            Some("Plain Text"),
            "the user chose this language"
        );
    }
    assert_eq!(language_changes.get(), 1);
}

#[gpui::test]
async fn test_chosen_language_stays_when_another_language_loads(cx: &mut gpui::TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(path!("/dir"), json!({ "a.rs": "", "b.py": "" }))
        .await;
    let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;
    project.read_with(cx, |project, _| {
        register_languages_to_detect(project.languages())
    });

    let open = project.update(cx, |project, cx| {
        project.open_local_buffer(path!("/dir/a.rs"), cx)
    });
    let buffer = open.await.unwrap();
    cx.run_until_parked();
    assert_eq!(language_name(&buffer, cx).as_deref(), Some("Rust"));
    project.update(cx, |project, cx| {
        project.set_language_for_buffer(&buffer, language::PLAIN_TEXT.clone(), cx);
    });

    let open = project.update(cx, |project, cx| {
        project.open_local_buffer(path!("/dir/b.py"), cx)
    });
    let python_buffer = open.await.unwrap();
    cx.run_until_parked();
    assert_eq!(language_name(&python_buffer, cx).as_deref(), Some("Python"));
    assert_eq!(language_name(&buffer, cx).as_deref(), Some("Plain Text"));
}

#[gpui::test]
async fn test_unknown_modeline_language_falls_back_to_the_path(cx: &mut gpui::TestAppContext) {
    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        path!("/dir"),
        json!({
            "unknown.rs": "// vim: ft=unknown-language\n",
            "known.rs": "// vim: ft=python\n",
        }),
    )
    .await;
    let project = Project::test(fs, [path!("/dir").as_ref()], cx).await;
    project.read_with(cx, |project, _| {
        register_languages_to_detect(project.languages())
    });

    for (path, expected) in [
        (path!("/dir/unknown.rs"), "Rust"),
        (path!("/dir/known.rs"), "Python"),
    ] {
        let open = project.update(cx, |project, cx| project.open_local_buffer(path, cx));
        let buffer = open.await.unwrap();
        cx.run_until_parked();
        assert_eq!(
            language_name(&buffer, cx).as_deref(),
            Some(expected),
            "{path}"
        );
    }
}
