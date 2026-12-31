use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use gpui::TestAppContext;
use parking_lot::Mutex;
use settings::CodeLens;

use super::{
    CODE_LENS_RESOLVE_DEBOUNCE,
    tests::{code_vision_assertion_text, code_vision_line_count},
};
use crate::{
    LSP_REQUEST_DEBOUNCE_TIMEOUT,
    editor_tests::{init_test, update_test_editor_settings},
    test::editor_lsp_test_context::EditorLspTestContext,
};

#[gpui::test]
async fn test_code_vision_renders_nothing_before_resolve(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: Some(true),
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            let mut lenses = Vec::new();
            lenses.push(lsp::CodeLens {
                range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                command: None,
                data: Some(serde_json::json!({"id": "lens_1"})),
            });
            Ok(Some(lenses))
        });

    let (resolve_tx, resolve_rx) = futures::channel::oneshot::channel::<()>();
    let resolve_rx = Mutex::new(Some(resolve_rx));
    cx.lsp
        .set_request_handler::<lsp::request::CodeLensResolve, _, _>(move |lens, _| {
            let rx = resolve_rx.lock().take();
            async move {
                if let Some(rx) = rx {
                    rx.await.ok();
                }
                Ok(lsp::CodeLens {
                    command: Some(lsp::Command {
                        title: "1 reference".to_owned(),
                        command: "resolved_cmd".to_owned(),
                        arguments: None,
                    }),
                    ..lens
                })
            }
        });

    cx.set_state("ˇfunction hello() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received the initial code lens request"
    );
    cx.run_until_parked();

    cx.update_editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}",
            "an unresolved lens should render nothing"
        );
        assert_eq!(
            editor.display_text(cx),
            "function hello() {}",
            "no row should be reserved for an unresolved lens"
        );
    });

    resolve_tx.send(()).ok();
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [1 usage]",
            "after resolve the hint should display the usages count"
        );
    });
}

#[gpui::test]
async fn test_code_vision_hides_lens_resolved_with_empty_title(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: Some(true),
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            let mut lenses = Vec::new();
            lenses.push(lsp::CodeLens {
                range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                command: None,
                data: Some(serde_json::json!({"id": "lens_1"})),
            });
            Ok(Some(lenses))
        });

    cx.lsp
        .set_request_handler::<lsp::request::CodeLensResolve, _, _>(|lens, _| async move {
            Ok(lsp::CodeLens {
                command: Some(lsp::Command {
                    title: String::new(),
                    command: "noop".to_owned(),
                    arguments: None,
                }),
                ..lens
            })
        });

    cx.set_state("ˇfunction hello() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received the initial code lens request"
    );
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}",
            "a lens resolved to an empty title should render nothing"
        );
        assert_eq!(code_vision_line_count(editor), 0);
    });
}

#[gpui::test]
async fn test_code_vision_same_range_lenses_resolve_independently(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: Some(true),
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    // Two shallow lenses on the same range, distinguished only by `data`
    // — exactly the shape vtsls/TypeScript-LS uses for the
    // "references" + "implementations" pair on the same line.
    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            Ok(Some(vec![
                lsp::CodeLens {
                    range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                    command: None,
                    data: Some(serde_json::json!({"kind": "implementations"})),
                },
                lsp::CodeLens {
                    range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                    command: None,
                    data: Some(serde_json::json!({"kind": "references"})),
                },
            ]))
        });

    let resolve_calls = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    cx.lsp
        .set_request_handler::<lsp::request::CodeLensResolve, _, _>({
            let resolve_calls = resolve_calls.clone();
            move |lens, _| {
                let resolve_calls = resolve_calls.clone();
                async move {
                    let kind = lens
                        .data
                        .as_ref()
                        .and_then(|d| d.get("kind"))
                        .cloned()
                        .unwrap_or(serde_json::Value::Null);
                    resolve_calls.lock().push(kind.clone());
                    let title = match kind.as_str() {
                        Some("references") => "2 references",
                        Some("implementations") => "1 implementation",
                        _ => "",
                    };
                    Ok(lsp::CodeLens {
                        command: Some(lsp::Command {
                            title: title.to_owned(),
                            command: "noop".to_owned(),
                            arguments: None,
                        }),
                        ..lens
                    })
                }
            }
        });

    cx.set_state("ˇfunction hello() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received the initial code lens request"
    );
    cx.run_until_parked();

    let calls = resolve_calls.lock().clone();
    assert_eq!(
        calls.len(),
        2,
        "both same-range lenses should be resolved independently, got {calls:?}"
    );
    let kinds: Vec<&str> = calls.iter().filter_map(|v| v.as_str()).collect();
    assert_eq!(kinds.contains(&"references"), true);
    assert_eq!(kinds.contains(&"implementations"), true);

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [2 usages] [1 implementation]",
            "both same-range lenses should render, usages before implementations"
        );
    });
}

#[gpui::test]
async fn test_code_vision_hides_lens_resolved_without_command(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: Some(true),
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            Ok(Some(vec![lsp::CodeLens {
                range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                command: None,
                data: Some(serde_json::json!({"id": "lens_1"})),
            }]))
        });

    cx.lsp
        .set_request_handler::<lsp::request::CodeLensResolve, _, _>(|lens, _| async move {
            Ok(lsp::CodeLens {
                command: None,
                ..lens
            })
        });

    cx.set_state("ˇfunction hello() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received the initial code lens request"
    );
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}",
            "a lens resolved without a command should render nothing"
        );
        assert_eq!(code_vision_line_count(editor), 0);
    });
}

#[gpui::test]
async fn test_code_lens_disabled_by_default(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::Off);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: None,
            }),
            execute_command_provider: Some(lsp::ExecuteCommandOptions {
                commands: vec!["lens_cmd".to_string()],
                ..lsp::ExecuteCommandOptions::default()
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    cx.lsp
        .set_request_handler::<lsp::request::CodeLensRequest, _, _>(|_, _| async move {
            panic!("Should not request code lenses when disabled");
        });

    cx.set_state("ˇfunction hello() {}");
    cx.run_until_parked();

    cx.editor(|editor, _, _cx| {
        assert_eq!(
            editor.code_lens_enabled(),
            false,
            "code lens should not be enabled when setting is off"
        );
    });
}

#[gpui::test]
async fn test_code_vision_toggling(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: None,
            }),
            execute_command_provider: Some(lsp::ExecuteCommandOptions {
                commands: vec!["lens_cmd".to_string()],
                ..lsp::ExecuteCommandOptions::default()
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            Ok(Some(vec![lsp::CodeLens {
                range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                command: Some(lsp::Command {
                    title: "1 reference".to_owned(),
                    command: "lens_cmd".to_owned(),
                    arguments: None,
                }),
                data: None,
            }]))
        });

    cx.set_state("ˇfunction hello() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received a code lens request"
    );
    cx.run_until_parked();

    cx.editor(|editor, _, _cx| {
        assert_eq!(
            editor.code_lens_enabled(),
            true,
            "code lens should be enabled"
        );
        assert_eq!(
            code_vision_line_count(editor),
            1,
            "Should have one code vision line"
        );
    });

    cx.update_editor(|editor, _window, cx| {
        editor.clear_code_lenses(cx);
    });

    cx.editor(|editor, _, _cx| {
        assert_eq!(
            editor.code_lens_enabled(),
            false,
            "code lens should be disabled after clearing"
        );
        assert_eq!(code_vision_line_count(editor), 0);
    });
}

#[gpui::test]
async fn test_code_vision_resolves_again_only_after_typing_pauses(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: Some(true),
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            Ok(Some(vec![lsp::CodeLens {
                range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                command: None,
                data: Some(serde_json::json!({"id": "lens_1"})),
            }]))
        });
    let resolve_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let resolve_gate: Arc<Mutex<Option<futures::channel::oneshot::Receiver<()>>>> = Arc::default();
    cx.lsp
        .set_request_handler::<lsp::request::CodeLensResolve, _, _>({
            let resolve_count = resolve_count.clone();
            let resolve_gate = resolve_gate.clone();
            move |lens, _| {
                let count = resolve_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                let gate = resolve_gate.lock().take();
                async move {
                    if let Some(gate) = gate {
                        gate.await.ok();
                    }
                    Ok(lsp::CodeLens {
                        command: Some(lsp::Command {
                            title: format!("{count} references"),
                            command: "resolved_cmd".to_owned(),
                            arguments: None,
                        }),
                        ..lens
                    })
                }
            }
        });
    let resolves = || resolve_count.load(std::sync::atomic::Ordering::SeqCst);

    cx.set_state("ˇfunction hello() {}\nfunction world() {}");
    assert!(code_lens_request.next().await.is_some());
    cx.run_until_parked();
    assert_eq!(resolves(), 1, "the first lenses resolve right away");

    for typed in ["a", "b"] {
        cx.update_editor(|editor, window, cx| {
            editor.move_to_end(&crate::actions::MoveToEnd, window, cx);
            editor.handle_input(typed, window, cx);
        });
        cx.executor()
            .advance_clock(LSP_REQUEST_DEBOUNCE_TIMEOUT + Duration::from_millis(10));
        assert!(code_lens_request.next().await.is_some());
        cx.run_until_parked();
        assert_eq!(
            resolves(),
            1,
            "lenses refetched while typing are not resolved again yet"
        );
    }
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [1 usage]\nfunction world() {}ab",
            "the previous hint stays while typing"
        );
    });

    cx.executor().advance_clock(CODE_LENS_RESOLVE_DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(resolves(), 2, "a pause in typing resolves the lenses once");
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [2 usages]\nfunction world() {}ab"
        );
    });

    let (release_resolve, gate) = futures::channel::oneshot::channel::<()>();
    *resolve_gate.lock() = Some(gate);
    cx.update_editor(|editor, window, cx| {
        editor.handle_input("c", window, cx);
    });
    cx.executor()
        .advance_clock(LSP_REQUEST_DEBOUNCE_TIMEOUT + Duration::from_millis(10));
    assert!(code_lens_request.next().await.is_some());
    cx.run_until_parked();
    cx.executor().advance_clock(CODE_LENS_RESOLVE_DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(resolves(), 3, "the third resolve is in flight");

    cx.update_editor(|editor, window, cx| {
        editor.handle_input("d", window, cx);
    });
    cx.run_until_parked();
    release_resolve.send(()).ok();
    cx.run_until_parked();
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [2 usages]\nfunction world() {}abcd",
            "a resolve for text that changed since is dropped"
        );
    });
}

#[gpui::test]
async fn test_code_vision_resolves_unresolved_lenses(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: Some(true),
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            Ok(Some(vec![
                lsp::CodeLens {
                    range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                    command: None,
                    data: Some(serde_json::json!({"id": "lens_1"})),
                },
                lsp::CodeLens {
                    range: lsp::Range::new(lsp::Position::new(1, 0), lsp::Position::new(1, 19)),
                    command: None,
                    data: Some(serde_json::json!({"id": "lens_2"})),
                },
            ]))
        });

    cx.lsp
        .set_request_handler::<lsp::request::CodeLensResolve, _, _>(|lens, _| async move {
            let id = lens
                .data
                .as_ref()
                .and_then(|d| d.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let title = match id {
                "lens_1" => "3 references",
                "lens_2" => "1 implementation",
                _ => "unknown",
            };
            Ok(lsp::CodeLens {
                command: Some(lsp::Command {
                    title: title.to_owned(),
                    command: format!("resolved_{id}"),
                    arguments: None,
                }),
                ..lens
            })
        });

    cx.set_state("ˇfunction hello() {}\nfunction world() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received a code lens request"
    );
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [3 usages]\nfunction world() {}  [1 implementation]",
            "Unresolved lenses should have been resolved and displayed"
        );
    });
}
