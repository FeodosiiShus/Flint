use std::path::{Path, PathBuf};
use std::sync::Arc;

use fs::{FakeFs, Fs};
use futures::{FutureExt, StreamExt, channel::mpsc::UnboundedReceiver};
use gpui::{Entity, TestAppContext};
use language::{Buffer, FakeLspAdapter, LanguageRegistry, LanguageServerName, rust_lang};
use lsp::{FakeLanguageServer, LanguageServerId, Uri};
use project::{Project, lsp_store::OpenLspBufferHandle};
use serde_json::json;
use server_activation::{
    ProjectFit, ServerActivationRule, ServerProjectFit, find_installed_package,
};
use util::path;

use super::{insert_linked_worktree, running_server_ids, workspace_folder_capabilities};
use crate::init_test;

/// Serves the folders whose `checker.json` names it, like the TypeScript servers that each serve
/// the projects whose TypeScript they check like.
struct CheckerFileFit {
    checker: &'static str,
}

#[async_trait::async_trait]
impl ServerProjectFit for CheckerFileFit {
    fn reads(&self, path: &util::rel_path::RelPath) -> bool {
        path.file_name() == Some("checker.json")
    }

    async fn probe(&self, _: &Path, worktree_files: &[PathBuf], fs: &dyn Fs) -> ProjectFit {
        let mut serves = false;
        for file in worktree_files {
            serves |= fs.load(file).await.ok().as_deref() == Some(self.checker);
        }
        ProjectFit {
            serves,
            installation: None,
        }
    }
}

struct InstalledPackageFit {
    package: &'static str,
    pins_version: bool,
    probes: std::sync::atomic::AtomicUsize,
}
impl InstalledPackageFit {
    fn probe_count(&self) -> usize {
        self.probes.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn assert_initial_probes(&self) -> usize {
        let probes = self.probe_count();
        assert!(probes > 0);
        probes
    }

    fn assert_probes_increase_after_installing(&self, probes_before: usize) -> usize {
        let probes_after_install = self.probe_count();
        assert!(probes_after_install > probes_before);
        probes_after_install
    }

    fn assert_probes_unchanged(&self, probes_after_install: usize) {
        assert_eq!(
            self.probe_count(),
            probes_after_install,
            "files inside installed packages and dot directories do not re-probe"
        );
    }
}

#[async_trait::async_trait]
impl ServerProjectFit for InstalledPackageFit {
    async fn probe(&self, worktree_root: &Path, _: &[PathBuf], fs: &dyn Fs) -> ProjectFit {
        self.probes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match find_installed_package(fs, worktree_root, self.package).await {
            Some(installed) => ProjectFit {
                serves: true,
                installation: self.pins_version.then(|| installed.installation()),
            },
            None => ProjectFit {
                serves: false,
                installation: None,
            },
        }
    }
}

struct ProjectFolders {
    fs: Arc<FakeFs>,
    folders: &'static [&'static str],
}

async fn project_with_folders(project: ProjectFolders, cx: &mut TestAppContext) -> Entity<Project> {
    Project::test(
        project.fs,
        project.folders.iter().map(|folder| Path::new(*folder)),
        cx,
    )
    .await
}

fn rust_language_registry(
    project: &Entity<Project>,
    cx: &mut TestAppContext,
) -> Arc<LanguageRegistry> {
    let language_registry = project.read_with(cx, |project, _| project.languages().clone());
    language_registry.add(rust_lang());
    language_registry
}

struct LinterRegistry<'a> {
    language_registry: &'a LanguageRegistry,
}

impl LinterRegistry<'_> {
    fn register_activation_rule(&self, pattern: &'static str) {
        self.language_registry.register_server_activation(
            LanguageServerName::new_static("the-linter"),
            ServerActivationRule::new(&[pattern], &[]),
        );
    }

    fn register_type_checker_fit(&self) {
        let fit = Arc::new(InstalledPackageFit {
            package: "typescript",
            pins_version: true,
            probes: std::sync::atomic::AtomicUsize::new(0),
        });
        self.language_registry
            .register_server_project_fit(LanguageServerName::new_static("the-type-checker"), fit);
    }

    fn register_oxlint_fit(&self) -> Arc<InstalledPackageFit> {
        let fit = Arc::new(InstalledPackageFit {
            package: "oxlint",
            pins_version: true,
            probes: std::sync::atomic::AtomicUsize::new(0),
        });
        self.language_registry
            .register_server_project_fit(LanguageServerName::new_static("the-linter"), fit.clone());
        fit
    }

    fn register_workspace_server(
        &self,
        server: &'static str,
    ) -> UnboundedReceiver<FakeLanguageServer> {
        self.language_registry.register_fake_lsp(
            "Rust",
            FakeLspAdapter {
                name: server,
                capabilities: workspace_folder_capabilities(),
                ..FakeLspAdapter::default()
            },
        )
    }

    fn register_default_server(
        &self,
        server: &'static str,
    ) -> UnboundedReceiver<FakeLanguageServer> {
        self.language_registry.register_fake_lsp(
            "Rust",
            FakeLspAdapter {
                name: server,
                ..FakeLspAdapter::default()
            },
        )
    }

    fn register_oxlint_linter(
        &self,
        activation_pattern: &'static str,
    ) -> (
        Arc<InstalledPackageFit>,
        UnboundedReceiver<FakeLanguageServer>,
    ) {
        self.register_activation_rule(activation_pattern);
        let fit = self.register_oxlint_fit();
        let linters = self.register_workspace_server("the-linter");
        (fit, linters)
    }

    fn register_default_oxlint_linter(
        &self,
        activation_pattern: &'static str,
    ) -> (
        Arc<InstalledPackageFit>,
        UnboundedReceiver<FakeLanguageServer>,
    ) {
        self.register_activation_rule(activation_pattern);
        let fit = self.register_oxlint_fit();
        let linters = self.register_default_server("the-linter");
        (fit, linters)
    }
}

struct ProjectPath<'a> {
    project: &'a Entity<Project>,
    path: &'a str,
}

async fn open_lsp_buffer(
    entry: ProjectPath<'_>,
    cx: &mut TestAppContext,
) -> (Entity<Buffer>, OpenLspBufferHandle) {
    entry
        .project
        .update(cx, |project, cx| {
            project.open_local_buffer_with_lsp(entry.path, cx)
        })
        .await
        .expect("the test buffer belongs to the project")
}

struct ProjectBuffer<'a> {
    project: &'a Entity<Project>,
    buffer: &'a Entity<Buffer>,
}

fn running_server_names(input: ProjectBuffer<'_>, cx: &mut TestAppContext) -> Vec<String> {
    input.project.update(cx, |project, cx| {
        project.lsp_store().update(cx, |lsp_store, cx| {
            input.buffer.update(cx, |buffer, cx| {
                lsp_store
                    .running_language_servers_for_local_buffer(buffer, cx)
                    .map(|(adapter, _)| adapter.name.0.to_string())
                    .collect()
            })
        })
    })
}

struct ServedFolders<'a> {
    server: &'a FakeLanguageServer,
    folders: &'a [&'a str],
}

fn assert_served_folders(expected: ServedFolders<'_>) {
    assert_eq!(
        expected.server.server.workspace_folders(),
        expected
            .folders
            .iter()
            .map(|folder| Uri::from_file_path(*folder).expect("the test folder is absolute"))
            .collect(),
    );
}

fn assert_one_linter_serves_all_configured_folders(
    servers: &mut UnboundedReceiver<FakeLanguageServer>,
) {
    assert!(
        servers.next().now_or_never().is_none(),
        "one linter serves every folder that configures it"
    );
}

fn assert_worktree_reuses_repository_server(servers: &mut UnboundedReceiver<FakeLanguageServer>) {
    assert!(
        servers.next().now_or_never().is_none(),
        "the worktree reuses the repository folder's server instead of starting another"
    );
}

fn assert_second_package_reuses_linter(servers: &mut UnboundedReceiver<FakeLanguageServer>) {
    assert!(
        servers.next().now_or_never().is_none(),
        "the second package reuses the first package's linter"
    );
}

fn assert_no_later_server_started(servers: &mut UnboundedReceiver<FakeLanguageServer>) {
    assert!(servers.next().now_or_never().is_none());
}

struct ActivationFolders<'a> {
    project: &'a Entity<Project>,
    buffers: &'a [(Entity<Buffer>, OpenLspBufferHandle)],
    linter: &'a FakeLanguageServer,
}

impl ActivationFolders<'_> {
    fn assert_web_folder_linted_alone(&self, cx: &mut TestAppContext) {
        let web_servers = running_server_ids(self.project, &self.buffers[0].0, cx);
        assert_eq!(web_servers.len(), 1);
        assert!(
            running_server_ids(self.project, &self.buffers[1].0, cx).is_empty(),
            "a folder without the linter's configuration is not linted by the shared linter"
        );
    }

    fn assert_api_folder_shares_linter(&self, cx: &mut TestAppContext) {
        let web_servers = running_server_ids(self.project, &self.buffers[0].0, cx);
        assert_eq!(
            running_server_ids(self.project, &self.buffers[2].0, cx),
            web_servers
        );
    }

    fn assert_serves_matching_folders(&self) {
        assert_served_folders(ServedFolders {
            server: self.linter,
            folders: &["/projects/api", "/projects/web"],
        });
    }
}

struct LinkedWorktree<'a> {
    project: &'a Entity<Project>,
    repo_buffer: &'a Entity<Buffer>,
    worktree_buffer: &'a Entity<Buffer>,
}

impl LinkedWorktree<'_> {
    fn assert_only_shared_server(&self, cx: &mut TestAppContext) -> Vec<LanguageServerId> {
        let repo_servers = running_server_ids(self.project, self.repo_buffer, cx);
        assert_eq!(repo_servers.len(), 1);
        assert_eq!(
            running_server_ids(self.project, self.worktree_buffer, cx),
            repo_servers,
            "the worktree and the repository are served by one type checker"
        );
        repo_servers
    }
}

struct NewWorktree<'a> {
    project: &'a Entity<Project>,
    repo_buffer: &'a Entity<Buffer>,
    worktree_buffer: &'a Entity<Buffer>,
    repo_servers: Vec<LanguageServerId>,
}

impl NewWorktree<'_> {
    fn assert_gets_fresh_server(&self, cx: &mut TestAppContext) {
        let new_worktree_servers = running_server_ids(self.project, self.worktree_buffer, cx);
        assert_eq!(new_worktree_servers.len(), 1);
        assert_ne!(
            new_worktree_servers, self.repo_servers,
            "the worktree whose TypeScript version changed gets a fresh server"
        );
    }

    fn assert_repository_keeps_server(&self, cx: &mut TestAppContext) {
        assert_eq!(
            running_server_ids(self.project, self.repo_buffer, cx),
            self.repo_servers,
            "the repository folder keeps its server"
        );
    }
}

struct RepositoryPackages<'a> {
    project: &'a Entity<Project>,
    web_buffer: &'a Entity<Buffer>,
    api_buffer: &'a Entity<Buffer>,
}

impl RepositoryPackages<'_> {
    fn assert_shared_linter(&self, cx: &mut TestAppContext) {
        let web_servers = running_server_ids(self.project, self.web_buffer, cx);
        assert_eq!(web_servers.len(), 1);
        assert_eq!(
            running_server_ids(self.project, self.api_buffer, cx),
            web_servers,
            "both packages are linted by the repository's linter"
        );
    }
}

struct ProjectServerState<'a> {
    project: &'a Entity<Project>,
    buffer: &'a Entity<Buffer>,
}

impl ProjectServerState<'_> {
    fn assert_inactive(&self, cx: &mut TestAppContext) {
        assert!(running_server_ids(self.project, self.buffer, cx).is_empty());
    }

    fn assert_single_running(&self, cx: &mut TestAppContext) {
        assert_eq!(running_server_ids(self.project, self.buffer, cx).len(), 1);
    }

    fn assert_inactive_after_removal(&self, cx: &mut TestAppContext) {
        assert!(
            running_server_ids(self.project, self.buffer, cx).is_empty(),
            "removing the package makes the linter inactive"
        );
    }
}

async fn insert_activation_folders(fs: &FakeFs) {
    fs.insert_tree(
        path!("/projects"),
        json!({
            "web": { ".linterrc": "", "main.rs": "fn main() {}" },
            "docs": { "notes.rs": "fn notes() {}" },
            "api": { ".linterrc": "", "lib.rs": "pub fn api() {}" },
        }),
    )
    .await;
}

#[gpui::test]
async fn test_a_shared_server_serves_only_the_folders_its_activation_rule_matches(
    cx: &mut TestAppContext,
) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    insert_activation_folders(&fs).await;
    let project = project_with_folders(
        ProjectFolders {
            fs,
            folders: &["/projects/web", "/projects/docs", "/projects/api"],
        },
        cx,
    )
    .await;
    let language_registry = rust_language_registry(&project, cx);
    let registry = LinterRegistry {
        language_registry: &language_registry,
    };
    registry.register_activation_rule("**/.linterrc");
    let mut linters = registry.register_workspace_server("the-linter");

    let mut buffers = Vec::new();
    for path in [
        path!("/projects/web/main.rs"),
        path!("/projects/docs/notes.rs"),
        path!("/projects/api/lib.rs"),
    ] {
        buffers.push(
            open_lsp_buffer(
                ProjectPath {
                    project: &project,
                    path,
                },
                cx,
            )
            .await,
        );
        cx.run_until_parked();
    }
    let linter = linters.next().await.unwrap();
    cx.run_until_parked();
    assert_one_linter_serves_all_configured_folders(&mut linters);

    let folders = ActivationFolders {
        project: &project,
        buffers: &buffers,
        linter: &linter,
    };
    folders.assert_web_folder_linted_alone(cx);
    folders.assert_api_folder_shares_linter(cx);
    folders.assert_serves_matching_folders();
}

async fn insert_linked_typescript_worktree(fs: &FakeFs) {
    let typescript = |version: &str| json!({ "typescript": { "package.json": format!(r#"{{ "version": "{version}" }}"#) } });
    insert_linked_worktree(
        fs,
        "/repos/app",
        "/worktrees/feature",
        json!({
            "node_modules": typescript("7.0.1"),
            "package.json": r#"{ "name": "app" }"#,
            "src": { "main.rs": "fn main() {}" },
        }),
        json!({
            "package.json": r#"{ "name": "feature" }"#,
            "src": { "main.rs": "fn main() {}" },
            "packages": { "web": { "src": { "main.rs": "fn main() {}" } } },
        }),
    )
    .await;
}

async fn change_worktree_typescript_version(fs: &FakeFs, cx: &mut TestAppContext) {
    fs.save(
        path!("/worktrees/feature/node_modules/typescript/package.json").as_ref(),
        &r#"{ "version": "7.1.0" }"#.into(),
        Default::default(),
    )
    .await
    .expect("the worktree's installed package file exists");
    fs.save(
        path!("/worktrees/feature/package.json").as_ref(),
        &r#"{ "name": "feature", "version": "1.0.0" }"#.into(),
        Default::default(),
    )
    .await
    .expect("the worktree's package file exists");
    cx.run_until_parked();
}

#[gpui::test]
async fn test_linked_worktree_folders_of_a_project_share_the_repository_server(
    cx: &mut TestAppContext,
) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    insert_linked_typescript_worktree(&fs).await;
    let project = project_with_folders(
        ProjectFolders {
            fs: fs.clone(),
            folders: &["/repos/app", "/worktrees/feature"],
        },
        cx,
    )
    .await;
    let language_registry = rust_language_registry(&project, cx);
    let registry = LinterRegistry {
        language_registry: &language_registry,
    };
    registry.register_type_checker_fit();
    let mut type_checkers = registry.register_workspace_server("the-type-checker");
    let (repo_buffer, _repo_handle) = open_lsp_buffer(
        ProjectPath {
            project: &project,
            path: "/repos/app/src/main.rs",
        },
        cx,
    )
    .await;
    let shared_server = type_checkers.next().await.unwrap();
    cx.run_until_parked();

    let (worktree_buffer, _worktree_handle) = open_lsp_buffer(
        ProjectPath {
            project: &project,
            path: "/worktrees/feature/src/main.rs",
        },
        cx,
    )
    .await;
    cx.run_until_parked();

    assert_worktree_reuses_repository_server(&mut type_checkers);
    let linked = LinkedWorktree {
        project: &project,
        repo_buffer: &repo_buffer,
        worktree_buffer: &worktree_buffer,
    };
    let repo_servers = linked.assert_only_shared_server(cx);
    assert_served_folders(ServedFolders {
        server: &shared_server,
        folders: &["/repos/app", "/worktrees/feature"],
    });

    change_worktree_typescript_version(&fs, cx).await;
    let new_server = type_checkers.next().await.unwrap();
    cx.run_until_parked();

    let changed = NewWorktree {
        project: &project,
        repo_buffer: &repo_buffer,
        worktree_buffer: &worktree_buffer,
        repo_servers,
    };
    changed.assert_gets_fresh_server(cx);
    changed.assert_repository_keeps_server(cx);
    assert_served_folders(ServedFolders {
        server: &shared_server,
        folders: &["/repos/app"],
    });
    assert_served_folders(ServedFolders {
        server: &new_server,
        folders: &["/worktrees/feature"],
    });
    assert_no_later_server_started(&mut type_checkers);
}

async fn insert_linked_linter_worktree(fs: &FakeFs) {
    insert_linked_worktree(
        fs,
        "/repos/app",
        "/worktrees/feature",
        json!({
            "node_modules": {
                "oxlint": { "package.json": r#"{ "name": "oxlint", "version": "1.20.0" }"# },
            },
            "package.json": r#"{ "name": "app" }"#,
        }),
        json!({
            ".linterrc": "",
            "package.json": r#"{ "name": "feature" }"#,
            "src": { "main.rs": "fn main() {}" },
        }),
    )
    .await;
}

#[gpui::test]
async fn test_a_linked_worktree_project_gets_the_repository_linter_server(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    insert_linked_linter_worktree(&fs).await;
    let project = project_with_folders(
        ProjectFolders {
            fs,
            folders: &["/worktrees/feature"],
        },
        cx,
    )
    .await;
    let language_registry = rust_language_registry(&project, cx);
    let registry = LinterRegistry {
        language_registry: &language_registry,
    };
    let (_fit, mut linters) = registry.register_oxlint_linter("**/.linterrc");

    let (buffer, _handle) = open_lsp_buffer(
        ProjectPath {
            project: &project,
            path: "/worktrees/feature/src/main.rs",
        },
        cx,
    )
    .await;
    linters.next().await.unwrap();
    cx.run_until_parked();

    assert!(
        !running_server_ids(&project, &buffer, cx).is_empty(),
        "a worktree project tab starts the linter installed in its repository"
    );
}

async fn insert_repository_linter_folders(fs: &FakeFs) {
    fs.insert_tree(
        path!("/repos/app"),
        json!({
            ".git": {},
            "package.json": r#"{ "name": "app" }"#,
            "node_modules": {
                "oxlint": { "package.json": r#"{ "name": "oxlint", "version": "1.20.0" }"# },
            },
            "packages": {
                "web": { ".linterrc": "", "src": { "main.rs": "fn main() {}" } },
                "api": { ".linterrc": "", "src": { "main.rs": "pub fn api() {}" } },
            },
        }),
    )
    .await;
}

#[gpui::test]
async fn test_folders_under_a_repository_share_its_installed_linter(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    insert_repository_linter_folders(&fs).await;
    let project = project_with_folders(
        ProjectFolders {
            fs,
            folders: &["/repos/app/packages/web", "/repos/app/packages/api"],
        },
        cx,
    )
    .await;
    let language_registry = rust_language_registry(&project, cx);
    let registry = LinterRegistry {
        language_registry: &language_registry,
    };
    let (_fit, mut linters) = registry.register_oxlint_linter("**/.linterrc");

    let (web_buffer, _web_handle) = open_lsp_buffer(
        ProjectPath {
            project: &project,
            path: "/repos/app/packages/web/src/main.rs",
        },
        cx,
    )
    .await;
    let linter = linters.next().await.unwrap();
    cx.run_until_parked();

    let (api_buffer, _api_handle) = open_lsp_buffer(
        ProjectPath {
            project: &project,
            path: "/repos/app/packages/api/src/main.rs",
        },
        cx,
    )
    .await;
    cx.run_until_parked();

    assert_second_package_reuses_linter(&mut linters);
    let packages = RepositoryPackages {
        project: &project,
        web_buffer: &web_buffer,
        api_buffer: &api_buffer,
    };
    packages.assert_shared_linter(cx);
    assert_served_folders(ServedFolders {
        server: &linter,
        folders: &["/repos/app/packages/api", "/repos/app/packages/web"],
    });
}

async fn insert_alternative_checker_project(fs: &FakeFs) {
    fs.insert_tree(
        path!("/projects"),
        json!({
            "app": { "checker.json": "legacy-checker", "main.rs": "fn main() {}" },
        }),
    )
    .await;
}

fn register_alternative_checkers(
    language_registry: &LanguageRegistry,
) -> (
    UnboundedReceiver<FakeLanguageServer>,
    UnboundedReceiver<FakeLanguageServer>,
) {
    for checker in ["native-checker", "legacy-checker"] {
        language_registry.register_server_project_fit(
            LanguageServerName::new_static(checker),
            Arc::new(CheckerFileFit { checker }),
        );
    }
    let registry = LinterRegistry { language_registry };
    let native = registry.register_default_server("native-checker");
    let legacy = registry.register_default_server("legacy-checker");
    (native, legacy)
}

#[gpui::test]
async fn test_a_project_fit_picks_one_of_the_alternative_servers(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    insert_alternative_checker_project(&fs).await;
    let project = project_with_folders(
        ProjectFolders {
            fs: fs.clone(),
            folders: &["/projects/app"],
        },
        cx,
    )
    .await;
    let language_registry = rust_language_registry(&project, cx);
    let (_native_checkers, _legacy_checkers) = register_alternative_checkers(&language_registry);

    let (buffer, _handle) = open_lsp_buffer(
        ProjectPath {
            project: &project,
            path: "/projects/app/main.rs",
        },
        cx,
    )
    .await;
    cx.run_until_parked();
    assert_eq!(
        running_server_names(
            ProjectBuffer {
                project: &project,
                buffer: &buffer,
            },
            cx,
        ),
        ["legacy-checker"],
        "only the server that fits the project starts"
    );

    fs.save(
        path!("/projects/app/checker.json").as_ref(),
        &"native-checker".into(),
        Default::default(),
    )
    .await
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        running_server_names(
            ProjectBuffer {
                project: &project,
                buffer: &buffer,
            },
            cx,
        ),
        ["native-checker"],
        "a change to a file the fit reads moves the project to the server that fits it now"
    );
}

async fn insert_excluded_node_modules_project(fs: &FakeFs) {
    fs.insert_tree(
        path!("/project"),
        json!({
            "package.json": r#"{ "name": "app" }"#,
            ".oxlintrc.json": "{}",
            "main.rs": "fn main() {}",
        }),
    )
    .await;
}

async fn install_oxlint_package(fs: &FakeFs) {
    fs.insert_tree(
        path!("/project/node_modules/oxlint"),
        json!({ "package.json": r#"{ "name": "oxlint", "version": "1.0.0" }"# }),
    )
    .await;
}

async fn add_installed_package_files(fs: &FakeFs) {
    fs.insert_tree(
        path!("/project/node_modules/oxlint/lib"),
        json!({ "helper.js": "" }),
    )
    .await;
    fs.insert_tree(
        path!("/project/node_modules/.cache"),
        json!({ "chunk.js": "" }),
    )
    .await;
}

async fn remove_oxlint_package(fs: &FakeFs) {
    fs.remove_file(
        path!("/project/node_modules/oxlint/package.json").as_ref(),
        Default::default(),
    )
    .await
    .expect("the installed package file exists");
}

struct OxlintInstall<'a> {
    fs: &'a FakeFs,
    linters: &'a mut UnboundedReceiver<FakeLanguageServer>,
}

impl OxlintInstall<'_> {
    async fn install_and_wait_for_server(&mut self, cx: &mut TestAppContext) {
        install_oxlint_package(self.fs).await;
        cx.run_until_parked();
        let _server = self
            .linters
            .next()
            .await
            .expect("installing oxlint starts the linter");
        cx.run_until_parked();
    }
}

#[gpui::test]
async fn test_installing_into_excluded_node_modules_reprobes_the_linter(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    insert_excluded_node_modules_project(&fs).await;
    let project = project_with_folders(
        ProjectFolders {
            fs: fs.clone(),
            folders: &["/project"],
        },
        cx,
    )
    .await;
    let language_registry = rust_language_registry(&project, cx);
    let registry = LinterRegistry {
        language_registry: &language_registry,
    };
    let (fit, mut linters) = registry.register_default_oxlint_linter("**/.oxlintrc.json");

    let (buffer, _handle) = open_lsp_buffer(
        ProjectPath {
            project: &project,
            path: "/project/main.rs",
        },
        cx,
    )
    .await;
    cx.run_until_parked();
    let server_state = ProjectServerState {
        project: &project,
        buffer: &buffer,
    };
    server_state.assert_inactive(cx);
    let probes_before = fit.assert_initial_probes();

    {
        let mut install = OxlintInstall {
            fs: &fs,
            linters: &mut linters,
        };
        install.install_and_wait_for_server(cx).await;
    }
    server_state.assert_single_running(cx);
    let probes_after_install = fit.assert_probes_increase_after_installing(probes_before);

    add_installed_package_files(&fs).await;
    cx.run_until_parked();
    fit.assert_probes_unchanged(probes_after_install);

    remove_oxlint_package(&fs).await;
    cx.run_until_parked();
    server_state.assert_inactive_after_removal(cx);
}
