//! What GitHub says about the pull request of the session on screen: read with the user's own
//! `gh`, and never changed.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use editor::Editor;
use gpui::{AsyncApp, Context, Entity, SharedString, Task, WeakEntity};
use serde::Deserialize;
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};

use crate::usage::CommandRunner;

/// How long the checks run before they are read again.
const CHECKS_INTERVAL: Duration = Duration::from_secs(60);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// How often a pull request without checks is read again: they start a moment after a push.
const LOOKS_FOR_FIRST_CHECKS: usize = 2;
const MAX_NAME_LENGTH: usize = 120;
const FIELDS: &str = "number,title,url,state,isDraft,headRefOid,statusCheckRollup";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub(crate) enum PullRequestState {
    Open,
    Closed,
    Merged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckState {
    Running,
    Passed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Check {
    pub(crate) name: SharedString,
    pub(crate) state: CheckState,
    pub(crate) url: Option<SharedString>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PullRequest {
    pub(crate) number: u64,
    pub(crate) title: SharedString,
    pub(crate) url: Option<SharedString>,
    pub(crate) state: PullRequestState,
    pub(crate) is_draft: bool,
    /// The commit the checks belong to.
    pub(crate) head: String,
    pub(crate) checks: Vec<Check>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequestAnswer {
    number: u64,
    title: String,
    url: String,
    state: PullRequestState,
    is_draft: bool,
    head_ref_oid: String,
    #[serde(default)]
    status_check_rollup: Option<Vec<CheckAnswer>>,
}

/// A check of GitHub Actions or an app, or the status another service gave the commit.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct CheckAnswer {
    name: Option<String>,
    workflow_name: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    details_url: Option<String>,
    started_at: Option<String>,
    context: Option<String>,
    state: Option<String>,
    target_url: Option<String>,
}

/// Text from GitHub as one short line.
fn single_line(text: &str) -> String {
    let words = text
        .split(|character: char| character.is_whitespace() || character.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    util::truncate_and_trailoff(&words, MAX_NAME_LENGTH)
}

fn web_address(url: Option<String>) -> Option<SharedString> {
    let url = url::Url::parse(&url?).ok()?;
    (url.scheme() == "https").then(|| String::from(url).into())
}

impl CheckAnswer {
    fn into_check(self) -> Option<Check> {
        let state = match (self.state.as_deref(), self.status.as_deref()) {
            (Some("SUCCESS"), _) => CheckState::Passed,
            (Some("PENDING" | "EXPECTED"), _) => CheckState::Running,
            (Some(_), _) => CheckState::Failed,
            (None, Some("COMPLETED")) => match self.conclusion.as_deref() {
                Some("SUCCESS" | "NEUTRAL" | "SKIPPED") => CheckState::Passed,
                Some("CANCELLED" | "STALE") => CheckState::Cancelled,
                Some(_) | None => CheckState::Failed,
            },
            (None, _) => CheckState::Running,
        };
        let name = self.name.or(self.context)?;
        let name = match self.workflow_name.filter(|workflow| !workflow.is_empty()) {
            Some(workflow) => format!("{workflow} / {name}"),
            None => name,
        };
        Some(Check {
            name: single_line(&name).into(),
            state,
            url: web_address(self.details_url.or(self.target_url)),
        })
    }
}

impl PullRequest {
    fn parse(json: &str) -> Result<Self> {
        let answer: PullRequestAnswer =
            serde_json::from_str(json).context("reading what gh says about the pull request")?;
        let mut runs = answer.status_check_rollup.unwrap_or_default();
        runs.sort_by(|left, right| left.started_at.cmp(&right.started_at));
        // A check that ran again is listed once for each run.
        let mut checks = Vec::<Check>::new();
        for check in runs.into_iter().filter_map(CheckAnswer::into_check) {
            match checks.iter_mut().find(|earlier| earlier.name == check.name) {
                Some(earlier) => *earlier = check,
                None => checks.push(check),
            }
        }
        checks.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(Self {
            number: answer.number,
            title: single_line(&answer.title).into(),
            url: web_address(Some(answer.url)),
            state: answer.state,
            is_draft: answer.is_draft,
            head: answer.head_ref_oid,
            checks,
        })
    }

    fn count(&self, state: CheckState) -> usize {
        self.checks
            .iter()
            .filter(|check| check.state == state)
            .count()
    }

    fn failed_checks(&self) -> impl Iterator<Item = &Check> {
        self.checks
            .iter()
            .filter(|check| check.state == CheckState::Failed)
    }

    /// The state in a few words, for the header of the session.
    fn summary(&self) -> String {
        let failed = self.count(CheckState::Failed);
        let running = self.count(CheckState::Running);
        match self.state {
            PullRequestState::Merged => "Merged".into(),
            PullRequestState::Closed => "Closed".into(),
            PullRequestState::Open if failed > 0 => format!("{failed} failed"),
            PullRequestState::Open if running > 0 => format!("{running} running"),
            PullRequestState::Open if self.count(CheckState::Cancelled) > 0 => "Cancelled".into(),
            PullRequestState::Open if !self.checks.is_empty() => "Passed".into(),
            PullRequestState::Open if self.is_draft => "Draft".into(),
            PullRequestState::Open => "Open".into(),
        }
    }

    fn color(&self) -> Color {
        match self.state {
            PullRequestState::Merged | PullRequestState::Closed => Color::Muted,
            PullRequestState::Open if self.count(CheckState::Failed) > 0 => Color::Error,
            PullRequestState::Open
                if self.checks.is_empty()
                    || self.count(CheckState::Running) > 0
                    || self.count(CheckState::Cancelled) > 0 =>
            {
                Color::Muted
            }
            PullRequestState::Open => Color::Success,
        }
    }

    /// Asks the agent to fix what failed. It has the names and addresses, not the logs, which
    /// anyone who can open a pull request writes.
    fn request_to_fix(&self) -> String {
        let mut text = format!("These checks of pull request #{} failed:\n", self.number);
        for check in self.failed_checks() {
            // Else a name could mention a file, which would go along with the message.
            let name = check.name.replace('@', "(at)");
            text.push_str(&format!("- {name}"));
            if let Some(url) = &check.url {
                text.push_str(&format!(": {url}"));
            }
            text.push('\n');
        }
        text.push_str("\nFind the cause and fix it.");
        text
    }
}

/// Why the pull request is looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Occasion {
    /// The session came on screen, or the user came back to it.
    Shown,
    TurnFinished,
    Refresh,
    Interval,
}

#[derive(Default)]
struct Known {
    /// The branch and commit checked out when GitHub answered last.
    checkout: Option<Checkout>,
    pull_request: Option<PullRequest>,
    looked_at: Option<Instant>,
    looks_without_checks: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Checkout {
    commit: String,
    branch: String,
}

impl Known {
    fn awaits_checks(&self) -> bool {
        self.pull_request.as_ref().is_some_and(|pull_request| {
            pull_request.state == PullRequestState::Open
                && (pull_request.count(CheckState::Running) > 0
                    || pull_request.checks.is_empty()
                        && self.looks_without_checks < LOOKS_FOR_FIRST_CHECKS)
        })
    }

    /// Whether nothing new can be learned until there is another commit.
    fn is_settled(&self) -> bool {
        let Some((pull_request, checkout)) = self.pull_request.as_ref().zip(self.checkout.as_ref())
        else {
            return false;
        };
        !self.awaits_checks()
            && (pull_request.state != PullRequestState::Open
                || pull_request.head == checkout.commit)
    }

    /// How long to wait before GitHub is asked, or `None` to leave it alone.
    fn delay(&self, occasion: Occasion, checkout: &Checkout, now: Instant) -> Option<Duration> {
        if self.checkout.as_ref() != Some(checkout) {
            return Some(Duration::ZERO);
        }
        match occasion {
            Occasion::Refresh | Occasion::Interval => Some(Duration::ZERO),
            _ if self.is_settled() => None,
            Occasion::TurnFinished => Some(Duration::ZERO),
            Occasion::Shown => {
                let since = now.saturating_duration_since(self.looked_at?);
                let rest = CHECKS_INTERVAL.saturating_sub(since);
                (rest.is_zero() || self.awaits_checks()).then_some(rest)
            }
        }
    }
}

/// Reads the pull request of one folder at a time: that of the session the user looks at.
pub(crate) struct PullRequestMonitor {
    commands: Arc<dyn CommandRunner>,
    watched: Option<PathBuf>,
    known: HashMap<PathBuf, Known>,
    _look: Task<()>,
}

impl PullRequestMonitor {
    pub(crate) fn new(commands: Arc<dyn CommandRunner>) -> Self {
        Self {
            commands,
            watched: None,
            known: HashMap::new(),
            _look: Task::ready(()),
        }
    }

    /// Watches the pull request of `directory`, or none while the user is elsewhere.
    pub(crate) fn watch(&mut self, directory: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.watched == directory {
            return;
        }
        self.watched = directory;
        self.look(Occasion::Shown, cx);
    }

    /// The agent in `directory` may have committed, pushed or opened a pull request.
    pub(crate) fn turn_finished(&mut self, directory: &Path, cx: &mut Context<Self>) {
        if self.watched.as_deref() == Some(directory) {
            self.look(Occasion::TurnFinished, cx);
        }
    }

    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.look(Occasion::Refresh, cx);
    }

    pub(crate) fn pull_request(&self, directory: &Path) -> Option<&PullRequest> {
        self.known.get(directory)?.pull_request.as_ref()
    }

    fn look(&mut self, occasion: Occasion, cx: &mut Context<Self>) {
        self._look = match self.watched.clone() {
            Some(directory) => cx.spawn(async move |this, cx| {
                Self::keep_looking(this, directory, occasion, cx).await;
            }),
            None => Task::ready(()),
        };
    }

    async fn keep_looking(
        this: WeakEntity<Self>,
        directory: PathBuf,
        mut occasion: Occasion,
        cx: &mut AsyncApp,
    ) {
        let Ok(commands) = this.read_with(cx, |this, _| this.commands.clone()) else {
            return;
        };
        loop {
            let checkout = match read_checkout(commands.as_ref(), &directory).await {
                Ok(checkout) => checkout,
                Err(error) => {
                    log::debug!("no commit to look up a pull request for: {error:#}");
                    None
                }
            };
            let Some(checkout) = checkout else {
                this.update(cx, |this, cx| {
                    if this.known.remove(&directory).is_some() {
                        cx.notify();
                    }
                })
                .ok();
                return;
            };
            let now = cx.background_executor().now();
            let Ok(Some(delay)) = this.read_with(cx, |this, _| match this.known.get(&directory) {
                Some(known) => known.delay(occasion, &checkout, now),
                None => Some(Duration::ZERO),
            }) else {
                return;
            };
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
                occasion = Occasion::Interval;
                continue;
            }

            let answer = read_pull_request(commands.as_ref(), &directory).await;
            let now = cx.background_executor().now();
            let Ok(goes_on) = this.update(cx, |this, cx| {
                this.apply(directory.clone(), checkout, answer, now, cx)
            }) else {
                return;
            };
            if !goes_on {
                return;
            }
            cx.background_executor().timer(CHECKS_INTERVAL).await;
            occasion = Occasion::Interval;
        }
    }

    /// Returns whether the checks are to be read again after a while.
    fn apply(
        &mut self,
        directory: PathBuf,
        checkout: Checkout,
        answer: Result<PullRequest>,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> bool {
        let known = self.known.entry(directory).or_default();
        known.looked_at = Some(now);
        let changed_branch = known
            .checkout
            .as_ref()
            .is_some_and(|previous| previous.branch != checkout.branch);
        let pull_request = match answer {
            Ok(pull_request) => Some(pull_request),
            Err(error) => {
                log::debug!("no pull request to show: {error:#}");
                let has_none = format!("{error:#}").contains("no pull requests found");
                // Without a connection the last answer is still the best one.
                known.pull_request.take_if(|_| !has_none && !changed_branch)
            }
        };
        let is_same_commit = known.checkout.as_ref() == Some(&checkout);
        let has_checks = pull_request
            .as_ref()
            .is_some_and(|pull_request| !pull_request.checks.is_empty());
        known.looks_without_checks = if has_checks {
            0
        } else if is_same_commit {
            known.looks_without_checks.saturating_add(1)
        } else {
            1
        };
        known.checkout = Some(checkout);
        known.pull_request = pull_request;
        cx.notify();
        known.awaits_checks()
    }
}

/// Asks GitHub for the pull request of the branch checked out in `directory`.
pub(crate) async fn read_pull_request(
    commands: &dyn CommandRunner,
    directory: &Path,
) -> Result<PullRequest> {
    let answer = commands
        .run_in(
            directory,
            "gh",
            &["pr", "view", "--json", FIELDS],
            COMMAND_TIMEOUT,
        )
        .await?;
    PullRequest::parse(&answer)
}

/// The commit and branch checked out in `directory`, or `None` if there is no branch.
async fn read_checkout(commands: &dyn CommandRunner, directory: &Path) -> Result<Option<Checkout>> {
    let output = commands
        .run_in(
            directory,
            "git",
            &["rev-parse", "HEAD", "--abbrev-ref", "HEAD"],
            COMMAND_TIMEOUT,
        )
        .await?;
    let mut lines = output.lines().map(str::trim);
    let (commit, branch) = lines
        .next()
        .zip(lines.next())
        .context("git named no commit and branch")?;
    Ok((branch != "HEAD").then(|| Checkout {
        commit: commit.to_string(),
        branch: branch.to_string(),
    }))
}

/// The pull request in the header of its session, with its checks in a menu.
pub(crate) fn render_pull_request(
    pull_request: &PullRequest,
    monitor: &Entity<PullRequestMonitor>,
    composer: &Entity<Editor>,
) -> impl IntoElement + use<> {
    let label = format!("#{} · {}", pull_request.number, pull_request.summary());
    let menu = pull_request.clone();
    let monitor = monitor.downgrade();
    let composer = composer.downgrade();
    div()
        .debug_selector(|| "session-pull-request".into())
        .child(
            PopoverMenu::new("session-pull-request")
                .trigger_with_tooltip(
                    Button::new("session-pull-request-button", label)
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .start_icon(
                            Icon::new(IconName::PullRequest)
                                .size(IconSize::Small)
                                .color(pull_request.color()),
                        ),
                    Tooltip::text(pull_request.title.clone()),
                )
                .menu(move |window, cx| {
                    let pull_request = menu.clone();
                    let monitor = monitor.clone();
                    let composer = composer.clone();
                    Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                        for check in &pull_request.checks {
                            let word = match check.state {
                                CheckState::Failed => "Failed",
                                CheckState::Running => "Running",
                                CheckState::Cancelled => "Cancelled",
                                CheckState::Passed => continue,
                            };
                            let url = check.url.clone();
                            menu = menu.entry(
                                format!("{word}: {}", check.name),
                                None,
                                move |_, cx| {
                                    if let Some(url) = &url {
                                        cx.open_url(url);
                                    }
                                },
                            );
                        }
                        let passed = pull_request.count(CheckState::Passed);
                        if passed > 0 {
                            menu = menu.header(format!("{passed} Passed"));
                        }
                        if !pull_request.checks.is_empty() {
                            menu = menu.separator();
                        }
                        if pull_request.failed_checks().next().is_some() {
                            let request = pull_request.request_to_fix();
                            menu = menu.entry("Ask Agent to Fix", None, move |window, cx| {
                                composer
                                    .update(cx, |composer, cx| {
                                        add_to_message(composer, &request, window, cx)
                                    })
                                    .ok();
                            });
                        }
                        if let Some(url) = pull_request.url.clone() {
                            menu = menu
                                .entry("Open Pull Request", None, move |_, cx| cx.open_url(&url));
                        }
                        menu.entry("Refresh", None, move |_, cx| {
                            monitor.update(cx, |monitor, cx| monitor.refresh(cx)).ok();
                        })
                    }))
                }),
        )
}

/// Puts `text` below what the user already wrote. Sending it is up to them.
fn add_to_message(
    composer: &mut Editor,
    text: &str,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    composer.move_to_end(&editor::actions::MoveToEnd, window, cx);
    let text = if composer.text(cx).trim().is_empty() {
        text.to_string()
    } else {
        format!("\n\n{text}")
    };
    composer.insert(&text, window, cx);
    window.focus(&gpui::Focusable::focus_handle(composer, cx), cx);
}

#[cfg(test)]
mod tests;
