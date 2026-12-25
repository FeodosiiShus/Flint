use futures::FutureExt as _;
use gpui::{AppContext as _, TestAppContext};
use parking_lot::Mutex;

use super::*;

const CLAUDE: Package = Package {
    name: "@agentclientprotocol/claude-agent-acp",
    program: "claude-agent-acp",
};

/// A registry whose newest version the test sets.
#[derive(Default)]
struct FakeSource {
    latest: Mutex<Option<Version>>,
    requests: Mutex<Vec<String>>,
    cuts_off: Mutex<bool>,
    does_not_start: Mutex<bool>,
}

#[async_trait]
impl AdapterSource for FakeSource {
    async fn latest(&self, package: &str) -> Result<Version> {
        self.requests.lock().push(format!("latest {package}"));
        self.latest
            .lock()
            .clone()
            .context("the registry cannot be reached")
    }

    async fn install(&self, directory: &Path, package: &str, version: &Version) -> Result<()> {
        self.requests
            .lock()
            .push(format!("install {package} {version}"));
        let programs = directory.join("node_modules/.bin");
        std::fs::create_dir_all(&programs)?;
        std::fs::write(programs.join(CLAUDE.program), version.to_string())?;
        if *self.cuts_off.lock() {
            futures::future::pending::<()>().await;
        }
        Ok(())
    }

    async fn verify(&self, _: &AgentCommand, _: &BackgroundExecutor) -> Result<()> {
        if *self.does_not_start.lock() {
            bail!("it ended without an answer");
        }
        Ok(())
    }
}

struct Setup {
    root: tempfile::TempDir,
    source: Arc<FakeSource>,
    adapters: Arc<Adapters>,
}

fn setup() -> Setup {
    let root = tempfile::tempdir().expect("a temporary directory can be made");
    let source = Arc::new(FakeSource::default());
    let adapters = Adapters::new(root.path().to_path_buf(), source.clone());
    Setup {
        root,
        source,
        adapters,
    }
}

impl Setup {
    fn publish(&self, version: &str) {
        *self.source.latest.lock() = Some(Version::parse(version).expect("a version"));
    }

    fn make_update_due(&self) {
        std::fs::remove_file(self.adapters.checked_path(CLAUDE)).ok();
    }

    async fn update(&self, cx: &mut TestAppContext) -> Result<()> {
        self.make_update_due();
        let executor = cx.executor();
        self.adapters
            .update(&npx(), Duration::ZERO, &executor)
            .await
    }

    async fn note(&self, program: &Path, outcome: StartOutcome, cx: &mut TestAppContext) {
        let executor = cx.executor();
        self.adapters
            .note_start(&npx(), program, outcome, &executor)
            .await
            .unwrap();
    }

    /// Where the lasting link leads to.
    fn current(&self) -> String {
        let link = self.adapters.directory(CLAUDE).join(CURRENT);
        std::fs::read_to_string(link.join("node_modules/.bin").join(CLAUDE.program)).unwrap()
    }

    fn installed(&self) -> Vec<String> {
        self.adapters
            .versions(CLAUDE)
            .iter()
            .map(Version::to_string)
            .collect()
    }
}

fn npx() -> AgentCommand {
    AgentCommand {
        program: "/bin/npx".into(),
        arguments: vec!["-y".to_string(), CLAUDE.name.to_string()],
        environment: vec![(
            "CLAUDE_CODE_EXECUTABLE".to_string(),
            "/bin/claude".to_string(),
        )],
    }
}

/// The version that would be started now.
fn started(adapters: &Adapters) -> Option<String> {
    let command = adapters.installed_command(&npx())?;
    assert_eq!(command.environment, npx().environment);
    assert!(command.arguments.is_empty());
    std::fs::read_to_string(command.program).ok()
}

#[gpui::test]
async fn npx_runs_the_adapter_until_it_is_installed(cx: &mut TestAppContext) {
    let setup = setup();
    let executor = cx.executor();
    let launcher = ProcessLauncher::new(AgentProcesses::default(), Some(setup.adapters.clone()));
    // The registry cannot be reached, but npx may still have the adapter.
    let command = launcher.resolve(npx(), &executor).await.unwrap();
    assert_eq!(command, npx());
    assert!(setup.source.requests.lock().is_empty());
    launcher
        .note_start(npx(), npx().program, StartOutcome::Answered, &executor)
        .await;
    assert_eq!(launcher.resolve(npx(), &executor).await.unwrap(), npx());

    setup.publish("1.0.0");
    launcher
        .note_start(npx(), npx().program, StartOutcome::Failed, &executor)
        .await;
    assert_eq!(setup.installed(), Vec::<String>::new());
    launcher
        .note_start(npx(), npx().program, StartOutcome::Answered, &executor)
        .await;
    assert_eq!(started(&setup.adapters).as_deref(), Some("1.0.0"));
    let requests = setup.source.requests.lock().clone();
    assert!(requests.iter().all(|request| request.contains(CLAUDE.name)));
}

#[gpui::test]
async fn an_installed_adapter_starts_without_the_registry(cx: &mut TestAppContext) {
    let setup = setup();
    setup.publish("1.0.0");
    setup.update(cx).await.unwrap();
    *setup.source.latest.lock() = None;
    setup.source.requests.lock().clear();
    setup.make_update_due();

    let executor = cx.executor();
    let launcher = ProcessLauncher::new(AgentProcesses::default(), Some(setup.adapters.clone()));
    let resolved = launcher.resolve(npx(), &executor).now_or_never();
    let command = resolved.expect("it waits for nothing").unwrap();
    assert!(command.program.starts_with(setup.root.path()));
    cx.run_until_parked();
    assert_eq!(*setup.source.requests.lock(), Vec::<String>::new());

    cx.executor().advance_clock(UPDATE_DELAY);
    cx.run_until_parked();
    assert_eq!(setup.source.requests.lock().len(), 1, "asked later");
    assert_eq!(started(&setup.adapters).as_deref(), Some("1.0.0"));
}

#[gpui::test]
async fn an_update_that_is_cut_off_or_broken_leaves_the_old_version(cx: &mut TestAppContext) {
    let setup = setup();
    setup.publish("1.0.0");
    setup.update(cx).await.unwrap();

    setup.publish("2.0.0");
    setup.make_update_due();
    *setup.source.cuts_off.lock() = true;
    let update = cx.background_spawn({
        let adapters = setup.adapters.clone();
        let executor = cx.executor();
        async move { adapters.update(&npx(), Duration::ZERO, &executor).await }
    });
    cx.run_until_parked();
    assert!(setup.adapters.directory(CLAUDE).join("staging").exists());
    drop(update);
    cx.run_until_parked();
    assert_eq!(started(&setup.adapters).as_deref(), Some("1.0.0"));

    *setup.source.cuts_off.lock() = false;
    *setup.source.does_not_start.lock() = true;
    let error = setup.update(cx).await.unwrap_err();
    assert!(format!("{error:#}").contains("version 2.0.0 does not start"));
    assert_eq!(started(&setup.adapters).as_deref(), Some("1.0.0"));

    *setup.source.does_not_start.lock() = false;
    setup.update(cx).await.unwrap();
    assert_eq!(started(&setup.adapters).as_deref(), Some("2.0.0"));
    assert!(!setup.adapters.directory(CLAUDE).join("staging").exists());
}

#[gpui::test]
async fn a_version_that_fails_gives_way_to_the_one_before_and_then_to_npx(cx: &mut TestAppContext) {
    let setup = setup();
    setup.publish("1.0.0");
    setup.update(cx).await.unwrap();
    setup.publish("2.0.0");
    setup.update(cx).await.unwrap();
    assert_eq!(setup.current(), "2.0.0");

    for next in [Some("1.0.0"), None] {
        let command = setup.adapters.installed_command(&npx()).unwrap();
        setup.note(&command.program, StartOutcome::Failed, cx).await;
        assert_eq!(started(&setup.adapters).as_deref(), next);
    }
    assert_eq!(setup.current(), "1.0.0");

    // Installed anew, as the registry has no other version.
    setup.update(cx).await.unwrap();
    assert_eq!(started(&setup.adapters).as_deref(), Some("2.0.0"));
}

#[gpui::test]
async fn a_version_that_opened_a_session_is_the_only_one_left(cx: &mut TestAppContext) {
    let setup = setup();
    setup.publish("1.0.0");
    setup.update(cx).await.unwrap();
    let old = setup.adapters.installed_command(&npx()).unwrap().program;
    let running = setup.adapters.hold(&old).unwrap();
    assert!(running.is_some());
    setup.publish("2.0.0");
    setup.update(cx).await.unwrap();
    let new = setup.adapters.installed_command(&npx()).unwrap().program;

    setup.note(&new, StartOutcome::Answered, cx).await;
    assert_eq!(setup.installed(), ["2.0.0", "1.0.0"], "not proven yet");
    setup.note(&new, StartOutcome::OpenedSession, cx).await;
    assert_eq!(setup.installed(), ["2.0.0", "1.0.0"], "an agent runs it");
    setup.publish("3.0.0");
    assert!(setup.update(cx).await.is_err(), "there are two already");

    drop(running);
    setup.note(&new, StartOutcome::OpenedSession, cx).await;
    assert_eq!(setup.installed(), ["2.0.0"]);
}

#[test]
fn the_command_to_sign_in_names_no_version() {
    let folder = "/Users/me/Library/Application Support/Flint/agent_adapters/claude-agent-acp";
    let file = "node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js";
    for version in ["1.0.0", "2.0.0"] {
        assert_eq!(
            lasting_path(&format!("{folder}/versions/{version}/{file}")),
            format!("{folder}/current/{file}")
        );
    }
    for other in [
        "/usr/bin/node",
        "--cli",
        "/opt/claude-agent-acp/versions/1/index.js",
    ] {
        assert_eq!(lasting_path(other), other);
    }
}

#[gpui::test]
async fn two_flints_install_once(cx: &mut TestAppContext) {
    let setup = setup();
    setup.publish("1.0.0");
    let other = Adapters::new(setup.root.path().to_path_buf(), setup.source.clone());
    let lock = other.lock_installs(CLAUDE).unwrap().expect("it is free");
    setup.update(cx).await.unwrap();
    assert!(
        setup.source.requests.lock().is_empty(),
        "the other one does"
    );

    let executor = cx.executor();
    other
        .install_latest(CLAUDE, &npx(), &executor)
        .await
        .unwrap();
    drop(lock);
    setup
        .adapters
        .update(&npx(), Duration::ZERO, &executor)
        .await
        .unwrap();
    let requests = setup.source.requests.lock().clone();
    let installs = requests
        .iter()
        .filter(|request| request.starts_with("install"));
    assert_eq!(installs.count(), 1);
    assert_eq!(started(&setup.adapters).as_deref(), Some("1.0.0"));
}
