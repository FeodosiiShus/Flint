#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1106 lines")
)]
use std::{ffi::OsStr, path::Path, sync::Arc};

use fs::Fs;
use futures::{
    StreamExt as _,
    channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded},
};
use git::DOT_GIT;
use gpui::SharedString;
use language::LanguageRegistry;
use lsp::LanguageServerName;
use parking_lot::Mutex;
use server_activation::{ProjectFit, ServerActivationRule, ServerProjectFit, installed_package_in};
use settings::WorktreeId;
use worktree::{PathChange, Snapshot, UpdatedEntriesSet, UpdatedExcludedPathsSet};

const PACKAGE_MANIFEST_NAME: &str = "package.json";
const MAX_PACKAGE_MANIFESTS: usize = 64;
const MAX_PROJECT_FIT_FILES: usize = 256;
/// How many directories above a worktree are searched for the repository root.
const MAX_ANCESTOR_DIRECTORIES: usize = 8;

/// Files whose change can move a project to another installed version of a package.
const INSTALLATION_FILES: &[&str] = &[
    PACKAGE_MANIFEST_NAME,
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
];

pub(crate) struct ProbeRequest {
    pub(crate) worktree_id: WorktreeId,
    pub(crate) server_name: LanguageServerName,
    /// `None` for a server that only waits for its installation to be known.
    pub(crate) rule: Option<Arc<ServerActivationRule>>,
    pub(crate) project_packages: Arc<[String]>,
    pub(crate) fit: Option<Arc<dyn ServerProjectFit>>,
    pub(crate) snapshot: Snapshot,
}

#[derive(Default)]
struct GateEntry {
    active: Option<bool>,
    /// The project's own installation of the server, once probed: `Some(None)` when the
    /// project installs none and the server runs the copy Flint provides.
    installation: Option<Option<SharedString>>,
    probing: bool,
    stale: bool,
}

impl GateEntry {
    fn send_probe(
        &mut self,
        probe_requests: &UnboundedSender<ProbeRequest>,
        worktree_id: WorktreeId,
        server_name: &LanguageServerName,
        probe: ServerProbe,
        snapshot: Snapshot,
    ) {
        let request = ProbeRequest {
            worktree_id,
            server_name: server_name.clone(),
            rule: probe.rule,
            project_packages: probe.project_packages,
            fit: probe.fit,
            snapshot,
        };
        if probe_requests.unbounded_send(request).is_ok() {
            self.probing = true;
            self.stale = false;
        }
    }
}

/// What the project is probed for to decide whether a server serves a worktree.
struct ServerProbe {
    rule: Option<Arc<ServerActivationRule>>,
    project_packages: Arc<[String]>,
    fit: Option<Arc<dyn ServerProjectFit>>,
}

impl ServerProbe {
    fn for_server(languages: &LanguageRegistry, server_name: &LanguageServerName) -> Self {
        let fit = languages.server_project_fit(server_name);
        Self {
            rule: languages.server_activation_rule(server_name),
            project_packages: if fit.is_some() {
                Arc::from([])
            } else {
                languages.server_project_packages(server_name)
            },
            fit,
        }
    }

    fn is_needed(&self) -> bool {
        self.rule.is_some() || self.pins_installation()
    }

    fn pins_installation(&self) -> bool {
        !self.project_packages.is_empty() || self.fit.is_some()
    }

    fn affected_by(&self, changes: &UpdatedEntriesSet, snapshot: &Snapshot) -> bool {
        self.rule
            .as_ref()
            .is_some_and(|rule| changes_affect_rule(rule, changes, snapshot))
            || (self.pins_installation() && changes_affect_installation(changes))
            || self
                .fit
                .as_ref()
                .is_some_and(|fit| changes.iter().any(|(path, _, _)| fit.reads(path.as_ref())))
    }

    fn affected_by_excluded_churn(&self, changes: &UpdatedExcludedPathsSet) -> bool {
        self.pins_installation() && changes_affect_excluded_installation(changes)
    }
}

pub(crate) struct ServerActivationGate {
    languages: Arc<LanguageRegistry>,
    entries: Mutex<collections::HashMap<(WorktreeId, LanguageServerName), GateEntry>>,
    probe_requests: UnboundedSender<ProbeRequest>,
}

impl ServerActivationGate {
    pub(crate) fn new(
        languages: Arc<LanguageRegistry>,
    ) -> (Arc<Self>, UnboundedReceiver<ProbeRequest>) {
        let (probe_requests, receiver) = unbounded();
        let gate = Arc::new(Self {
            languages,
            entries: Mutex::default(),
            probe_requests,
        });
        (gate, receiver)
    }

    pub(crate) fn is_active(
        &self,
        worktree_id: WorktreeId,
        server_name: &LanguageServerName,
        snapshot: impl FnOnce() -> Option<Snapshot>,
    ) -> bool {
        let probe = ServerProbe::for_server(&self.languages, server_name);
        if !probe.is_needed() {
            return true;
        }

        let mut entries = self.entries.lock();
        let entry = entries
            .entry((worktree_id, server_name.clone()))
            .or_default();

        if !entry.probing
            && (entry.active.is_none() || entry.stale)
            && let Some(snapshot) = snapshot()
        {
            entry.send_probe(
                &self.probe_requests,
                worktree_id,
                server_name,
                probe,
                snapshot,
            );
        }

        entry.active.unwrap_or(false)
    }

    /// The version of the server the worktree's project installs, `Some(None)` when it installs
    /// none, and `None` while that is not known yet.
    pub(crate) fn installation(
        &self,
        worktree_id: WorktreeId,
        server_name: &LanguageServerName,
    ) -> Option<Option<SharedString>> {
        if !ServerProbe::for_server(&self.languages, server_name).pins_installation() {
            return Some(None);
        }
        self.entries
            .lock()
            .get(&(worktree_id, server_name.clone()))
            .and_then(|entry| entry.installation.clone())
    }

    /// Records which version of the server the project installs; returns whether it is new.
    pub(crate) fn record_installation(
        &self,
        worktree_id: WorktreeId,
        server_name: &LanguageServerName,
        installation: Option<SharedString>,
    ) -> bool {
        let mut entries = self.entries.lock();
        let Some(entry) = entries.get_mut(&(worktree_id, server_name.clone())) else {
            return false;
        };
        let installation = Some(installation);
        let changed = entry.installation != installation;
        entry.installation = installation;
        changed
    }

    pub(crate) fn record(
        &self,
        worktree_id: WorktreeId,
        server_name: &LanguageServerName,
        active: Option<bool>,
    ) -> bool {
        let mut entries = self.entries.lock();
        let Some(entry) = entries.get_mut(&(worktree_id, server_name.clone())) else {
            return false;
        };
        let previous = entry.active.unwrap_or(false);
        let resolved = active.or(entry.active).unwrap_or(false);
        entry.active = Some(resolved);
        entry.probing = false;
        previous != resolved || entry.stale
    }

    pub(crate) fn is_probing(&self) -> bool {
        self.entries.lock().values().any(|entry| entry.probing)
    }

    pub(crate) fn forget_worktree(&self, worktree_id: WorktreeId) {
        self.entries
            .lock()
            .retain(|(entry_worktree_id, _), _| *entry_worktree_id != worktree_id);
    }

    pub(crate) fn reprobe_affected(
        &self,
        worktree_id: WorktreeId,
        changes: &UpdatedEntriesSet,
        snapshot: &Snapshot,
    ) {
        let mut entries = self.entries.lock();
        for ((entry_worktree_id, server_name), entry) in entries.iter_mut() {
            if *entry_worktree_id != worktree_id {
                continue;
            }
            // A stale probe in flight runs again once it reports. A checkout or the first scan
            // of a monorepo delivers its changes in many batches, which would otherwise all be
            // matched against the rule on the main thread for nothing.
            if entry.probing && entry.stale {
                continue;
            }
            let probe = ServerProbe::for_server(&self.languages, server_name);
            if !probe.affected_by(changes, snapshot) {
                continue;
            }
            if entry.probing {
                entry.stale = true;
            } else {
                entry.send_probe(
                    &self.probe_requests,
                    worktree_id,
                    server_name,
                    probe,
                    snapshot.clone(),
                );
            }
        }
    }

    pub(crate) fn reprobe_excluded_affected(
        &self,
        worktree_id: WorktreeId,
        changes: &UpdatedExcludedPathsSet,
        snapshot: &Snapshot,
    ) {
        if !changes_affect_excluded_installation(changes) {
            return;
        }
        let mut entries = self.entries.lock();
        for ((entry_worktree_id, server_name), entry) in entries.iter_mut() {
            if *entry_worktree_id != worktree_id {
                continue;
            }
            if entry.probing && entry.stale {
                continue;
            }
            let probe = ServerProbe::for_server(&self.languages, server_name);
            if !probe.affected_by_excluded_churn(changes) {
                continue;
            }
            if entry.probing {
                entry.stale = true;
            } else {
                entry.send_probe(
                    &self.probe_requests,
                    worktree_id,
                    server_name,
                    probe,
                    snapshot.clone(),
                );
            }
        }
    }
}

fn changes_affect_installation(changes: &UpdatedEntriesSet) -> bool {
    changes.iter().any(|(path, _, _)| {
        path.file_name()
            .is_some_and(|file_name| INSTALLATION_FILES.contains(&file_name))
    })
}

fn changes_affect_excluded_installation(changes: &UpdatedExcludedPathsSet) -> bool {
    changes
        .iter()
        .any(|(path, change)| path_affects_excluded_installation(path, *change))
}

fn path_affects_excluded_installation(path: &util::rel_path::RelPath, change: PathChange) -> bool {
    let boundary_change = matches!(
        change,
        PathChange::Added | PathChange::Removed | PathChange::AddedOrUpdated
    );
    let mut components = path
        .components()
        .skip_while(|component| *component != "node_modules");
    if components.next().is_none() {
        return false;
    }
    let Some(first) = components.next() else {
        return boundary_change;
    };
    if first == ".package-lock.json" {
        return true;
    }
    if first.starts_with('.') {
        return false;
    }
    let Some(second) = components.next() else {
        return boundary_change;
    };
    if first.starts_with('@') {
        let Some(third) = components.next() else {
            return boundary_change;
        };
        return third == PACKAGE_MANIFEST_NAME && components.next().is_none();
    }
    second == PACKAGE_MANIFEST_NAME && components.next().is_none()
}

/// The version of the first of `project_packages` that Node resolves from the worktree, looking
/// in `node_modules` of the worktree root and every directory above it.
pub(crate) async fn probe_installation(
    project_packages: &[String],
    worktree_root: &Path,
    fs: &dyn Fs,
) -> Option<SharedString> {
    for directory in ::server_activation::package_resolution_directories(fs, worktree_root).await {
        for package in project_packages {
            if let Some(installed) = installed_package_in(fs, &directory, package).await {
                return Some(installed.installation());
            }
        }
    }
    None
}

/// Runs the server's project fit on the worktree's files it reads, the shallowest first.
pub(crate) async fn probe_fit(
    fit: &dyn ServerProjectFit,
    snapshot: &Snapshot,
    fs: &dyn Fs,
) -> ProjectFit {
    let mut files = snapshot
        .files(false, 0)
        .filter(|entry| fit.reads(&entry.path))
        .collect::<Vec<_>>();
    files.sort_by_key(|entry| entry.path.components().count());
    let files = files
        .into_iter()
        .take(MAX_PROJECT_FIT_FILES)
        .map(|entry| snapshot.absolutize(&entry.path))
        .collect::<Vec<_>>();
    fit.probe(snapshot.abs_path(), &files, fs).await
}

fn changes_affect_rule(
    rule: &ServerActivationRule,
    changes: &UpdatedEntriesSet,
    snapshot: &Snapshot,
) -> bool {
    changes.iter().any(|(path, _, change)| {
        rule.matches_workspace_file(path.as_unix_str())
            || (rule.reads_manifests()
                && path.file_name() == Some(PACKAGE_MANIFEST_NAME)
                && (*change == PathChange::Removed
                    || snapshot
                        .entry_for_path(path)
                        .is_some_and(|entry| !entry.is_ignored)))
    })
}

pub(crate) async fn probe(
    rule: &ServerActivationRule,
    snapshot: &Snapshot,
    fs: &dyn Fs,
) -> Option<bool> {
    if rule.has_workspace_files()
        && snapshot
            .entries(true, 0)
            .any(|entry| rule.matches_workspace_file(entry.path.as_unix_str()))
    {
        return Some(true);
    }

    if !rule.reads_manifests() {
        return Some(false);
    }

    let mut manifests = snapshot
        .files(false, 0)
        .filter(|entry| entry.path.file_name() == Some(PACKAGE_MANIFEST_NAME))
        .collect::<Vec<_>>();
    manifests.sort_by_key(|entry| entry.path.components().count());
    let manifests = manifests
        .into_iter()
        .take(MAX_PACKAGE_MANIFESTS)
        .map(|entry| snapshot.absolutize(&entry.path))
        .collect::<Vec<_>>();

    let mut inconclusive = false;
    for manifest in manifests {
        let Ok(contents) = fs.load(&manifest).await else {
            inconclusive = true;
            continue;
        };
        match rule.manifest_activates(&contents) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => inconclusive = true,
        }
    }

    if ancestors_activate(rule, snapshot.abs_path(), fs).await {
        return Some(true);
    }

    if inconclusive { None } else { Some(false) }
}

/// Node tools find their configuration and packages up the directory tree, so a package of a
/// monorepo opened as its own project still uses the repository's configuration and root
/// `package.json`. Only the directories up to the repository root count, so a configuration lying
/// in the home directory does not start a server for every project below it.
async fn ancestors_activate(
    rule: &ServerActivationRule,
    worktree_root: &Path,
    fs: &dyn Fs,
) -> bool {
    if matches!(fs.metadata(&worktree_root.join(DOT_GIT)).await, Ok(Some(_))) {
        return false;
    }
    let mut directories = Vec::new();
    let mut found_repository_root = false;
    for directory in worktree_root
        .ancestors()
        .skip(1)
        .take(MAX_ANCESTOR_DIRECTORIES)
    {
        directories.push(directory);
        if matches!(fs.metadata(&directory.join(DOT_GIT)).await, Ok(Some(_))) {
            found_repository_root = true;
            break;
        }
    }
    if !found_repository_root {
        return false;
    }

    for directory in directories {
        if rule.has_workspace_files()
            && let Ok(mut entries) = fs.read_dir(directory).await
        {
            while let Some(entry) = entries.next().await {
                if let Ok(path) = entry
                    && path
                        .file_name()
                        .and_then(OsStr::to_str)
                        .is_some_and(|file_name| rule.matches_workspace_file(file_name))
                {
                    return true;
                }
            }
        }
        if let Ok(manifest) = fs.load(&directory.join(PACKAGE_MANIFEST_NAME)).await
            && rule.manifest_activates(&manifest) == Some(true)
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;
    use fs::FakeFs;
    use gpui::TestAppContext;
    use serde_json::json;
    use settings::SettingsStore;
    use util::path;

    fn tailwind_server() -> LanguageServerName {
        LanguageServerName::new_static("tailwindcss-language-server")
    }

    fn tailwind_rule() -> ServerActivationRule {
        ServerActivationRule::new(
            &["**/tailwind.config.{js,ts}"],
            &["tailwindcss", "@tailwindcss/*"],
        )
    }

    fn gate_with_tailwind_rule(cx: &TestAppContext) -> Arc<ServerActivationGate> {
        let languages = Arc::new(LanguageRegistry::test(cx.executor()));
        languages.register_server_activation(tailwind_server(), tailwind_rule());
        ServerActivationGate::new(languages).0
    }

    #[gpui::test]
    fn servers_without_a_rule_are_always_active(cx: &mut TestAppContext) {
        let gate = gate_with_tailwind_rule(cx);
        let worktree_id = WorktreeId::from_usize(1);

        assert!(gate.is_active(
            worktree_id,
            &LanguageServerName::new_static("unlisted-server"),
            || None
        ));
    }

    #[gpui::test]
    fn a_server_stays_inactive_until_its_probe_reports(cx: &mut TestAppContext) {
        let gate = gate_with_tailwind_rule(cx);
        let worktree_id = WorktreeId::from_usize(1);

        assert!(!gate.is_active(worktree_id, &tailwind_server(), || None));
        assert!(gate.record(worktree_id, &tailwind_server(), Some(true)));
        assert!(gate.is_active(worktree_id, &tailwind_server(), || None));
    }

    #[gpui::test]
    fn a_negative_probe_result_is_not_reported_as_a_change(cx: &mut TestAppContext) {
        let gate = gate_with_tailwind_rule(cx);
        let worktree_id = WorktreeId::from_usize(1);

        assert!(!gate.is_active(worktree_id, &tailwind_server(), || None));
        assert!(!gate.record(worktree_id, &tailwind_server(), Some(false)));
    }

    #[gpui::test]
    fn an_inconclusive_probe_keeps_the_previous_answer(cx: &mut TestAppContext) {
        let gate = gate_with_tailwind_rule(cx);
        let worktree_id = WorktreeId::from_usize(1);

        gate.is_active(worktree_id, &tailwind_server(), || None);
        gate.record(worktree_id, &tailwind_server(), Some(true));

        assert!(!gate.record(worktree_id, &tailwind_server(), None));
        assert!(gate.is_active(worktree_id, &tailwind_server(), || None));
    }

    #[gpui::test]
    fn forgetting_a_worktree_returns_it_to_the_unknown_state(cx: &mut TestAppContext) {
        let gate = gate_with_tailwind_rule(cx);
        let worktree_id = WorktreeId::from_usize(1);
        let other_worktree_id = WorktreeId::from_usize(2);

        gate.is_active(worktree_id, &tailwind_server(), || None);
        gate.is_active(other_worktree_id, &tailwind_server(), || None);
        gate.record(worktree_id, &tailwind_server(), Some(true));
        gate.record(other_worktree_id, &tailwind_server(), Some(true));
        gate.forget_worktree(worktree_id);

        assert!(!gate.is_active(worktree_id, &tailwind_server(), || None));
        assert!(gate.is_active(other_worktree_id, &tailwind_server(), || None));
    }

    struct CountingFit {
        reads: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl ServerProjectFit for CountingFit {
        fn reads(&self, _: &util::rel_path::RelPath) -> bool {
            self.reads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            false
        }

        async fn probe(&self, _: &Path, _: &[std::path::PathBuf], _: &dyn Fs) -> ProjectFit {
            ProjectFit {
                serves: true,
                installation: None,
            }
        }
    }

    #[gpui::test]
    async fn changes_are_not_matched_again_while_a_probe_is_already_stale(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/root"), json!({ "src": { "main.ts": "" } }))
            .await;
        let project = Project::test(fs, [path!("/root").as_ref()], cx).await;
        let (worktree_id, snapshot) = project.read_with(cx, |project, cx| {
            let worktree = project.worktrees(cx).next().expect("worktree").read(cx);
            (worktree.id(), worktree.snapshot())
        });

        let languages = Arc::new(LanguageRegistry::test(cx.executor()));
        let linter = LanguageServerName::new_static("linter");
        let fit = Arc::new(CountingFit {
            reads: std::sync::atomic::AtomicUsize::new(0),
        });
        languages.register_server_project_fit(linter.clone(), fit.clone());
        let (gate, mut probe_requests) = ServerActivationGate::new(languages);
        let reads = || fit.reads.load(std::sync::atomic::Ordering::Relaxed);

        assert!(!gate.is_active(worktree_id, &linter, || Some(snapshot.clone())));
        assert!(probe_requests.try_recv().is_ok());

        // A lockfile change makes the probe in flight stale.
        let lockfile_change: UpdatedEntriesSet = Arc::from([(
            Arc::from(util::rel_path::rel_path("pnpm-lock.yaml")),
            worktree::ProjectEntryId::from_usize(1),
            PathChange::Updated,
        )]);
        gate.reprobe_affected(worktree_id, &lockfile_change, &snapshot);
        let reads_before_burst = reads();

        let burst: UpdatedEntriesSet = (0..1000)
            .map(|index| {
                (
                    util::rel_path::rel_path(&format!("src/generated/file-{index}.ts")).into_arc(),
                    worktree::ProjectEntryId::from_usize(index + 2),
                    PathChange::Added,
                )
            })
            .collect();
        gate.reprobe_affected(worktree_id, &burst, &snapshot);
        assert_eq!(reads(), reads_before_burst);
        assert!(
            probe_requests.try_recv().is_err(),
            "the stale probe is not sent again before it reports"
        );

        assert!(gate.record(worktree_id, &linter, Some(true)));
        assert!(gate.is_active(worktree_id, &linter, || Some(snapshot.clone())));
        assert!(
            probe_requests.try_recv().is_ok(),
            "once it has reported, the stale probe runs again"
        );
    }

    #[test]
    fn rules_match_dependencies_by_name_and_by_prefix() {
        let rule = tailwind_rule();

        assert!(rule.is_dependency("tailwindcss"));
        assert!(!rule.is_dependency("tailwindcss-animate"));
        assert!(rule.is_dependency("@tailwindcss/vite"));
        assert!(!rule.is_dependency("@types/node"));
    }

    #[test]
    fn manifests_declare_dependencies_in_any_dependency_section() {
        let rule = tailwind_rule();

        assert_eq!(
            rule.manifest_declares_dependency(r#"{ "devDependencies": { "tailwindcss": "^4" } }"#),
            Some(true)
        );
        assert_eq!(
            rule.manifest_declares_dependency(
                r#"{ "dependencies": { "@tailwindcss/vite": "^4" } }"#
            ),
            Some(true)
        );
        assert_eq!(
            rule.manifest_declares_dependency(
                r#"{ "scripts": { "build": "tailwindcss -i in.css" }, "dependencies": { "react": "19" } }"#
            ),
            Some(false)
        );
        assert_eq!(rule.manifest_declares_dependency("not json"), None);
    }

    #[test]
    fn workspace_file_patterns_match_at_any_depth() {
        let rule = ServerActivationRule::new(&["**/tailwind.config.{js,ts}", "**/.obsidian"], &[]);

        assert!(rule.matches_workspace_file("tailwind.config.js"));
        assert!(rule.matches_workspace_file("apps/web/tailwind.config.ts"));
        assert!(rule.matches_workspace_file(".obsidian"));
        assert!(rule.matches_workspace_file("notes/.obsidian"));
        assert!(!rule.matches_workspace_file("src/tailwind.rs"));
        assert!(!rule.matches_workspace_file("tailwind.config.json"));
    }

    #[gpui::test]
    fn a_server_pinned_by_the_project_waits_for_its_installation(cx: &mut TestAppContext) {
        let languages = Arc::new(LanguageRegistry::test(cx.executor()));
        let type_checker = LanguageServerName::new_static("type-checker");
        languages.register_server_project_packages(type_checker.clone(), &["typescript"]);
        let gate = ServerActivationGate::new(languages).0;
        let worktree_id = WorktreeId::from_usize(1);

        assert_eq!(
            gate.installation(
                worktree_id,
                &LanguageServerName::new_static("unpinned-server")
            ),
            Some(None),
            "a server no project pins always runs Flint's copy"
        );
        assert!(!gate.is_active(worktree_id, &type_checker, || None));
        assert_eq!(gate.installation(worktree_id, &type_checker), None);

        assert!(gate.record_installation(
            worktree_id,
            &type_checker,
            Some("typescript@7.0.0".into())
        ));
        assert!(gate.record(worktree_id, &type_checker, Some(true)));
        assert!(gate.is_active(worktree_id, &type_checker, || None));
        assert_eq!(
            gate.installation(worktree_id, &type_checker),
            Some(Some("typescript@7.0.0".into()))
        );
        assert!(
            !gate.record_installation(worktree_id, &type_checker, Some("typescript@7.0.0".into())),
            "the same version again is no change"
        );
    }

    fn excluded_changes(entries: &[(&str, PathChange)]) -> UpdatedExcludedPathsSet {
        Arc::from(
            entries
                .iter()
                .map(|(path, change)| (Arc::from(util::rel_path::rel_path(path)), *change))
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn excluded_package_installs_affect_installation_probes() {
        assert!(changes_affect_excluded_installation(&excluded_changes(&[
            ("node_modules", PathChange::Added),
            ("node_modules", PathChange::Removed),
            ("node_modules/oxlint", PathChange::Added),
            ("node_modules/oxlint", PathChange::Removed),
            ("node_modules/oxlint", PathChange::AddedOrUpdated),
            ("node_modules/oxlint/package.json", PathChange::Added),
            ("node_modules/oxlint/package.json", PathChange::Updated),
            ("node_modules/@biomejs/biome", PathChange::Added),
            ("node_modules/@biomejs/biome", PathChange::Removed),
            (
                "node_modules/@biomejs/biome/package.json",
                PathChange::Updated
            ),
            ("node_modules/.package-lock.json", PathChange::Updated),
            ("packages/web/node_modules/eslint", PathChange::Added),
            (
                "packages/web/node_modules/eslint/package.json",
                PathChange::Added
            ),
        ])));
        assert!(!changes_affect_excluded_installation(&excluded_changes(&[
            ("node_modules/oxlint", PathChange::Updated),
            ("node_modules/oxlint/index.js", PathChange::Added),
            ("node_modules/oxlint/bin/oxlint", PathChange::Updated),
            ("node_modules/.bin/oxlint", PathChange::Updated),
            ("node_modules/.cache/chunk.js", PathChange::Added),
        ])));
    }

    #[gpui::test]
    async fn probe_installation_finds_the_version_node_resolves(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/repo"),
            json!({
                "node_modules": {
                    "typescript": { "package.json": r#"{ "name": "typescript", "version": "7.0.1" }"# },
                },
                "packages": {
                    "legacy": {
                        "node_modules": {
                            "typescript": { "package.json": r#"{ "version": "5.9.3" }"# },
                        },
                    },
                    "web": {},
                },
            }),
        )
        .await;
        fs.insert_tree(path!("/elsewhere"), json!({ "app": {} }))
            .await;
        let packages = ["typescript".to_string()];

        assert_eq!(
            probe_installation(
                &packages,
                Path::new(path!("/repo/packages/legacy")),
                fs.as_ref()
            )
            .await,
            Some("typescript@5.9.3".into()),
            "the nearest node_modules wins"
        );
        assert_eq!(
            probe_installation(
                &packages,
                Path::new(path!("/repo/packages/web")),
                fs.as_ref()
            )
            .await,
            Some("typescript@7.0.1".into()),
            "a package of a monorepo resolves the repository's installation"
        );
        assert_eq!(
            probe_installation(&packages, Path::new(path!("/elsewhere/app")), fs.as_ref()).await,
            None
        );
    }

    #[gpui::test]
    async fn probe_installation_resolves_packages_from_a_linked_worktrees_repository(
        cx: &mut TestAppContext,
    ) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/repos/app"),
            json!({
                ".git": {
                    "worktrees": {
                        "feature": {
                            "commondir": "../..",
                            "HEAD": "ref: refs/heads/feature",
                            "gitdir": "/worktrees/feature/.git",
                        },
                    },
                },
                "node_modules": {
                    "typescript": { "package.json": r#"{ "name": "typescript", "version": "7.0.1" }"# },
                },
                "package.json": "{}",
                "src": { "main.ts": "" },
            }),
        )
        .await;
        fs.insert_tree(
            path!("/worktrees/feature"),
            json!({
                ".git": "gitdir: /repos/app/.git/worktrees/feature",
                "package.json": "{}",
                "src": { "main.rs": "" },
                "packages": {
                    "web": { "src": { "main.rs": "" } },
                },
            }),
        )
        .await;
        let packages = ["typescript".to_string()];

        assert_eq!(
            probe_installation(
                &packages,
                Path::new(path!("/worktrees/feature")),
                fs.as_ref()
            )
            .await,
            Some("typescript@7.0.1".into()),
            "a linked worktree resolves its repository's installation"
        );
        assert_eq!(
            probe_installation(
                &packages,
                Path::new(path!("/worktrees/feature/packages/web")),
                fs.as_ref()
            )
            .await,
            Some("typescript@7.0.1".into()),
            "a package inside a linked worktree resolves the repository's installation"
        );

        fs.save(
            path!("/worktrees/feature/node_modules/typescript/package.json").as_ref(),
            &r#"{ "name": "typescript", "version": "7.1.0" }"#.into(),
            Default::default(),
        )
        .await
        .unwrap();

        assert_eq!(
            probe_installation(
                &packages,
                Path::new(path!("/worktrees/feature")),
                fs.as_ref()
            )
            .await,
            Some("typescript@7.1.0".into()),
            "a worktree's own installation overrides its repository's"
        );
        assert_eq!(
            probe_installation(
                &packages,
                Path::new(path!("/worktrees/feature/packages/web")),
                fs.as_ref()
            )
            .await,
            Some("typescript@7.1.0".into()),
            "a package inside the worktree uses the worktree's installation"
        );
    }
    #[gpui::test]
    async fn probe_reads_nested_manifests_and_marker_directories(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/root"),
            json!({
                "apps": {
                    "web": {
                        "package.json": r#"{ "devDependencies": { "tailwindcss": "^4" } }"#,
                    },
                },
                "notes": {
                    ".obsidian": {},
                    "index.md": "",
                },
                "plain": {
                    "package.json": r#"{ "dependencies": { "react": "19" } }"#,
                },
            }),
        )
        .await;
        let project = Project::test(
            fs.clone(),
            [
                path!("/root/apps").as_ref(),
                path!("/root/notes").as_ref(),
                path!("/root/plain").as_ref(),
            ],
            cx,
        )
        .await;
        let snapshots = project.read_with(cx, |project, cx| {
            project
                .worktrees(cx)
                .map(|worktree| {
                    let worktree = worktree.read(cx);
                    (
                        worktree.root_name().as_unix_str().to_string(),
                        worktree.snapshot(),
                    )
                })
                .collect::<Vec<_>>()
        });
        let snapshot_for = |name: &str| {
            &snapshots
                .iter()
                .find(|(root_name, _)| root_name.as_str() == name)
                .expect("worktree should exist")
                .1
        };
        let notes_rule = ServerActivationRule::new(&["**/.obsidian"], &[]);

        assert_eq!(
            probe(&tailwind_rule(), snapshot_for("apps"), fs.as_ref()).await,
            Some(true)
        );
        assert_eq!(
            probe(&tailwind_rule(), snapshot_for("plain"), fs.as_ref()).await,
            Some(false)
        );
        assert_eq!(
            probe(&notes_rule, snapshot_for("notes"), fs.as_ref()).await,
            Some(true)
        );
        assert_eq!(
            probe(&notes_rule, snapshot_for("plain"), fs.as_ref()).await,
            Some(false)
        );
    }

    #[gpui::test]
    async fn probe_counts_the_monorepo_above_a_package_opened_on_its_own(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = SettingsStore::test(cx);
            cx.set_global(settings_store);
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/monorepo"),
            json!({
                ".git": {},
                "package.json": r#"{ "devDependencies": { "tailwindcss": "^4" } }"#,
                "apps": { "web": { "src": { "main.ts": "" } } },
            }),
        )
        .await;
        fs.insert_tree(
            path!("/configured"),
            json!({
                ".git": {},
                "tailwind.config.ts": "",
                "apps": { "admin": { "src": { "main.ts": "" } } },
            }),
        )
        .await;
        fs.insert_tree(
            path!("/home"),
            json!({
                "package.json": r#"{ "devDependencies": { "tailwindcss": "^4" } }"#,
                "scratch": { "notes": { "main.ts": "" } },
            }),
        )
        .await;
        let worktree_roots = [
            path!("/monorepo/apps/web"),
            path!("/configured/apps/admin"),
            path!("/home/scratch/notes"),
        ];
        let project = Project::test(
            fs.clone(),
            worktree_roots.iter().map(|root| Path::new(*root)),
            cx,
        )
        .await;
        let snapshots = project.read_with(cx, |project, cx| {
            project
                .worktrees(cx)
                .map(|worktree| worktree.read(cx).snapshot())
                .collect::<Vec<_>>()
        });
        let snapshot_for = |root: &str| {
            snapshots
                .iter()
                .find(|snapshot| snapshot.abs_path().as_ref() == Path::new(root))
                .expect("worktree should exist")
        };

        assert_eq!(
            probe(
                &tailwind_rule(),
                snapshot_for(worktree_roots[0]),
                fs.as_ref()
            )
            .await,
            Some(true),
            "the root package.json of the repository declares the dependency"
        );
        assert_eq!(
            probe(
                &tailwind_rule(),
                snapshot_for(worktree_roots[1]),
                fs.as_ref()
            )
            .await,
            Some(true),
            "the repository root keeps the configuration file"
        );
        assert_eq!(
            probe(
                &tailwind_rule(),
                snapshot_for(worktree_roots[2]),
                fs.as_ref()
            )
            .await,
            Some(false),
            "outside a repository, directories above the project do not count"
        );
        assert_eq!(
            probe(
                &ServerActivationRule::new(&["**/.obsidian"], &[]),
                snapshot_for(worktree_roots[0]),
                fs.as_ref()
            )
            .await,
            Some(false),
            "only Node tools, which resolve up the tree, look above the project"
        );
    }
}
