use std::sync::{Arc, LazyLock};

use collections::HashSet;
use extension_host::{ExtensionSettings, ExtensionStore};
use gpui::{App, AppContext as _, Context, Entity, Global, WeakEntity};
use project::{Project, WorktreeId, buffer_store::BufferStoreEvent};
use server_activation::ServerActivationRule;
use settings::Settings as _;
use ui::{Color, IconName};
use workspace::{
    Workspace,
    notifications::{NotificationId, simple_message_notification::MessageNotification},
};
use worktree::PathChange;

/// The language support Flint installs from the extension registry once a project needs it,
/// like IntelliJ's bundled Java and .NET support. An extension brings the grammar and the
/// language server (jdtls, Roslyn), which then starts for the project's files.
const PROJECT_MARKER_EXTENSIONS: &[(&str, &str, &str, &[&str])] = &[
    (
        "csharp",
        "C#",
        "cs",
        &["**/*.sln", "**/*.slnx", "**/*.csproj"],
    ),
    (
        "java",
        "Java",
        "java",
        &[
            "**/pom.xml",
            "**/build.gradle",
            "**/build.gradle.kts",
            "**/settings.gradle",
            "**/settings.gradle.kts",
        ],
    ),
];

struct ProjectMarkerExtension {
    extension_id: &'static str,
    language_name: &'static str,
    source_suffix: &'static str,
    markers: ServerActivationRule,
}

/// Extensions already requested in this session, so a failed download is not retried for
/// every file event.
#[derive(Default)]
struct RequestedMarkerInstalls(HashSet<&'static str>);

/// Requested extensions that could not be installed. Opening a file of their language, or the
/// button of the notification, tries again.
#[derive(Default)]
struct FailedMarkerInstalls(HashSet<&'static str>);

impl Global for FailedMarkerInstalls {}

struct MarkerInstallNotification;

impl Global for RequestedMarkerInstalls {}

static PROJECT_MARKER_RULES: LazyLock<Vec<ProjectMarkerExtension>> = LazyLock::new(|| {
    PROJECT_MARKER_EXTENSIONS
        .iter()
        .map(
            |&(extension_id, language_name, source_suffix, markers)| ProjectMarkerExtension {
                extension_id,
                language_name,
                source_suffix,
                markers: ServerActivationRule::new(markers, &[]),
            },
        )
        .collect()
});

pub(crate) fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, window, cx| {
        if window.is_none() {
            return;
        }
        watch_project_markers(workspace.project().clone(), cx);
    })
    .detach();
}

fn is_missing(extension: &ProjectMarkerExtension, cx: &App) -> bool {
    let extension_store = ExtensionStore::global(cx).read(cx);
    ExtensionSettings::get_global(cx).should_auto_install(extension.extension_id)
        && !extension_store
            .installed_extensions()
            .contains_key(extension.extension_id)
        && !extension_store
            .outstanding_operations()
            .contains_key(extension.extension_id)
}

fn pending_marker_extensions(cx: &App) -> Vec<&'static ProjectMarkerExtension> {
    let requested = cx.try_global::<RequestedMarkerInstalls>();
    PROJECT_MARKER_RULES
        .iter()
        .filter(|extension| {
            is_missing(extension, cx)
                && !requested.is_some_and(|requested| requested.0.contains(extension.extension_id))
        })
        .collect()
}

/// Installs the extension and tells the user when that fails. Retries that the user didn't ask
/// for are quiet, because the same failure was already shown.
fn install_marker_extension(
    extension: &'static ProjectMarkerExtension,
    is_quiet: bool,
    workspace: WeakEntity<Workspace>,
    cx: &mut App,
) {
    let extension_id = extension.extension_id;
    cx.default_global::<RequestedMarkerInstalls>()
        .0
        .insert(extension_id);
    cx.default_global::<FailedMarkerInstalls>()
        .0
        .remove(extension_id);
    let install = ExtensionStore::global(cx).update(cx, |extension_store, cx| {
        extension_store.install_latest_extension(Arc::from(extension_id), cx)
    });
    cx.spawn(async move |cx| {
        let result = install.await;
        if let Err(error) = &result {
            log::error!("failed to install extension {extension_id}: {error:#}");
            cx.update(|cx| {
                cx.default_global::<FailedMarkerInstalls>()
                    .0
                    .insert(extension_id)
            });
        }
        workspace
            .update(cx, |workspace, cx| {
                let notification_id =
                    NotificationId::composite::<MarkerInstallNotification>(extension_id);
                match result {
                    Ok(()) => workspace.dismiss_notification(&notification_id, cx),
                    Err(_) if is_quiet => {}
                    Err(error) => {
                        show_install_error(workspace, notification_id, extension, &error, cx)
                    }
                }
            })
            .ok(); // The window may be closed by now.
    })
    .detach();
}

fn show_install_error(
    workspace: &mut Workspace,
    notification_id: NotificationId,
    extension: &'static ProjectMarkerExtension,
    error: &anyhow::Error,
    cx: &mut Context<Workspace>,
) {
    let language_name = extension.language_name;
    let message = format!("Couldn't install {language_name} support: {error:#}");
    let workspace_handle = cx.weak_entity();
    workspace.show_notification(notification_id, cx, |cx| {
        cx.new(|cx| {
            MessageNotification::new(message.clone(), cx)
                .content_icon(IconName::XCircle, Color::Custom(ui::danger_color(cx)))
                .copy_text(message)
                .show_suppress_button(false)
                .secondary_content(format!(
                    "Flint tries again when you open a {language_name} file."
                ))
                .primary_message("Try Again")
                .primary_on_click(move |_, cx| {
                    if is_missing(extension, cx) {
                        install_marker_extension(extension, false, workspace_handle.clone(), cx);
                    }
                })
        })
    });
}

fn retry_failed_install_for_opened_file(
    path: &str,
    workspace: WeakEntity<Workspace>,
    cx: &mut App,
) {
    let Some((_, suffix)) = path.rsplit_once('.') else {
        return;
    };
    for extension in PROJECT_MARKER_RULES.iter() {
        if extension.source_suffix == suffix
            && cx
                .try_global::<FailedMarkerInstalls>()
                .is_some_and(|failed| failed.0.contains(extension.extension_id))
            && is_missing(extension, cx)
        {
            install_marker_extension(extension, true, workspace.clone(), cx);
        }
    }
}

fn install_extensions_for_marker_paths<'a>(
    paths: impl Iterator<Item = &'a str>,
    workspace: &WeakEntity<Workspace>,
    cx: &mut App,
) {
    let mut pending = pending_marker_extensions(cx);
    let mut matched = Vec::new();
    for path in paths {
        if pending.is_empty() {
            break;
        }
        pending.retain(|extension| {
            let is_match = extension.markers.matches_workspace_file(path);
            if is_match {
                matched.push(*extension);
            }
            !is_match
        });
    }
    for extension in matched {
        install_marker_extension(extension, false, workspace.clone(), cx);
    }
}

fn install_extensions_for_worktree(
    project: &Entity<Project>,
    worktree_id: WorktreeId,
    workspace: &WeakEntity<Workspace>,
    cx: &mut App,
) {
    let Some(worktree) = project.read(cx).worktree_for_id(worktree_id, cx) else {
        return;
    };
    let snapshot = worktree.read(cx).snapshot();
    install_extensions_for_marker_paths(
        snapshot
            .entries(false, 0)
            .filter(|entry| entry.is_file())
            .map(|entry| entry.path.as_unix_str()),
        workspace,
        cx,
    );
}

fn watch_project_markers(project: Entity<Project>, cx: &mut Context<Workspace>) {
    if project.read(cx).is_via_collab() {
        return;
    }

    let workspace = cx.weak_entity();
    let buffer_store = project.read(cx).buffer_store().clone();
    cx.subscribe(&buffer_store, {
        let workspace = workspace.clone();
        move |_, _, event, cx| {
            if let BufferStoreEvent::BufferAdded(buffer) = event
                && let Some(file) = buffer.read(cx).file().cloned()
            {
                let path = file.path().as_unix_str();
                retry_failed_install_for_opened_file(path, workspace.clone(), cx);
            }
        }
    })
    .detach();

    let subscribed_workspace = workspace.clone();
    cx.subscribe(&project, move |_, project, event, cx| match event {
        project::Event::WorktreeAdded(worktree_id) => {
            install_extensions_for_worktree(&project, *worktree_id, &subscribed_workspace, cx);
        }
        project::Event::WorktreeUpdatedEntries(_, changes) => {
            install_extensions_for_marker_paths(
                changes
                    .iter()
                    .filter(|(_, _, change)| *change != PathChange::Removed)
                    .map(|(path, _, _)| path.as_unix_str()),
                &subscribed_workspace,
                cx,
            );
        }
        _ => {}
    })
    .detach();

    let worktree_ids = project
        .read(cx)
        .worktrees(cx)
        .map(|worktree| worktree.read(cx).id())
        .collect::<Vec<_>>();
    for worktree_id in worktree_ids {
        install_extensions_for_worktree(&project, worktree_id, &workspace, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_compression::futures::bufread::GzipEncoder;
    use extension::ExtensionHostProxy;
    use extension_host::RELOAD_DEBOUNCE_DURATION;
    use futures::{AsyncReadExt as _, io::BufReader};
    use gpui::{BorrowAppContext as _, Modifiers, TestAppContext, VisualTestContext};
    use http_client::Response;
    use serde_json::json;
    use settings::SettingsStore;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use util::path;
    use workspace::AppState;

    #[test]
    fn marker_install_covers_csharp_and_java() {
        let extension_ids = PROJECT_MARKER_RULES
            .iter()
            .map(|extension| extension.extension_id)
            .collect::<Vec<_>>();
        assert_eq!(extension_ids, vec!["csharp", "java"]);
        assert!(
            PROJECT_MARKER_RULES
                .iter()
                .all(|extension| extension.markers.has_workspace_files())
        );
    }

    #[test]
    fn dotnet_solutions_and_projects_ask_for_csharp() {
        for path in [
            "App.sln",
            "App.slnx",
            "App.csproj",
            "src/Api/Api.csproj",
            "nested/deep/Solution.sln",
        ] {
            assert_eq!(marker_extension_ids(path), vec!["csharp"], "{path}");
        }
    }

    #[test]
    fn maven_and_gradle_projects_ask_for_java() {
        for path in [
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
            "services/api/pom.xml",
            "services/api/build.gradle.kts",
        ] {
            assert_eq!(marker_extension_ids(path), vec!["java"], "{path}");
        }
    }

    #[test]
    fn source_files_and_lookalikes_ask_for_nothing() {
        for path in [
            "Program.cs",
            "Main.java",
            "README.md",
            "Cargo.toml",
            "package.json",
            "tsconfig.json",
            "xpom.xml",
            "pom.xml.bak",
            "build.gradle.bak",
            "csproj",
            "src/sln",
        ] {
            assert_eq!(marker_extension_ids(path), Vec::<&str>::new(), "{path}");
        }
    }

    #[gpui::test]
    fn the_default_settings_install_java_and_csharp_and_keep_their_servers_small(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
            let auto_install = &ExtensionSettings::get_global(cx).auto_install_extensions;
            assert_eq!(auto_install.get("java"), Some(&true));
            assert_eq!(auto_install.get("csharp"), Some(&true));
            let jdtls = project::project_settings::ProjectSettings::get_global(cx)
                .lsp
                .get(&language::LanguageServerName::new_static("jdtls"))
                .cloned()
                .expect("Flint configures jdtls");
            let settings = jdtls.settings.expect("jdtls has default settings");
            assert_eq!(settings.pointer("/min_memory"), Some(&"100m".into()));
            assert_eq!(settings.pointer("/max_memory"), Some(&"2G".into()));
            assert_eq!(
                settings.pointer("/jdk_auto_download"),
                None,
                "Corretto downloads fail, so a missing JDK must be reported as missing"
            );
            let java_options = jdtls
                .binary
                .and_then(|binary| binary.env)
                .and_then(|env| env.get("JDK_JAVA_OPTIONS").cloned())
                .unwrap_or_default();
            assert!(
                java_options.contains("-XX:+UseParallelGC"),
                "{java_options}"
            );
            let roslyn_env = project::project_settings::ProjectSettings::get_global(cx)
                .lsp
                .get(&language::LanguageServerName::new_static("roslyn"))
                .and_then(|roslyn| roslyn.binary.clone())
                .and_then(|binary| binary.env)
                .unwrap_or_default();
            assert_eq!(
                roslyn_env.get("DOTNET_gcServer").map(String::as_str),
                Some("0"),
                "Roslyn uses the workstation collector"
            );
        });
    }

    #[gpui::test]
    async fn a_dotnet_project_installs_csharp(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        let cx = open_workspace_with_tree(
            &app_state,
            json!({ "src": { "App.csproj": "<Project />" } }),
            cx,
        )
        .await;

        assert_eq!(requested_marker_extensions(cx), vec!["csharp"]);
    }

    #[gpui::test]
    async fn a_nested_gradle_build_installs_java(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        let cx = open_workspace_with_tree(
            &app_state,
            json!({ "services": { "api": { "build.gradle.kts": "" } } }),
            cx,
        )
        .await;

        assert_eq!(requested_marker_extensions(cx), vec!["java"]);
    }

    #[gpui::test]
    async fn a_mixed_project_installs_every_extension_it_needs(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        let cx = open_workspace_with_tree(
            &app_state,
            json!({ "App.sln": "", "pom.xml": "<project />", "web": { "package.json": "{}" } }),
            cx,
        )
        .await;

        assert_eq!(requested_marker_extensions(cx), vec!["csharp", "java"]);
    }

    #[gpui::test]
    async fn source_files_without_a_build_file_install_nothing(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        let cx = open_workspace_with_tree(
            &app_state,
            json!({ "Program.cs": "", "Main.java": "", "index.ts": "" }),
            cx,
        )
        .await;

        assert_eq!(requested_marker_extensions(cx), Vec::<&str>::new());
    }

    #[gpui::test]
    async fn an_extension_set_to_false_is_never_installed(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        cx.update(|cx| {
            cx.update_global::<SettingsStore, _>(|store, cx| {
                store.update_user_settings(cx, |content| {
                    content
                        .extension
                        .auto_install_extensions
                        .insert(Arc::from("csharp"), false);
                });
            });
        });
        let cx = open_workspace_with_tree(
            &app_state,
            json!({ "App.sln": "", "pom.xml": "<project />" }),
            cx,
        )
        .await;

        assert_eq!(requested_marker_extensions(cx), vec!["java"]);
    }

    #[gpui::test]
    async fn an_installed_extension_is_not_installed_again(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        app_state
            .fs
            .as_fake()
            .insert_tree(
                paths::extensions_dir().join("installed").join("csharp"),
                json!({
                    "extension.toml": "id = \"csharp\"\nname = \"C#\"\nversion = \"0.0.1\"\nschema_version = 1\n",
                }),
            )
            .await;
        cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
        cx.run_until_parked();
        let cx = open_workspace_with_tree(
            &app_state,
            json!({ "App.sln": "", "pom.xml": "<project />" }),
            cx,
        )
        .await;

        assert_eq!(requested_marker_extensions(cx), vec!["java"]);
    }

    #[gpui::test]
    async fn a_build_file_added_later_installs_its_extension(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        let cx = open_workspace_with_tree(&app_state, json!({ "index.ts": "" }), cx).await;
        assert_eq!(requested_marker_extensions(cx), Vec::<&str>::new());

        app_state
            .fs
            .as_fake()
            .insert_file(path!("/root/pom.xml"), b"<project />".to_vec())
            .await;
        cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
        cx.run_until_parked();

        assert_eq!(requested_marker_extensions(cx), vec!["java"]);
    }

    #[gpui::test]
    async fn a_failed_download_is_shown_and_can_be_tried_again(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        let requests = Arc::new(AtomicUsize::new(0));
        let is_online = Arc::new(AtomicBool::new(false));
        let archive = java_extension_archive().await;
        app_state.client.http_client().as_fake().replace_handler({
            let requests = requests.clone();
            let is_online = is_online.clone();
            move |_, request| {
                let is_java = request.uri().path().contains("/extensions/java/");
                requests.fetch_add(usize::from(is_java), Ordering::SeqCst);
                let response = if is_online.load(Ordering::SeqCst) {
                    Ok(Response::new(archive.clone().into()))
                } else {
                    Err(anyhow::anyhow!("no network"))
                };
                async move { response }
            }
        });
        let cx = open_workspace_with_tree(
            &app_state,
            json!({ "pom.xml": "<project />", "A.java": "", "B.java": "", "notes.txt": "" }),
            cx,
        )
        .await;
        let workspace = cx
            .update(|window, _| window.root::<Workspace>())
            .flatten()
            .expect("the window shows the workspace");
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(notification_count(&workspace, cx), 1);

        let try_again = cx.debug_bounds("BALLOON_ACTION_0").expect("a button");
        cx.simulate_click(try_again.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        assert_eq!(notification_count(&workspace, cx), 1);

        app_state
            .fs
            .as_fake()
            .insert_file(path!("/root/pom.xml"), b"<project></project>".to_vec())
            .await;
        cx.run_until_parked();
        open_file(&workspace, path!("/root/notes.txt"), cx).await;
        assert_eq!(
            requests.load(Ordering::SeqCst),
            2,
            "other changes don't repeat the download"
        );

        open_file(&workspace, path!("/root/A.java"), cx).await;
        assert_eq!(requests.load(Ordering::SeqCst), 3);

        is_online.store(true, Ordering::SeqCst);
        open_file(&workspace, path!("/root/B.java"), cx).await;
        cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
        cx.run_until_parked();
        assert_eq!(requests.load(Ordering::SeqCst), 4);
        assert!(cx.read(|cx| {
            ExtensionStore::global(cx)
                .read(cx)
                .installed_extensions()
                .contains_key("java")
        }));
        assert_eq!(notification_count(&workspace, cx), 0);
    }

    async fn open_file(workspace: &Entity<Workspace>, path: &str, cx: &mut VisualTestContext) {
        workspace
            .update(cx, |workspace, cx| {
                workspace
                    .project()
                    .update(cx, |project, cx| project.open_local_buffer(path, cx))
            })
            .await
            .unwrap();
        cx.run_until_parked();
    }

    fn notification_count(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
        workspace.read_with(cx, |workspace, _| workspace.notification_ids().len())
    }

    async fn java_extension_archive() -> Vec<u8> {
        let manifest = b"id = \"java\"\nname = \"Java\"\nversion = \"1.0.0\"\nschema_version = 1\n";
        let mut tar = Vec::<u8>::new();
        let mut builder = async_tar::Builder::new(&mut tar);
        let mut header = async_tar::Header::new_gnu();
        header.set_size(manifest.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, "extension.toml", manifest.as_slice())
            .await
            .unwrap();
        builder.into_inner().await.unwrap();
        let mut archive = Vec::new();
        GzipEncoder::new(BufReader::new(tar.as_slice()))
            .read_to_end(&mut archive)
            .await
            .unwrap();
        archive
    }

    fn init_test(cx: &mut TestAppContext) -> Arc<AppState> {
        cx.update(|cx| {
            let app_state = AppState::test(cx);
            AppState::set_global(app_state.clone(), cx);
            cx.set_global(db::AppDatabase::test_new());
            release_channel::init(semver::Version::new(0, 0, 0), cx);
            extension::init(cx);
            extension_host::init(
                Arc::new(ExtensionHostProxy::new()),
                app_state.fs.clone(),
                app_state.client.clone(),
                app_state.node_runtime.clone(),
                cx,
            );
            init(cx);
            app_state
        })
    }

    async fn open_workspace_with_tree<'a>(
        app_state: &Arc<AppState>,
        tree: serde_json::Value,
        cx: &'a mut TestAppContext,
    ) -> &'a mut VisualTestContext {
        let fs = app_state.fs.as_fake();
        fs.insert_tree(path!("/root"), tree).await;
        let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
        let (_, cx) = cx.add_window_view(|window, cx| {
            Workspace::new(None, project, app_state.clone(), window, cx)
        });
        cx.run_until_parked();
        cx
    }

    fn requested_marker_extensions(cx: &mut VisualTestContext) -> Vec<&'static str> {
        cx.update(|_, cx| {
            let mut requested = cx
                .try_global::<RequestedMarkerInstalls>()
                .map(|requested| requested.0.iter().copied().collect::<Vec<_>>())
                .unwrap_or_default();
            requested.sort_unstable();
            requested
        })
    }

    fn marker_extension_ids(path: &str) -> Vec<&'static str> {
        PROJECT_MARKER_RULES
            .iter()
            .filter(|extension| extension.markers.matches_workspace_file(path))
            .map(|extension| extension.extension_id)
            .collect()
    }

    #[gpui::test]
    async fn a_narrow_page_keeps_the_search_clear_of_the_filter(cx: &mut TestAppContext) {
        let app_state = init_test(cx);
        cx.update(|cx| {
            theme_settings::init(theme::LoadThemes::JustBase, cx);
            editor::init(cx);
        });
        let cx = open_workspace_with_tree(&app_state, serde_json::json!({}), cx).await;
        let workspace = cx.update(|window, _| {
            window
                .root::<Workspace>()
                .flatten()
                .expect("the window shows the workspace")
        });
        workspace.update_in(cx, |workspace, window, cx| {
            let page = crate::ExtensionsPage::new(None, None, window, cx);
            workspace.add_item_to_active_pane(Box::new(page), None, true, window, cx);
        });
        cx.simulate_resize(gpui::size(gpui::px(360.), gpui::px(800.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let search = cx
            .debug_bounds("extensions-search")
            .expect("the search is drawn");
        let filter = cx
            .debug_bounds("extensions-kind-filter")
            .expect("the filter is drawn");
        assert!(search.size.width >= gpui::px(200.), "{search:?}");
        assert!(!search.intersects(&filter), "{filter:?} over {search:?}");
    }
}
