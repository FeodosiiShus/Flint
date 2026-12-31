use super::*;

pub(super) fn file_agent() -> Arc<FakeLauncher> {
    Arc::new(FakeLauncher::new(|message, agent| {
        let id = &message["id"];
        match method(message) {
            Some("initialize") => agent.respond(
                id,
                json!({"protocolVersion": 1, "agentCapabilities": {
                    "promptCapabilities": {"image": true, "embeddedContext": true}}}),
            ),
            Some("session/new") => agent.respond(id, json!({"sessionId": "session-1"})),
            Some("session/prompt") => agent.respond(id, json!({"stopReason": "end_turn"})),
            _ => {}
        }
    }))
}

pub(super) fn external_paths(paths: &[&str]) -> gpui::ExternalPaths {
    gpui::ExternalPaths(paths.iter().map(PathBuf::from).collect())
}

fn copied_files(paths: &[&str]) -> ClipboardItem {
    ClipboardItem {
        entries: vec![
            gpui::ClipboardEntry::ExternalPaths(external_paths(paths)),
            gpui::ClipboardEntry::String(gpui::ClipboardString::new("file name".to_string())),
        ],
    }
}

fn tiff_picture() -> ClipboardItem {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(2, 2)
        .write_to(&mut bytes, image::ImageFormat::Tiff)
        .expect("a picture encodes");
    ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::Tiff,
        bytes.into_inner(),
    ))
}

fn block_types(prompt: &Value) -> Vec<String> {
    prompt
        .as_array()
        .expect("the prompt has blocks")
        .iter()
        .filter_map(|block| block["type"].as_str().map(str::to_string))
        .collect()
}

#[gpui::test]
async fn copied_files_are_mentioned_and_copied_pictures_attached_for_every_agent(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    let fs = app_state.fs.as_fake();
    fs.insert_tree("/code/app", json!({"docs": {}})).await;
    fs.insert_file("/code/app/docs/report.pdf", vec![0x25, 0x50, 0xff, 0xfe])
        .await;
    fs.insert_tree("/outside", json!({"shot.png": "png"})).await;
    for harness in Harness::ALL {
        let launcher = file_agent();
        let (view, cx) = open(harness, &launcher, &app_state, cx);
        cx.simulate_input("Read");
        cx.write_to_clipboard(copied_files(&["/code/app/docs/report.pdf"]));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        cx.write_to_clipboard(copied_files(&["/outside/shot.png"]));
        cx.simulate_keystrokes("cmd-v");
        cx.run_until_parked();
        assert_eq!(
            composer_text(&view, cx),
            "Read @docs/report.pdf [Image #1] ",
            "{harness:?}"
        );
        draw(cx);
        assert_bounds(cx, "attached-image-1");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        let sent = prompts(&launcher);
        assert_eq!(sent.len(), 1, "{harness:?}");
        assert_eq!(
            sent[0][0],
            json!({"type": "text", "text": "Read @docs/report.pdf [Image #1]"})
        );
        let expected: &[&str] = if harness == Harness::Omp {
            &["text", "image"]
        } else {
            &["text", "resource_link", "image"]
        };
        assert_eq!(block_types(&sent[0]), expected, "{harness:?}");
    }
}

#[gpui::test]
async fn dropped_files_join_the_message_and_a_removed_thumbnail_takes_its_image_along(
    cx: &mut TestAppContext,
) {
    let app_state = init(cx);
    app_state
        .fs
        .as_fake()
        .insert_tree(
            "/outside",
            json!({"my notes.txt": "notes", "shot.png": "png"}),
        )
        .await;
    let launcher = file_agent();
    let (view, cx) = open(Harness::ClaudeCode, &launcher, &app_state, cx);
    draw(cx);
    let position = assert_bounds(cx, "thread-composer").center();
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: external_paths(&["/outside/shot.png", "/outside/my notes.txt"]),
    });
    draw(cx);
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] @\"/outside/my notes.txt\" "
    );

    cx.write_to_clipboard(tiff_picture());
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    assert_eq!(
        composer_text(&view, cx),
        "[Image #1] @\"/outside/my notes.txt\" [Image #2] "
    );

    click_at(cx, "remove-attached-image-1");
    assert_eq!(
        composer_text(&view, cx),
        "@\"/outside/my notes.txt\" [Image #2] "
    );
    draw(cx);
    assert!(!has_bounds(cx, "attached-image-1"));
    assert_bounds(cx, "attached-image-2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let sent = prompts(&launcher);
    assert_eq!(block_types(&sent[0]), ["text", "resource", "image"]);
    assert_eq!(
        sent[0][1]["resource"]["uri"],
        json!("file:///outside/my%20notes.txt")
    );
    assert_eq!(sent[0][2]["mimeType"], json!("image/png"));
    assert!(
        sent[0][2]["data"]
            .as_str()
            .is_some_and(|data| data.starts_with("iVBORw0KGgo")),
        "a TIFF arrives as PNG"
    );
}
