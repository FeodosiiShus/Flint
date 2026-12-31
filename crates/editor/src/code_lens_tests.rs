use std::{ops::Range, sync::Arc, time::Duration};

use ::git::{
    blame::{Blame, BlameEntry},
    repository::repo_path,
};
use collections::{HashMap, HashSet};
use futures::{StreamExt, channel::mpsc::UnboundedReceiver};
use gpui::{Modifiers, Pixels, TestAppContext, UpdateGlobal as _, px};
use indoc::indoc;
use parking_lot::Mutex;
use settings::{CodeLens, SettingsStore};
use util::path;

use multi_buffer::{MultiBufferRow, ToPoint as _};
use text::Point;

use super::{CODE_VISION_GAP, CodeVisionKind, LENS_APPLIES, LENS_SYNTAX_LOOKUPS};
use crate::{
    DisplayPoint, DisplayRow, Editor, LSP_REQUEST_DEBOUNCE_TIMEOUT,
    display_map::ToDisplayPoint as _,
    editor_tests::{init_test, update_test_editor_settings},
    hover_links::{ShowUsagesOfLocations, UsageLocations, UsageLocationsKind},
    test::editor_lsp_test_context::EditorLspTestContext,
};

const SHOW_USAGES_LENS_SOURCE: &str = indoc! {"
    ˇfunction hello() {}
    const first = 1;
    const second = 2;
    const third = 3;
    const fourth = 4;
    const fifth = 5;
    const sixth = 6;
    const seventh = 7;
    const eighth = 8;
    const ninth = 9;
    hello();
"};

const MEMBER_LENS_SOURCE: &str = indoc! {"
    ˇinterface QaseReporterOptions {
      readonly qaseCode: string;
      qaseUrl?: string;
    }
    class QaseReporter {
      private options: QaseReporterOptions;
      constructor(options: QaseReporterOptions) {
        this.options = options;
      }
      report(): void {}
    }
    enum Status {
      Passed,
      Failed = 1,
    }
"};

const MEMBER_LENSES: [(u32, u32, &str, &str); 11] = [
    (0, 10, "references", "1 reference"),
    (0, 10, "implementations", "0 implementations"),
    (1, 11, "references", "3 references"),
    (2, 2, "references", "1 reference"),
    (4, 6, "references", "0 references"),
    (5, 10, "references", "2 references"),
    (6, 2, "references", "0 references"),
    (9, 2, "references", "2 references"),
    (11, 5, "references", "1 reference"),
    (12, 2, "references", "4 references"),
    (13, 2, "references", "1 reference"),
];

const CODE_AUTHOR_SOURCE: &str = indoc! {"
    ˇinterface QaseReporterOptions {
      readonly qaseCode: string;
    }

    class QaseReporter {
      constructor(private readonly options: QaseReporterOptions) {

        this.options.qaseCode;
      }
    }
"};

const CODE_AUTHOR_LENSES: [(u32, u32, &str); 4] = [
    (0, 10, "1 reference"),
    (1, 11, "3 references"),
    (4, 6, "0 references"),
    (5, 2, "0 references"),
];

const MAIN_AUTHOR: &str = "Oleksandr Kreminskyi";

async fn show_usages_lens_context(
    cx: &mut TestAppContext,
) -> (EditorLspTestContext, Vec<lsp::Location>) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: None,
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let uri = cx.buffer_lsp_url.clone();
    let usage_locations = vec![
        lsp::Location {
            uri: uri.clone(),
            range: lsp::Range::new(lsp::Position::new(0, 9), lsp::Position::new(0, 14)),
        },
        lsp::Location {
            uri: uri.clone(),
            range: lsp::Range::new(lsp::Position::new(10, 0), lsp::Position::new(10, 5)),
        },
    ];
    let lens_arguments = vec![
        serde_json::to_value(&uri).unwrap(),
        serde_json::to_value(lsp::Position::new(0, 9)).unwrap(),
        serde_json::to_value(&usage_locations).unwrap(),
    ];
    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| {
            let lens_arguments = lens_arguments.clone();
            async move {
                Ok(Some(vec![lsp::CodeLens {
                    range: lsp::Range::new(lsp::Position::new(0, 9), lsp::Position::new(0, 14)),
                    command: Some(lsp::Command {
                        title: "2 references".to_owned(),
                        command: "editor.action.showReferences".to_owned(),
                        arguments: Some(lens_arguments),
                    }),
                    data: None,
                }]))
            }
        });

    cx.set_state(SHOW_USAGES_LENS_SOURCE);
    assert!(
        code_lens_request.next().await.is_some(),
        "should have received a code lens request"
    );
    cx.run_until_parked();
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            SHOW_USAGES_LENS_SOURCE.replace("ˇ", "").replacen(
                "function hello() {}",
                "function hello() {}  [2 usages]",
                1
            ),
            "the references lens should render as a usages hint after the declaration line"
        );
    });
    (cx, usage_locations)
}

fn record_show_usages(cx: &mut EditorLspTestContext) -> Arc<Mutex<Vec<Arc<UsageLocations>>>> {
    let dispatched: Arc<Mutex<Vec<Arc<UsageLocations>>>> = Arc::default();
    cx.update_editor(|editor, _, cx| {
        let dispatched = dispatched.clone();
        editor
            .register_action(move |action: &ShowUsagesOfLocations, _, _| {
                dispatched.lock().push(action.0.clone());
            })
            .detach();
        cx.notify();
    });
    cx.run_until_parked();
    dispatched
}

fn code_vision_click_position(cx: &mut EditorLspTestContext, row: u32) -> gpui::Point<Pixels> {
    let line_end = cx.update_editor(|editor, window, cx| {
        let snapshot = editor.snapshot(window, cx);
        let line_len = snapshot.buffer_snapshot().line_len(MultiBufferRow(row));
        Point::new(row, line_len).to_display_point(&snapshot)
    });
    let line_end_position = cx.pixel_position_for(line_end);
    gpui::point(
        line_end_position.x + CODE_VISION_GAP + px(10.),
        line_end_position.y,
    )
}

fn click_code_vision(cx: &mut EditorLspTestContext, row: u32) -> gpui::Point<Pixels> {
    let click_position = code_vision_click_position(cx, row);
    cx.simulate_mouse_move(click_position, None, Modifiers::none());
    cx.simulate_click(click_position, Modifiers::none());
    cx.run_until_parked();
    click_position
}

#[test]
fn test_code_vision_texts_follow_intellij_usages_telescope() {
    let expectations = [
        ("0 references", Some("no usages")),
        ("1 reference", Some("1 usage")),
        ("2 references", Some("2 usages")),
        ("17 references", Some("17 usages")),
        ("0 implementations", None),
        ("1 implementation", Some("1 implementation")),
        ("3 implementations", Some("3 implementations")),
        ("▶ Run", Some("▶ Run")),
        ("Debug", Some("Debug")),
        ("2 tests", Some("2 tests")),
    ];
    for (title, expected_text) in expectations {
        let text = CodeVisionKind::for_title(title).text(title);
        assert_eq!(
            text.as_ref().map(|text| text.as_str()),
            expected_text,
            "unexpected code vision text for lens title {title:?}"
        );
    }
}

async fn code_author_context(
    cx: &mut TestAppContext,
) -> (EditorLspTestContext, UnboundedReceiver<()>) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });
    cx.update(|cx| {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings
                    .git
                    .get_or_insert_default()
                    .inline_blame
                    .get_or_insert_default()
                    .enabled = Some(false);
            });
        });
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: None,
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let fs = cx.update_editor(|editor, _, cx| {
        editor
            .project()
            .expect("the code author test editor should belong to a project")
            .read(cx)
            .fs()
            .as_fake()
    });
    fs.set_blame_for_repo(
        &EditorLspTestContext::root_path().join(".git"),
        vec![(
            repo_path("dir/file.ts"),
            Blame {
                entries: vec![
                    authored_blame_entry("1b1b1b", 0..6, MAIN_AUTHOR),
                    authored_blame_entry("2c2c2c", 6..7, "Alice Example"),
                    authored_blame_entry("1b1b1b", 7..11, MAIN_AUTHOR),
                ],
                ..Blame::default()
            },
        )],
    );

    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(|_, _, _| async {
            Ok(Some(
                CODE_AUTHOR_LENSES
                    .iter()
                    .map(|(row, column, title)| lsp::CodeLens {
                        range: lsp::Range::new(
                            lsp::Position::new(*row, *column),
                            lsp::Position::new(*row, *column),
                        ),
                        command: Some(lsp::Command {
                            title: title.to_string(),
                            command: String::new(),
                            arguments: None,
                        }),
                        data: None,
                    })
                    .collect(),
            ))
        });

    cx.set_state(CODE_AUTHOR_SOURCE);
    cx.set_head_text(&CODE_AUTHOR_SOURCE.replace("ˇ", ""));
    assert!(
        code_lens_request.next().await.is_some(),
        "should have received a code lens request"
    );
    cx.run_until_parked();
    (cx, code_lens_request)
}

fn code_vision_with_authors_text(cx: &mut EditorLspTestContext) -> String {
    cx.update_editor(|editor, window, cx| {
        let snapshot = editor.snapshot(window, cx);
        let display_snapshot = &snapshot.display_snapshot;
        let all_rows = DisplayRow(0)..DisplayRow(display_snapshot.max_point().row().0 + 1);
        let hints_by_row = editor
            .code_vision_lines_in_rows(display_snapshot, all_rows, cx)
            .into_iter()
            .map(|(display_row, line)| {
                let hints = line
                    .entries
                    .iter()
                    .map(|entry| format!("[{}]", entry.text))
                    .chain(line.author.iter().map(|author| {
                        if author.show_icon {
                            format!("[author: {}]", author.text)
                        } else {
                            format!("[{}]", author.text)
                        }
                    }))
                    .collect::<Vec<_>>()
                    .join(" ");
                let buffer_row = DisplayPoint::new(display_row, 0)
                    .to_point(display_snapshot)
                    .row;
                (buffer_row, hints)
            })
            .collect::<HashMap<_, _>>();
        editor
            .buffer()
            .read(cx)
            .snapshot(cx)
            .text()
            .split('\n')
            .enumerate()
            .map(|(row, line_text)| match hints_by_row.get(&(row as u32)) {
                Some(hints) => format!("{line_text}  {hints}"),
                None => line_text.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

#[gpui::test]
async fn test_code_vision_shows_code_author_after_usages(cx: &mut TestAppContext) {
    let (mut cx, mut code_lens_request) = code_author_context(cx).await;
    cx.update_editor(|editor, _, _| {
        assert!(
            editor.blame().is_some(),
            "code vision should start git blame for its code author hints"
        );
        assert!(
            !editor.show_git_blame_gutter(),
            "starting blame for code vision must not show the blame gutter"
        );
        assert!(
            !editor.show_git_blame_inline,
            "starting blame for code vision must not show inline blame"
        );
    });
    assert_eq!(
        code_vision_with_authors_text(&mut cx),
        indoc! {"
            interface QaseReporterOptions {  [1 usage] [author: Oleksandr Kreminskyi]
              readonly qaseCode: string;
            }

            class QaseReporter {  [no usages] [author: Oleksandr Kreminskyi]
              constructor(private readonly options: QaseReporterOptions) {  [no usages] [author: Oleksandr Kreminskyi]

                this.options.qaseCode;
              }
            }
        "},
        "declarations should end with their code author after the usages, while the interface \
         property and the blank row blamed on another author should add nothing"
    );

    cx.set_selections_state(indoc! {"
        interface QaseReporterOptions {
          readonly qaseCode: «stringˇ»;
        }

        class QaseReporter {
          constructor(private readonly options: QaseReporterOptions) {

            this.options.qaseCode;
          }
        }
    "});
    cx.update_editor(|editor, window, cx| editor.handle_input("number", window, cx));
    cx.executor()
        .advance_clock(LSP_REQUEST_DEBOUNCE_TIMEOUT + Duration::from_millis(50));
    assert!(
        code_lens_request.next().await.is_some(),
        "should have received another code lens request after the edit"
    );
    cx.run_until_parked();
    assert_eq!(
        code_vision_with_authors_text(&mut cx),
        indoc! {"
            interface QaseReporterOptions {  [1 usage] [author: Oleksandr Kreminskyi *]
              readonly qaseCode: number;
            }

            class QaseReporter {  [no usages] [author: Oleksandr Kreminskyi]
              constructor(private readonly options: QaseReporterOptions) {  [no usages] [author: Oleksandr Kreminskyi]

                this.options.qaseCode;
              }
            }
        "},
        "an uncommitted change inside the interface should mark only its author hint as modified"
    );
}

#[gpui::test]
async fn test_code_vision_author_click_shows_git_blame_gutter(cx: &mut TestAppContext) {
    let (mut cx, _code_lens_request) = code_author_context(cx).await;
    cx.update_editor(|_, _, cx| cx.notify());
    cx.run_until_parked();

    let author_bounds = cx
        .debug_bounds("code_vision_author_0")
        .expect("the interface row should render its code author hint");
    cx.simulate_mouse_move(author_bounds.center(), None, Modifiers::none());
    cx.simulate_click(author_bounds.center(), Modifiers::none());
    cx.run_until_parked();

    cx.update_editor(|editor, _, _| {
        assert!(
            editor.show_git_blame_gutter(),
            "clicking the code author hint should annotate the file with the git blame gutter"
        );
        assert!(
            !editor.show_git_blame_inline,
            "clicking the code author hint must not turn on inline blame"
        );
    });
    cx.assert_editor_state(CODE_AUTHOR_SOURCE);
}

#[gpui::test]
async fn test_code_vision_click_dispatches_lens_locations(cx: &mut TestAppContext) {
    let (mut cx, usage_locations) = show_usages_lens_context(cx).await;
    let dispatched = record_show_usages(&mut cx);

    let click_position = click_code_vision(&mut cx, 0);

    let dispatched = dispatched.lock().drain(..).collect::<Vec<_>>();
    assert_eq!(
        dispatched.len(),
        1,
        "clicking a usages hint should hand its locations to Show Usages exactly once"
    );
    let usages = &dispatched[0];
    assert_eq!(usages.locations, usage_locations);
    assert_eq!(usages.kind, UsageLocationsKind::References);
    assert_eq!(
        usages.popup_position, click_position,
        "the popup should open where the hint was clicked"
    );
    assert_eq!(usages.server_id, cx.lsp.server.server_id());
    assert_eq!(usages.editor, cx.editor.downgrade());
    let symbol_point = cx.editor(|editor, _, cx| {
        usages
            .symbol_position
            .to_point(&editor.buffer().read(cx).snapshot(cx))
    });
    assert_eq!(
        symbol_point,
        Point::new(0, 9),
        "the symbol position should come from the lens command's position argument"
    );
    let editor_count =
        cx.update_workspace(|workspace, _, cx| workspace.items_of_type::<Editor>(cx).count());
    assert_eq!(
        editor_count, 1,
        "the references multibuffer must not open when Show Usages handles the hint"
    );
    cx.assert_editor_state(SHOW_USAGES_LENS_SOURCE);
}

#[gpui::test]
async fn test_code_vision_click_without_handler_opens_multibuffer(cx: &mut TestAppContext) {
    let (mut cx, _) = show_usages_lens_context(cx).await;

    click_code_vision(&mut cx, 0);

    let original_editor = cx.editor.clone();
    let opened_titles = cx.update_workspace(|workspace, _, cx| {
        workspace
            .items_of_type::<Editor>(cx)
            .filter(|editor| *editor != original_editor)
            .map(|editor| editor.read(cx).buffer().read(cx).title(cx).into_owned())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        opened_titles,
        vec!["Definitions for hello".to_string()],
        "without a Show Usages handler the hint should keep opening the locations multibuffer"
    );
}

#[gpui::test]
async fn test_code_vision_no_usages_click_dispatches_empty_locations(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            code_lens_provider: Some(lsp::CodeLensOptions {
                resolve_provider: None,
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            Ok(Some(vec![lsp::CodeLens {
                range: lsp::Range::new(lsp::Position::new(0, 9), lsp::Position::new(0, 14)),
                command: Some(lsp::Command {
                    title: "0 references".to_owned(),
                    command: String::new(),
                    arguments: None,
                }),
                data: None,
            }]))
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
            "function hello() {}  [no usages]\nfunction world() {}",
            "a references lens without usages should render the IntelliJ no usages hint"
        );
    });

    let dispatched = record_show_usages(&mut cx);
    let click_position = click_code_vision(&mut cx, 0);

    let dispatched = dispatched.lock().drain(..).collect::<Vec<_>>();
    assert_eq!(
        dispatched.len(),
        1,
        "clicking a no usages hint should still ask Show Usages for its empty result"
    );
    let usages = &dispatched[0];
    assert!(
        usages.locations.is_empty(),
        "a no usages hint has no locations to hand over"
    );
    assert_eq!(usages.kind, UsageLocationsKind::References);
    assert_eq!(
        usages.popup_position, click_position,
        "the no usages hint should appear where the hint was clicked"
    );
    assert_eq!(usages.server_id, cx.lsp.server.server_id());
    let symbol_point = cx.editor(|editor, _, cx| {
        usages
            .symbol_position
            .to_point(&editor.buffer().read(cx).snapshot(cx))
    });
    assert_eq!(
        symbol_point,
        Point::new(0, 9),
        "the empty search should target the lens range start"
    );
    let editor_count =
        cx.update_workspace(|workspace, _, cx| workspace.items_of_type::<Editor>(cx).count());
    assert_eq!(editor_count, 1, "no multibuffer should open for no usages");
    cx.assert_editor_state("ˇfunction hello() {}\nfunction world() {}");
}

#[gpui::test]
async fn test_code_vision_renders_at_line_end_without_extra_rows(cx: &mut TestAppContext) {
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
            Ok(Some(vec![
                lsp::CodeLens {
                    range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                    command: Some(lsp::Command {
                        title: "2 references".to_owned(),
                        command: "lens_cmd".to_owned(),
                        arguments: None,
                    }),
                    data: None,
                },
                lsp::CodeLens {
                    range: lsp::Range::new(lsp::Position::new(1, 0), lsp::Position::new(1, 19)),
                    command: Some(lsp::Command {
                        title: "0 references".to_owned(),
                        command: "lens_cmd".to_owned(),
                        arguments: None,
                    }),
                    data: None,
                },
            ]))
        });

    cx.set_state("ˇfunction hello() {}\nfunction world() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received a code lens request"
    );
    cx.run_until_parked();

    cx.update_editor(|editor, _, cx| {
        assert_eq!(
            editor.code_lens_enabled(),
            true,
            "code lens should be enabled"
        );
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [2 usages]\nfunction world() {}  [no usages]",
            "both lenses should render as usages hints at the end of their lines"
        );
        assert_eq!(
            editor.display_text(cx),
            "function hello() {}\nfunction world() {}",
            "code vision hints must not add display rows or display text"
        );
        assert_eq!(
            editor.display_snapshot(cx).max_point().row(),
            DisplayRow(1),
            "code vision hints must not add display rows"
        );
    });
}

#[gpui::test]
async fn test_code_vision_skips_property_field_and_enum_member_lenses(cx: &mut TestAppContext) {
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
            Ok(Some(
                MEMBER_LENSES
                    .iter()
                    .map(|(row, column, kind, _)| lsp::CodeLens {
                        range: lsp::Range::new(
                            lsp::Position::new(*row, *column),
                            lsp::Position::new(*row, *column),
                        ),
                        command: None,
                        data: Some(serde_json::json!({ "row": row, "kind": kind })),
                    })
                    .collect(),
            ))
        });

    let resolved_rows = Arc::new(Mutex::new(HashSet::<u32>::default()));
    cx.lsp
        .set_request_handler::<lsp::request::CodeLensResolve, _, _>({
            let resolved_rows = resolved_rows.clone();
            move |lens, _| {
                let resolved_rows = resolved_rows.clone();
                async move {
                    let data = lens.data.clone().unwrap_or_default();
                    let row = data
                        .get("row")
                        .and_then(|row| row.as_u64())
                        .unwrap_or_default() as u32;
                    let kind = data
                        .get("kind")
                        .and_then(|kind| kind.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    resolved_rows.lock().insert(row);
                    let title = MEMBER_LENSES
                        .iter()
                        .find(|(lens_row, _, lens_kind, _)| *lens_row == row && *lens_kind == kind)
                        .map(|(_, _, _, title)| title.to_string())
                        .unwrap_or_default();
                    Ok(lsp::CodeLens {
                        command: Some(lsp::Command {
                            title,
                            command: String::new(),
                            arguments: None,
                        }),
                        ..lens
                    })
                }
            }
        });

    cx.set_state(MEMBER_LENS_SOURCE);
    assert!(
        code_lens_request.next().await.is_some(),
        "should have received a code lens request"
    );
    cx.run_until_parked();

    cx.update_editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            indoc! {"
                interface QaseReporterOptions {  [1 usage]
                  readonly qaseCode: string;
                  qaseUrl?: string;
                }
                class QaseReporter {  [no usages]
                  private options: QaseReporterOptions;
                  constructor(options: QaseReporterOptions) {  [no usages]
                    this.options = options;
                  }
                  report(): void {}  [2 usages]
                }
                enum Status {  [1 usage]
                  Passed,
                  Failed = 1,
                }
            "},
            "interface properties, class fields and enum members should get no hints, \
             zero implementations should stay hidden"
        );
        assert_eq!(
            editor.display_text(cx),
            MEMBER_LENS_SOURCE.replace("ˇ", ""),
            "code vision hints must not change the displayed text"
        );
    });
    assert_eq!(
        *resolved_rows.lock(),
        HashSet::from_iter([0, 4, 6, 9, 11]),
        "lenses on members without code vision should never be resolved"
    );
}

#[gpui::test]
async fn test_code_vision_refresh_requeries_open_document(cx: &mut TestAppContext) {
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

    let lens_title = Arc::new(Mutex::new("Initial lens".to_string()));
    let mut code_lens_request = cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>({
        let lens_title = lens_title.clone();
        move |_, _, _| {
            let lens_title = lens_title.clone();
            async move {
                let title = lens_title.lock().clone();
                Ok(Some(vec![lsp::CodeLens {
                    range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                    command: Some(lsp::Command {
                        title,
                        command: "lens_cmd".to_owned(),
                        arguments: None,
                    }),
                    data: None,
                }]))
            }
        }
    });

    cx.set_state("ˇfunction hello() {}\nfunction world() {}");
    assert!(
        code_lens_request.next().await.is_some(),
        "should have received the initial code lens request"
    );
    cx.run_until_parked();
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [Initial lens]\nfunction world() {}",
            "initial fetch should render the server title"
        );
    });

    *lens_title.lock() = "Refreshed lens".to_string();
    cx.lsp
        .request::<lsp::request::CodeLensRefresh>((), lsp::DEFAULT_LSP_REQUEST_TIMEOUT)
        .await
        .into_response()
        .expect("code lens refresh request failed");
    cx.executor()
        .advance_clock(LSP_REQUEST_DEBOUNCE_TIMEOUT * 2);
    cx.run_until_parked();
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [Refreshed lens]\nfunction world() {}",
            "refresh should update the displayed hint to the new server title"
        );
    });
}

#[gpui::test]
async fn test_code_vision_dynamic_registration_requeries_open_document(cx: &mut TestAppContext) {
    init_test(cx, |_| {});
    update_test_editor_settings(cx, &|settings| {
        settings.code_lens = Some(CodeLens::On);
    });

    // The server advertises no code lens capability up front; it registers
    // `textDocument/codeLens` dynamically only after the document is open.
    let mut cx = EditorLspTestContext::new_typescript(
        lsp::ServerCapabilities {
            execute_command_provider: Some(lsp::ExecuteCommandOptions {
                commands: vec!["lens_cmd".to_string()],
                ..lsp::ExecuteCommandOptions::default()
            }),
            ..lsp::ServerCapabilities::default()
        },
        cx,
    )
    .await;

    let _code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            Ok(Some(vec![lsp::CodeLens {
                range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                command: Some(lsp::Command {
                    title: "Dynamic lens".to_owned(),
                    command: "lens_cmd".to_owned(),
                    arguments: None,
                }),
                data: None,
            }]))
        });

    cx.set_state("ˇfunction hello() {}\nfunction world() {}");
    // Drain any debounced refresh scheduled before the capability exists, so
    // the post-registration re-query can only come from the dynamic
    // registration handling itself.
    cx.executor()
        .advance_clock(LSP_REQUEST_DEBOUNCE_TIMEOUT * 2);
    cx.run_until_parked();
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}\nfunction world() {}",
            "no hints should render before the capability is registered"
        );
    });

    cx.lsp
        .request::<lsp::request::RegisterCapability>(
            lsp::RegistrationParams {
                registrations: vec![lsp::Registration {
                    id: "code-lens".to_string(),
                    method: "textDocument/codeLens".to_string(),
                    register_options: Some(
                        serde_json::to_value(lsp::CodeLensOptions {
                            resolve_provider: None,
                        })
                        .unwrap(),
                    ),
                }],
            },
            lsp::DEFAULT_LSP_REQUEST_TIMEOUT,
        )
        .await
        .into_response()
        .expect("register capability request failed");
    cx.executor()
        .advance_clock(LSP_REQUEST_DEBOUNCE_TIMEOUT * 2);
    cx.run_until_parked();
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [Dynamic lens]\nfunction world() {}",
            "dynamic textDocument/codeLens registration should re-query and display hints for the open document"
        );
    });
}

#[gpui::test]
async fn test_code_vision_kept_across_refresh(cx: &mut TestAppContext) {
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

    cx.set_state("ˇfunction hello() {}\nfunction world() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received the initial code lens request"
    );
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [1 usage]\nfunction world() {}",
            "initial fetch should render the usages hint"
        );
    });

    cx.update_editor(|editor, window, cx| {
        editor.move_to_end(&crate::actions::MoveToEnd, window, cx);
        editor.handle_input("\n// trailing comment", window, cx);
    });
    cx.executor()
        .advance_clock(LSP_REQUEST_DEBOUNCE_TIMEOUT + Duration::from_millis(50));
    assert!(
        code_lens_request.next().await.is_some(),
        "should have received another code lens request after edit"
    );
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [1 usage]\nfunction world() {}\n// trailing comment",
            "the refreshed lens should keep rendering the same hint"
        );
    });
}

#[gpui::test]
async fn test_code_vision_kept_while_refetched_lenses_resolve(cx: &mut TestAppContext) {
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

    // The LSP returns shallow code lenses on every fetch; only `resolve`
    // populates the command/title. This is the realistic flow with
    // servers like rust-analyzer and exercises the path where each
    // post-edit refresh comes back unresolved before the resolve catches
    // up.
    let mut code_lens_request =
        cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(move |_, _, _| async {
            Ok(Some(vec![lsp::CodeLens {
                range: lsp::Range::new(lsp::Position::new(0, 0), lsp::Position::new(0, 19)),
                command: None,
                data: Some(serde_json::json!({"id": "lens_1"})),
            }]))
        });

    let resolve_gate: Arc<Mutex<Option<futures::channel::oneshot::Receiver<()>>>> = Arc::default();
    cx.lsp
        .set_request_handler::<lsp::request::CodeLensResolve, _, _>({
            let resolve_gate = resolve_gate.clone();
            move |lens, _| {
                let gate = resolve_gate.lock().take();
                async move {
                    if let Some(gate) = gate {
                        gate.await.ok();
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
            }
        });

    cx.set_state("ˇfunction hello() {}\nfunction world() {}");

    assert!(
        code_lens_request.next().await.is_some(),
        "should have received the initial code lens request"
    );
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [1 usage]\nfunction world() {}",
            "resolve should fill the hint with the server count"
        );
    });

    let (release_resolve, gate) = futures::channel::oneshot::channel::<()>();
    *resolve_gate.lock() = Some(gate);
    cx.update_editor(|editor, window, cx| {
        editor.move_to_end(&crate::actions::MoveToEnd, window, cx);
        editor.handle_input(" ", window, cx);
    });
    cx.executor()
        .advance_clock(LSP_REQUEST_DEBOUNCE_TIMEOUT + Duration::from_millis(50));
    assert!(
        code_lens_request.next().await.is_some(),
        "should have received another (shallow) code lens request after edit"
    );
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [1 usage]\nfunction world() {} ",
            "the previous hint should stay while the refetched lens is still resolving"
        );
    });

    release_resolve.send(()).ok();
    cx.run_until_parked();

    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_assertion_text(editor, cx),
            "function hello() {}  [1 usage]\nfunction world() {} ",
            "the resolved lens should keep rendering the same hint"
        );
    });
}

fn many_lenses_context(
    cx: &mut TestAppContext,
    declaration_count: u32,
    staggered: Arc<std::sync::Mutex<bool>>,
    resolved_lines: Arc<Mutex<Vec<u32>>>,
) -> impl Future<Output = (EditorLspTestContext, UnboundedReceiver<()>)> {
    async move {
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
        let mut code_lens_request = cx.set_request_handler::<lsp::request::CodeLensRequest, _, _>(
            move |_, _, _| async move {
                Ok(Some(
                    (0..declaration_count)
                        .map(|line| lsp::CodeLens {
                            range: lsp::Range::new(
                                lsp::Position::new(line, 0),
                                lsp::Position::new(line, 20),
                            ),
                            command: None,
                            data: Some(serde_json::json!({ "line": line })),
                        })
                        .collect(),
                ))
            },
        );
        let staggered_sequence = Arc::new(std::sync::atomic::AtomicU64::new(0));
        cx.lsp
            .set_request_handler::<lsp::request::CodeLensResolve, _, _>(move |lens, cx| {
                let resolved_lines = resolved_lines.clone();
                let staggered = staggered.clone();
                let staggered_sequence = staggered_sequence.clone();
                async move {
                    let line = lens
                        .data
                        .as_ref()
                        .and_then(|d| d.get("line"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as u32;
                    // The first phase answers after a fixed delay, like a
                    // real server, all at once. Once `staggered` is set,
                    // each answer waits longer than the one before it, so
                    // the answers arrive one after another, each on its
                    // own, like a server that resolves lenses one at a
                    // time. The delay comes from the answer's sequence
                    // number, not from the line, so no two answers share
                    // an expiration.
                    let is_staggered = *staggered
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    let delay = if is_staggered {
                        let sequence =
                            staggered_sequence.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        Duration::from_millis(10 + sequence * 10)
                    } else {
                        Duration::from_millis(10)
                    };
                    cx.background_executor().timer(delay).await;
                    resolved_lines.lock().push(line);
                    Ok(lsp::CodeLens {
                        command: Some(lsp::Command {
                            title: format!("{} references", line % 7),
                            command: format!("show_refs_{line}"),
                            arguments: None,
                        }),
                        ..lens
                    })
                }
            });
        let source = (0..declaration_count)
            .map(|index| format!("export const value{index} = {index}; // note {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        cx.set_state(&format!("ˇ{source}"));
        assert!(
            code_lens_request.next().await.is_some(),
            "should have received a code lens request"
        );
        (cx, code_lens_request)
    }
}

fn expected_usages_label(line: u32) -> String {
    match line % 7 {
        0 => "[no usages]".to_string(),
        1 => "[1 usage]".to_string(),
        count => format!("[{count} usages]"),
    }
}

#[gpui::test]
async fn test_code_vision_many_lenses_with_comments_resolve(cx: &mut TestAppContext) {
    // One exported constant and one trailing comment per line, like the
    // 40,000-declaration file in the report; the comments make the
    // grammar inject a syntax layer per line. Applying lenses looks up
    // each one's syntax node, so resolving them one by one and
    // re-applying all of them every time made opening the file freeze.
    let declaration_count = 300u32;
    let resolved_lines = Arc::new(Mutex::new(Vec::new()));
    let staggered = Arc::new(std::sync::Mutex::new(false));
    let (mut cx, _code_lens_request) = many_lenses_context(
        cx,
        declaration_count,
        staggered.clone(),
        resolved_lines.clone(),
    )
    .await;

    let lookups_before = LENS_SYNTAX_LOOKUPS.get();
    let applies_before = LENS_APPLIES.get();
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    let resolved_count = resolved_lines.lock().len();
    assert!(
        resolved_count >= 10,
        "expected the visible lenses to resolve, got {resolved_count}"
    );
    // One apply for the fetch plus one per finished batch. Applying
    // after every single resolve would be resolved_count + 1 applies.
    let applies = LENS_APPLIES.get() - applies_before;
    assert!(
        applies <= resolved_count,
        "resolving {resolved_count} lenses took {applies} applies; \
         resolved lenses must be applied together"
    );
    // One syntax lookup per lens per apply: the member filter and the
    // declaration range of a lens share one lookup.
    let lookups = LENS_SYNTAX_LOOKUPS.get() - lookups_before;
    assert!(
        lookups <= applies * declaration_count as usize + resolved_count,
        "resolving {resolved_count} lenses took {lookups} syntax lookups in \
         {applies} applies for {declaration_count} lenses; each lens's node \
         must be looked up once per apply"
    );
    cx.editor(|editor, _, cx| {
        assert_eq!(
            code_vision_line_count(editor),
            declaration_count as usize,
            "every declaration keeps its lens line"
        );
        let text = code_vision_assertion_text(editor, cx);
        let first = text.lines().next().unwrap_or_default();
        assert!(
            first.contains("[no usages]"),
            "first line should show its resolved lens, got: {first}"
        );
    });

    // Only visible lenses resolve, so scroll to the end for the last one.
    // From here the server answers one lens at a time, each answer 10 ms
    // after the previous one; the answers must be collected for a short
    // moment and applied together instead of one pass over all lenses
    // per answer, and the last ones must not be lost.
    *staggered
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
    let lookups_before = LENS_SYNTAX_LOOKUPS.get();
    let applies_before = LENS_APPLIES.get();
    let resolved_before = resolved_lines.lock().len();
    cx.update_editor(|editor, window, cx| {
        editor.move_to_end(&crate::actions::MoveToEnd, window, cx);
    });
    let expected_at_end = cx.editor(|editor, _, cx| {
        editor
            .visible_buffer_ranges(cx)
            .into_iter()
            .flat_map(|(buffer_snapshot, visible_range, _)| {
                (0..declaration_count)
                    .filter(|line| {
                        let offset = buffer_snapshot.point_to_offset(Point::new(*line, 0));
                        visible_range.start.0 <= offset && offset <= visible_range.end.0
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<HashSet<u32>>()
    });
    assert!(
        !expected_at_end.is_empty(),
        "expected some lines to be visible at the end"
    );
    // One answer every 10 ms, plus the 50 ms collect window for the last
    // batch: advance far enough for every visible lens to be answered
    // and applied, however many lines the test window shows.
    cx.executor().advance_clock(Duration::from_millis(
        100 + expected_at_end.len() as u64 * 10,
    ));
    cx.run_until_parked();
    let resolved_now = resolved_lines.lock().len() - resolved_before;
    assert!(
        resolved_now >= 10,
        "expected the lenses at the end to resolve, got {resolved_now}"
    );
    // No fetch in this window, so applying after every single resolve
    // would be exactly resolved_now applies; collecting the staggered
    // answers first must be clearly fewer.
    let applies = LENS_APPLIES.get() - applies_before;
    assert!(
        applies * 2 < resolved_now,
        "resolving {resolved_now} staggered lenses took {applies} applies; \
         the answers must be collected and applied together"
    );
    let lookups = LENS_SYNTAX_LOOKUPS.get() - lookups_before;
    assert!(
        lookups <= applies * declaration_count as usize + resolved_now,
        "resolving {resolved_now} lenses took {lookups} syntax lookups in \
         {applies} applies for {declaration_count} lenses; each lens's node \
         must be looked up once per apply"
    );
    cx.editor(|editor, _, cx| {
        let text = code_vision_assertion_text(editor, cx);
        for row in &expected_at_end {
            let expected = expected_usages_label(*row);
            let text_line = text.lines().nth(*row as usize).unwrap_or_default();
            assert!(
                text_line.contains(&expected),
                "line {row} should show its resolved lens {expected}, got: {text_line}"
            );
        }
    });
}

fn authored_blame_entry(sha: &str, rows: Range<u32>, author: &str) -> BlameEntry {
    BlameEntry {
        sha: sha.parse().unwrap(),
        range: rows,
        original_line_number: 0,
        author: Some(author.to_string()),
        author_mail: None,
        author_time: None,
        author_tz: None,
        committer_name: None,
        committer_email: None,
        committer_time: None,
        committer_tz: None,
        summary: None,
        previous: None,
        filename: "dir/file.ts".to_string(),
        boundary: false,
    }
}

pub(super) fn code_vision_line_count(editor: &Editor) -> usize {
    editor
        .code_lens
        .as_ref()
        .map_or(0, |state| state.lines.values().map(Vec::len).sum())
}

pub(super) fn code_vision_assertion_text(editor: &Editor, cx: &ui::App) -> String {
    let snapshot = editor.buffer().read(cx).snapshot(cx);
    let hints_by_row = editor
        .code_lens
        .as_ref()
        .map(|state| {
            state
                .lines
                .values()
                .flatten()
                .filter(|line| !line.entries.is_empty())
                .map(|line| {
                    let hints = line
                        .entries
                        .iter()
                        .map(|entry| format!("[{}]", entry.text))
                        .collect::<Vec<_>>()
                        .join(" ");
                    (line.position.to_point(&snapshot).row, hints)
                })
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default();
    snapshot
        .text()
        .split('\n')
        .enumerate()
        .map(|(row, line_text)| match hints_by_row.get(&(row as u32)) {
            Some(hints) => format!("{line_text}  {hints}"),
            None => line_text.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}
