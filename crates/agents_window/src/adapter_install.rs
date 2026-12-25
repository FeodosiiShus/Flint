//! Keeps the adapters of Claude Code and Codex installed for Flint, so that they are started
//! directly. `npx` asks the npm registry first when it last did so a while ago, and downloads the
//! adapter whenever there is a new version, all before the agent starts. It still runs the adapter
//! while there is no version that works.
//!
//! A folder in `versions` is complete and has been started once: it is made elsewhere and renamed.
//! The locks are held by open files, so none is left behind by a process that ends.

use std::{
    fs::{File, TryLockError},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::{Context as _, Result, bail};
use async_trait::async_trait;
use futures::StreamExt as _;
use gpui::BackgroundExecutor;
use node_runtime::NodeRuntime;
use semver::Version;
use serde_json::{Value, json};
use util::ResultExt as _;

use crate::acp::{AgentCommand, AgentLauncher as _, AgentProcesses, ProcessLauncher, StartOutcome};

/// Where the adapters are in the data directory of Flint.
pub(crate) const FOLDER: &str = "agent_adapters";
const VERSIONS: &str = "versions";
const CURRENT: &str = "current";
const PACKAGES: [(&str, &str); 2] = [
    ("@agentclientprotocol/claude-agent-acp", "claude-agent-acp"),
    ("@agentclientprotocol/codex-acp", "codex-acp"),
];
/// How often a newer version is looked for.
const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// An update leaves the start of the agent alone.
pub(crate) const UPDATE_DELAY: Duration = Duration::from_secs(30);
const FIRST_ANSWER_LIMIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Package {
    name: &'static str,
    program: &'static str,
}

impl Package {
    /// The adapter that `command` would have `npx` run.
    pub(crate) fn of(command: &AgentCommand) -> Option<Self> {
        if command.program.file_name()? != "npx" {
            return None;
        }
        PACKAGES
            .into_iter()
            .find(|(name, _)| command.arguments.iter().any(|argument| argument == name))
            .map(|(name, program)| Self { name, program })
    }
}

/// Where the adapters come from. Tests have one without a network.
#[async_trait]
pub(crate) trait AdapterSource: Send + Sync {
    async fn latest(&self, package: &str) -> Result<Version>;
    async fn install(&self, directory: &Path, package: &str, version: &Version) -> Result<()>;
    /// Starts the adapter and waits for its first answer.
    async fn verify(&self, command: &AgentCommand, executor: &BackgroundExecutor) -> Result<()>;
}

pub(crate) struct NpmSource {
    pub node_runtime: NodeRuntime,
    pub processes: AgentProcesses,
}

#[async_trait]
impl AdapterSource for NpmSource {
    async fn latest(&self, package: &str) -> Result<Version> {
        self.node_runtime.npm_package_latest_version(package).await
    }

    async fn install(&self, directory: &Path, package: &str, version: &Version) -> Result<()> {
        self.node_runtime
            .npm_install_packages(directory, &[(package, &version.to_string())])
            .await
    }

    async fn verify(&self, command: &AgentCommand, executor: &BackgroundExecutor) -> Result<()> {
        let launcher = ProcessLauncher::new(self.processes.clone(), None);
        let mut transport = launcher.launch(command, &std::env::temp_dir(), executor)?;
        let question = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": 1, "clientCapabilities": {}}});
        transport.outgoing.unbounded_send(question.to_string())?;
        let answer = async {
            while let Some(line) = transport.incoming.next().await {
                let message = serde_json::from_str::<Value>(&line).unwrap_or_default();
                if message["id"] == 0 && message.get("result").is_some() {
                    return Ok(());
                }
            }
            bail!("it ended without an answer")
        };
        match futures::future::select(Box::pin(answer), executor.timer(FIRST_ANSWER_LIMIT)).await {
            futures::future::Either::Left((answer, _)) => answer,
            futures::future::Either::Right(_) => bail!("it does not answer"),
        }
    }
}

pub(crate) struct Adapters {
    root: PathBuf,
    source: Arc<dyn AdapterSource>,
}

impl Adapters {
    pub(crate) fn new(root: PathBuf, source: Arc<dyn AdapterSource>) -> Arc<Self> {
        Arc::new(Self { root, source })
    }

    fn directory(&self, package: Package) -> PathBuf {
        self.root.join(package.program)
    }

    fn version_directory(&self, package: Package, version: &Version) -> PathBuf {
        self.directory(package)
            .join(VERSIONS)
            .join(version.to_string())
    }

    fn lock_path(&self, package: Package, version: &Version) -> PathBuf {
        self.directory(package)
            .join("locks")
            .join(version.to_string())
    }

    fn failed_path(&self, package: Package, version: &Version) -> PathBuf {
        self.lock_path(package, version)
            .with_added_extension("failed")
    }

    /// The installed versions, the newest first.
    fn versions(&self, package: Package) -> Vec<Version> {
        let Ok(entries) = std::fs::read_dir(self.directory(package).join(VERSIONS)) else {
            return Vec::new();
        };
        let mut versions = entries
            .filter_map(|entry| Version::parse(entry.ok()?.file_name().to_str()?).ok())
            .collect::<Vec<_>>();
        versions.sort_by(|left, right| right.cmp(left));
        versions
    }

    /// The newest version that did not fail to start.
    fn usable(&self, package: Package) -> Option<Version> {
        self.versions(package)
            .into_iter()
            .find(|version| !self.failed_path(package, version).exists())
    }

    fn command_in(directory: &Path, package: Package, command: &AgentCommand) -> AgentCommand {
        AgentCommand {
            program: directory
                .join("node_modules")
                .join(".bin")
                .join(package.program),
            arguments: Vec::new(),
            environment: command.environment.clone(),
        }
    }

    /// The command that starts the installed adapter instead of `npx`.
    pub(crate) fn installed_command(&self, command: &AgentCommand) -> Option<AgentCommand> {
        let package = Package::of(command)?;
        let version = self.usable(package)?;
        let directory = self.version_directory(package, &version);
        Some(Self::command_in(&directory, package, command))
    }

    /// Installs the newest version for the next start, unless that was looked for lately. Leaves it
    /// to another Flint that is at it.
    pub(crate) async fn update(
        &self,
        command: &AgentCommand,
        delay: Duration,
        executor: &BackgroundExecutor,
    ) -> Result<()> {
        let package = Package::of(command).context("not an adapter")?;
        if !self.is_update_due(package) {
            return Ok(());
        }
        if !delay.is_zero() {
            executor.timer(delay).await;
        }
        let Some(_lock) = self.lock_installs(package)? else {
            return Ok(());
        };
        if !self.is_update_due(package) {
            return Ok(());
        }
        self.install_latest(package, command, executor).await
    }

    /// Follows an agent that was started for `command` with `program`.
    pub(crate) async fn note_start(
        &self,
        command: &AgentCommand,
        program: &Path,
        outcome: StartOutcome,
        executor: &BackgroundExecutor,
    ) -> Result<()> {
        let Some((package, version)) = self.package_and_version(program) else {
            // `npx` ran the adapter, so what is installed now is in the cache of npm.
            return match outcome {
                StartOutcome::Answered => self.update(command, Duration::ZERO, executor).await,
                StartOutcome::Failed | StartOutcome::OpenedSession => Ok(()),
            };
        };
        match outcome {
            StartOutcome::Failed => {
                File::create(self.failed_path(package, &version))?;
                self.point_to_usable(package)
            }
            StartOutcome::Answered => Ok(()),
            // Now the version before it is not needed any more.
            StartOutcome::OpenedSession => {
                let Some(_lock) = self.lock_installs(package)? else {
                    return Ok(());
                };
                if self.usable(package) == Some(version) {
                    self.remove_unused(package)?;
                }
                Ok(())
            }
        }
    }

    fn is_update_due(&self, package: Package) -> bool {
        std::fs::metadata(self.checked_path(package))
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|checked| SystemTime::now().duration_since(checked).ok())
            .is_none_or(|age| age >= UPDATE_INTERVAL)
    }

    fn checked_path(&self, package: Package) -> PathBuf {
        self.directory(package).join("checked")
    }

    /// `None` while another one has it.
    fn lock_installs(&self, package: Package) -> Result<Option<File>> {
        let lock = open_lock(&self.directory(package).join("install.lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error).context("locking"),
        }
    }

    /// Needs the install lock.
    async fn install_latest(
        &self,
        package: Package,
        command: &AgentCommand,
        executor: &BackgroundExecutor,
    ) -> Result<()> {
        let directory = self.directory(package);
        let staging = directory.join("staging");
        // Left by an installation that was cut off.
        if staging.exists() {
            std::fs::remove_dir_all(&staging).context("removing an unfinished installation")?;
        }
        let version = self.source.latest(package.name).await?;
        let is_installed = self.versions(package).contains(&version)
            && !self.failed_path(package, &version).exists();
        if !is_installed {
            if !self.remove_unused(package)? {
                bail!("an older version is still in use");
            }
            std::fs::create_dir_all(&staging)?;
            let installed = async {
                self.source
                    .install(&staging, package.name, &version)
                    .await?;
                self.source
                    .verify(&Self::command_in(&staging, package, command), executor)
                    .await
                    .with_context(|| format!("version {version} does not start"))
            }
            .await;
            if let Err(error) = installed {
                std::fs::remove_dir_all(&staging).log_err();
                return Err(error);
            }
            let target = self.version_directory(package, &version);
            std::fs::create_dir_all(directory.join(VERSIONS))?;
            std::fs::rename(&staging, &target).context("putting the new version in place")?;
            self.point_to_usable(package)?;
        }
        File::create(self.checked_path(package)).context("noting the update")?;
        Ok(())
    }

    /// Removes all versions but the one that is started, and says whether none was in use.
    fn remove_unused(&self, package: Package) -> Result<bool> {
        let kept = self.usable(package);
        let mut is_all_removed = true;
        for version in self.versions(package) {
            if Some(&version) == kept.as_ref() {
                continue;
            }
            let lock = open_lock(&self.lock_path(package, &version))?;
            if lock.try_lock().is_err() {
                is_all_removed = false;
                continue;
            }
            std::fs::remove_dir_all(self.version_directory(package, &version))
                .with_context(|| format!("removing version {version}"))?;
            let failed = self.failed_path(package, &version);
            if failed.exists() {
                std::fs::remove_file(failed)?;
            }
        }
        Ok(is_all_removed)
    }

    /// Has the link that [`lasting_path`] names lead to the version that is started.
    fn point_to_usable(&self, package: Package) -> Result<()> {
        let Some(version) = self.usable(package) else {
            return Ok(());
        };
        let directory = self.directory(package);
        let next = directory.join("next");
        if next.symlink_metadata().is_ok() {
            std::fs::remove_file(&next)?;
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(Path::new(VERSIONS).join(version.to_string()), &next)?;
            std::fs::rename(&next, directory.join(CURRENT)).context("switching the version")?;
        }
        Ok(())
    }

    fn package_and_version(&self, program: &Path) -> Option<(Package, Version)> {
        let mut parts = program.strip_prefix(&self.root).ok()?.iter();
        let folder = parts.next()?;
        let (name, program) = PACKAGES
            .into_iter()
            .find(|(_, program)| folder == *program)?;
        if parts.next()? != VERSIONS {
            return None;
        }
        let version = Version::parse(parts.next()?.to_str()?).ok()?;
        Some((Package { name, program }, version))
    }

    /// Keeps the version `program` belongs to from being removed until the file is dropped.
    pub(crate) fn hold(&self, program: &Path) -> Result<Option<File>> {
        let Some((package, version)) = self.package_and_version(program) else {
            return Ok(None);
        };
        let lock = open_lock(&self.lock_path(package, &version))?;
        if lock.try_lock_shared().is_err() {
            bail!(
                "{} {version} is being replaced. Try again.",
                package.program
            );
        }
        Ok(Some(lock))
    }
}

/// `path` as it stays when its version of an adapter is replaced, for a command that the user runs
/// later.
pub(crate) fn lasting_path(path: &str) -> String {
    let mut parts = path.split('/').collect::<Vec<_>>();
    let folder = parts.windows(3).position(|parts| {
        parts[0] == FOLDER
            && PACKAGES.iter().any(|(_, program)| parts[1] == *program)
            && parts[2] == VERSIONS
    });
    if let Some(folder) = folder
        && folder + 3 < parts.len()
    {
        parts.splice(folder + 2..folder + 4, [CURRENT]);
    }
    parts.join("/")
}

fn open_lock(path: &Path) -> Result<File> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

#[cfg(test)]
mod tests;
