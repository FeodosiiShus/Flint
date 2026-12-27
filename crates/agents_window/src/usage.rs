#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1621 lines")
)]
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use agent_client_protocol_schema::v1 as schema;
use anyhow::{Context as _, Result, anyhow, bail};
use async_trait::async_trait;
use chrono::{DateTime, TimeZone as _, Utc};
use fs::Fs;
use futures::AsyncReadExt as _;
use gpui::{AppContext as _, BackgroundExecutor, Context, SharedString, Task};
use http_client::{AsyncBody, HttpClient, Method, Request};
use serde::Deserialize;
use serde_json::Value;

use crate::harness::Harness;

const REFRESH_INTERVAL: Duration = Duration::from_secs(120);
const MAX_WINDOWS: usize = 4;
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);
/// macOS asks the user before handing out a Keychain item, so the read waits
/// for them to answer.
const KEYCHAIN_TIMEOUT: Duration = Duration::from_secs(180);
const SECURITY_PROGRAM: &str = "/usr/bin/security";

#[derive(Clone, Debug, PartialEq)]
pub struct UsageWindow {
    pub label: SharedString,
    pub used_percent: f32,
    pub resets_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UsageReport {
    pub plan: Option<SharedString>,
    pub windows: Vec<UsageWindow>,
    pub credits: Option<SharedString>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UsageState {
    Loading,
    Ready(UsageReport),
    /// The last numbers read, which the harness could not be asked for again.
    Stale {
        report: UsageReport,
        reason: SharedString,
    },
    Unavailable(SharedString),
}

/// Why usage could not be read. Problems only the user can fix are not
/// retried on the timer, so a denied Keychain prompt does not come back
/// every two minutes.
#[derive(Debug)]
pub enum UsageError {
    NeedsUser(String),
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for UsageError {
    fn from(error: anyhow::Error) -> Self {
        UsageError::Failed(error)
    }
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UsageError::NeedsUser(message) => formatter.write_str(message),
            UsageError::Failed(error) => write!(formatter, "{error:#}"),
        }
    }
}

/// Runs a local program and returns its standard output.
#[async_trait]
pub trait CommandRunner: Send + Sync {
    /// Stops the program once `timeout` passes, because a harness that does
    /// not know a flag may start an interactive session instead of exiting.
    async fn run(&self, program: &str, arguments: &[&str], timeout: Duration) -> Result<String>;
}

pub struct SystemCommandRunner {
    executor: BackgroundExecutor,
}

impl SystemCommandRunner {
    pub fn new(executor: BackgroundExecutor) -> Self {
        Self { executor }
    }
}

#[async_trait]
impl CommandRunner for SystemCommandRunner {
    async fn run(&self, program: &str, arguments: &[&str], timeout: Duration) -> Result<String> {
        let mut command = util::command::new_command(program);
        command
            .args(arguments)
            .stdin(util::command::Stdio::null())
            .kill_on_drop(true);
        let output = smol::future::or(async { Some(command.output().await) }, async {
            self.executor.timer(timeout).await;
            None
        })
        .await
        .with_context(|| format!("{program} did not finish in {timeout:?}"))?
        .with_context(|| format!("running {program}"))?;
        if !output.status.success() {
            bail!(
                "{program} exited with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        String::from_utf8(output.stdout).with_context(|| format!("{program} printed invalid UTF-8"))
    }
}

/// Where each harness keeps its sign-in, read fresh on every poll because the
/// harnesses rotate their tokens themselves.
#[derive(Clone, Debug)]
pub struct UsageEnvironment {
    pub home: PathBuf,
    pub claude_config_dir: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    /// `XDG_DATA_HOME`, where Kiro CLI keeps its sign-in outside macOS.
    pub data_home: Option<PathBuf>,
    pub use_keychain: bool,
}

impl UsageEnvironment {
    pub fn from_process() -> Self {
        let directory = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        Self {
            home: util::paths::home_dir().clone(),
            claude_config_dir: directory("CLAUDE_CONFIG_DIR"),
            codex_home: directory("CODEX_HOME"),
            data_home: directory("XDG_DATA_HOME"),
            use_keychain: cfg!(target_os = "macos"),
        }
    }
}

pub struct UsageSources {
    http_client: Arc<dyn HttpClient>,
    fs: Arc<dyn Fs>,
    commands: Arc<dyn CommandRunner>,
    environment: UsageEnvironment,
    /// Claude Code keeps its token in the Keychain, and every read can ask
    /// the user, so the token is kept until it expires or is refused.
    claude_credentials: parking_lot::Mutex<Option<ClaudeCredentials>>,
}

impl UsageSources {
    pub fn new(
        http_client: Arc<dyn HttpClient>,
        fs: Arc<dyn Fs>,
        commands: Arc<dyn CommandRunner>,
        environment: UsageEnvironment,
    ) -> Self {
        Self {
            http_client,
            fs,
            commands,
            environment,
            claude_credentials: parking_lot::Mutex::new(None),
        }
    }
}

pub struct UsageMonitor {
    states: HashMap<Harness, UsageState>,
    /// Only installed harnesses are polled, so nothing asks for a Keychain
    /// item of a harness the user does not have.
    watched: HashSet<Harness>,
    waiting_for_user: HashSet<Harness>,
    /// Harnesses whose agent does not tell its limits.
    read_from_sign_in: HashSet<Harness>,
    fetches: u64,
    /// The latest fetch each harness has answered.
    answered_fetches: HashMap<Harness, u64>,
    answered_at: HashMap<Harness, DateTime<Utc>>,
    sources: Arc<UsageSources>,
    _refresh: Task<()>,
}

impl UsageMonitor {
    pub fn new(sources: UsageSources, cx: &mut Context<Self>) -> Self {
        let refresh = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REFRESH_INTERVAL).await;
                let Ok(fetch) = this.update(cx, |this, cx| {
                    let harnesses = this
                        .watched
                        .difference(&this.waiting_for_user)
                        .copied()
                        .collect();
                    this.fetch(harnesses, cx)
                }) else {
                    break;
                };
                fetch.await;
            }
        });
        Self {
            states: Harness::ALL
                .into_iter()
                .map(|harness| (harness, UsageState::Loading))
                .collect(),
            watched: HashSet::default(),
            waiting_for_user: HashSet::default(),
            read_from_sign_in: HashSet::default(),
            fetches: 0,
            answered_fetches: HashMap::default(),
            answered_at: HashMap::default(),
            sources: Arc::new(sources),
            _refresh: refresh,
        }
    }

    pub fn state(&self, harness: Harness) -> &UsageState {
        self.states.get(&harness).unwrap_or(&UsageState::Loading)
    }

    pub fn answered_at(&self, harness: Harness) -> Option<DateTime<Utc>> {
        self.answered_at.get(&harness).copied()
    }

    /// Polls exactly these harnesses from now on, fetching the new ones now.
    pub fn watch_harnesses(&mut self, harnesses: Vec<Harness>, cx: &mut Context<Self>) {
        let added = harnesses
            .iter()
            .filter(|harness| !self.watched.contains(harness))
            .copied()
            .collect::<Vec<_>>();
        self.watched = harnesses.into_iter().collect();
        if !added.is_empty() {
            self.fetch(added, cx).detach();
        }
    }

    /// Reads a harness's numbers with its own sign-in from now on, because its
    /// agent does not tell them. Until then the sign-in of Claude Code and
    /// Codex is left alone: on macOS the read can ask for the Keychain.
    pub fn read_from_sign_in(&mut self, harness: Harness, cx: &mut Context<Self>) {
        if self.read_from_sign_in.insert(harness) && self.watched.contains(&harness) {
            self.fetch(vec![harness], cx).detach();
        }
    }

    fn may_read_sign_in(&self, harness: Harness) -> bool {
        match harness {
            Harness::ClaudeCode | Harness::Codex => self.read_from_sign_in.contains(&harness),
            Harness::KiroCli | Harness::Omp => true,
        }
    }

    /// Asks again for one harness, as after one of its sessions ends and may
    /// have refreshed its sign-in.
    pub fn retry(&mut self, harness: Harness, cx: &mut Context<Self>) {
        if self.watched.contains(&harness) {
            self.waiting_for_user.remove(&harness);
            self.fetch(vec![harness], cx).detach();
        }
    }

    fn fetch(&mut self, harnesses: Vec<Harness>, cx: &mut Context<Self>) -> Task<()> {
        let now = Utc::now();
        self.fetches += 1;
        let fetch = self.fetches;
        let answers = harnesses
            .into_iter()
            .filter(|harness| self.may_read_sign_in(*harness))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|harness| {
                let sources = self.sources.clone();
                let usage =
                    cx.background_spawn(async move { fetch_usage(harness, &sources, now).await });
                // On its own, so that a slow harness does not hold up the
                // others' numbers.
                cx.spawn(async move |this, cx| {
                    let result = usage.await;
                    this.update(cx, |this, cx| {
                        this.take_answer(harness, fetch, result);
                        cx.notify();
                    })
                    .ok();
                })
            })
            .collect::<Vec<_>>();
        cx.spawn(async move |_, _| {
            futures::future::join_all(answers).await;
        })
    }

    fn take_answer(
        &mut self,
        harness: Harness,
        fetch: u64,
        result: std::result::Result<UsageReport, UsageError>,
    ) {
        let answered = self.answered_fetches.entry(harness).or_default();
        if fetch < *answered {
            // A retry was answered before the slower poll it overtook.
            return;
        }
        *answered = fetch;
        let state = match result {
            Ok(report) => {
                self.answered_at.insert(harness, Utc::now());
                UsageState::Ready(report)
            }
            Err(error) => {
                if matches!(error, UsageError::NeedsUser(_)) {
                    self.waiting_for_user.insert(harness);
                }
                let reason = error.to_string().into();
                match self.states.remove(&harness) {
                    Some(UsageState::Ready(report) | UsageState::Stale { report, .. }) => {
                        UsageState::Stale { report, reason }
                    }
                    Some(UsageState::Loading | UsageState::Unavailable(_)) | None => {
                        UsageState::Unavailable(reason)
                    }
                }
            }
        };
        self.states.insert(harness, state);
    }
}

pub async fn fetch_usage(
    harness: Harness,
    sources: &UsageSources,
    now: DateTime<Utc>,
) -> std::result::Result<UsageReport, UsageError> {
    match harness {
        Harness::ClaudeCode => {
            let cached = sources.claude_credentials.lock().clone();
            let credentials = match cached.filter(|credentials| !credentials.is_expired(now)) {
                Some(credentials) => credentials,
                None => {
                    let credentials = claude_credentials(sources).await?;
                    if credentials.is_expired(now) {
                        return Err(anyhow!(
                            "Claude Code's sign-in expired. Usage comes back once Claude Code renews it."
                        )
                        .into());
                    }
                    *sources.claude_credentials.lock() = Some(credentials.clone());
                    credentials
                }
            };
            let request = Request::builder()
                .method(Method::GET)
                .uri(CLAUDE_USAGE_URL)
                .header(
                    "Authorization",
                    format!("Bearer {}", credentials.access_token),
                )
                .header("anthropic-beta", "oauth-2025-04-20")
                .header("Accept", "application/json")
                .header("User-Agent", "claude-code/2.1.0")
                .body(AsyncBody::empty())
                .context("building the Claude usage request")?;
            let body = match send(sources.http_client.as_ref(), request).await {
                Ok(body) => body,
                Err(error) => {
                    if matches!(error, UsageError::NeedsUser(_)) {
                        sources.claude_credentials.lock().take();
                    }
                    return Err(error);
                }
            };
            let mut report = parse_claude_usage(&body)?;
            report.plan = credentials.plan;
            Ok(report)
        }
        Harness::Codex => {
            let credentials = codex_credentials(sources).await?;
            let mut request = Request::builder()
                .method(Method::GET)
                .uri(CODEX_USAGE_URL)
                .header(
                    "Authorization",
                    format!("Bearer {}", credentials.access_token),
                )
                .header("Accept", "application/json")
                .header("User-Agent", "codex-cli");
            if let Some(account_id) = &credentials.account_id {
                request = request.header("chatgpt-account-id", account_id.as_str());
            }
            let request = request
                .body(AsyncBody::empty())
                .context("building the Codex usage request")?;
            let body = send(sources.http_client.as_ref(), request).await?;
            Ok(parse_codex_usage(&body)?)
        }
        Harness::KiroCli => {
            let credentials = kiro_credentials(sources, now).await?;
            let body = match &credentials.profile_arn {
                Some(profile_arn) => serde_json::json!({ "profileArn": profile_arn }),
                None => serde_json::json!({}),
            };
            let request = Request::builder()
                .method(Method::POST)
                .uri(kiro_endpoint(&credentials.region))
                .header("Content-Type", "application/x-amz-json-1.0")
                .header("X-Amz-Target", "AmazonCodeWhispererService.GetUsageLimits")
                .header(
                    "Authorization",
                    format!("Bearer {}", credentials.access_token),
                )
                .body(AsyncBody::from(body.to_string()))
                .context("building the Kiro usage request")?;
            let body = send(sources.http_client.as_ref(), request).await?;
            Ok(parse_kiro_usage(&body)?)
        }
        Harness::Omp => {
            let output = sources
                .commands
                .run("omp", &["usage", "--json"], COMMAND_TIMEOUT)
                .await?;
            Ok(parse_omp_usage(&output)?)
        }
    }
}

const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const CODEX_USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";

async fn send(
    http_client: &dyn HttpClient,
    request: Request<AsyncBody>,
) -> Result<String, UsageError> {
    let mut response = http_client.send(request).await?;
    let mut body = String::new();
    response
        .body_mut()
        .read_to_string(&mut body)
        .await
        .context("reading the usage response")?;
    let status = response.status();
    if status == http_client::StatusCode::UNAUTHORIZED
        || status == http_client::StatusCode::FORBIDDEN
    {
        return Err(UsageError::NeedsUser(format!(
            "The usage service refused the saved sign-in ({status}). Sign in to the harness again."
        )));
    }
    if !status.is_success() {
        return Err(UsageError::Failed(anyhow!(
            "usage request failed with {status}"
        )));
    }
    Ok(body)
}

#[derive(Clone, Debug, PartialEq)]
struct ClaudeCredentials {
    access_token: String,
    expires_at: Option<DateTime<Utc>>,
    plan: Option<SharedString>,
}

impl ClaudeCredentials {
    fn is_expired(&self, now: DateTime<Utc>) -> bool {
        self.expires_at.is_some_and(|expires_at| expires_at <= now)
    }
}

async fn claude_credentials(sources: &UsageSources) -> Result<ClaudeCredentials, UsageError> {
    let environment = &sources.environment;
    let config_dir = environment
        .claude_config_dir
        .clone()
        .unwrap_or_else(|| environment.home.join(".claude"));
    let file = config_dir.join(".credentials.json");
    let from_file = sources.fs.load(&file).await.ok();
    let text = match from_file {
        Some(text) => text,
        None if environment.use_keychain => {
            let service = claude_keychain_service(environment.claude_config_dir.as_deref());
            sources
                .commands
                .run(
                    SECURITY_PROGRAM,
                    &["find-generic-password", "-s", &service, "-w"],
                    KEYCHAIN_TIMEOUT,
                )
                .await
                .map_err(|_| {
                    UsageError::NeedsUser(
                        "Allow Flint to read Claude Code's Keychain item, then refresh.".into(),
                    )
                })?
        }
        None => {
            return Err(UsageError::NeedsUser(
                "Claude Code is not signed in with a subscription.".into(),
            ));
        }
    };
    parse_claude_credentials(&text)
}

fn claude_keychain_service(config_dir: Option<&Path>) -> String {
    const SERVICE: &str = "Claude Code-credentials";
    match config_dir {
        Some(config_dir) => {
            use sha2::Digest as _;
            let digest = sha2::Sha256::digest(config_dir.to_string_lossy().as_bytes());
            let hex = digest
                .iter()
                .take(4)
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            format!("{SERVICE}-{hex}")
        }
        None => SERVICE.to_string(),
    }
}

fn parse_claude_credentials(text: &str) -> Result<ClaudeCredentials, UsageError> {
    #[derive(Deserialize)]
    struct File {
        #[serde(rename = "claudeAiOauth")]
        oauth: Option<OAuth>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OAuth {
        access_token: String,
        expires_at: Option<i64>,
        #[serde(default)]
        scopes: Vec<String>,
        subscription_type: Option<String>,
        rate_limit_tier: Option<String>,
    }

    let file: File =
        serde_json::from_str(text.trim()).context("parsing Claude Code's credentials")?;
    let oauth = file.oauth.ok_or_else(|| {
        UsageError::NeedsUser("Claude Code is not signed in with a subscription.".into())
    })?;
    if !oauth.scopes.is_empty() && !oauth.scopes.iter().any(|scope| scope == "user:profile") {
        return Err(UsageError::NeedsUser(
            "Claude Code's token cannot read usage. Sign in with /login.".into(),
        ));
    }
    let plan = oauth
        .subscription_type
        .filter(|plan| !plan.is_empty())
        .map(|plan| capitalize(&plan))
        .or_else(|| {
            oauth.rate_limit_tier.and_then(|tier| {
                if tier.contains("max_20x") {
                    Some("Max 20x".to_string())
                } else if tier.contains("max_5x") {
                    Some("Max 5x".to_string())
                } else {
                    None
                }
            })
        })
        .map(SharedString::from);
    Ok(ClaudeCredentials {
        access_token: oauth.access_token,
        expires_at: oauth
            .expires_at
            .and_then(|milliseconds| Utc.timestamp_millis_opt(milliseconds).single()),
        plan,
    })
}

fn parse_claude_usage(body: &str) -> Result<UsageReport> {
    let usage: Value = serde_json::from_str(body).context("parsing Claude usage")?;
    let mut windows = Vec::new();
    for (key, label) in [
        ("five_hour", "5h"),
        ("seven_day", "Weekly"),
        ("seven_day_opus", "Weekly Opus"),
        ("seven_day_sonnet", "Weekly Sonnet"),
    ] {
        let Some(window) = usage.get(key).filter(|window| window.is_object()) else {
            continue;
        };
        let Some(utilization) = window.get("utilization").and_then(Value::as_f64) else {
            continue;
        };
        windows.push(UsageWindow {
            label: label.into(),
            used_percent: utilization as f32,
            resets_at: window
                .get("resets_at")
                .and_then(Value::as_str)
                .and_then(parse_timestamp),
        });
    }
    for limit in usage
        .get("limits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if limit.get("kind").and_then(Value::as_str) != Some("weekly_scoped") {
            continue;
        }
        let Some(percent) = limit.get("percent").and_then(Value::as_f64) else {
            continue;
        };
        let model = limit
            .pointer("/scope/model/display_name")
            .and_then(Value::as_str)
            .unwrap_or("model");
        windows.push(UsageWindow {
            label: format!("Weekly {model}").into(),
            used_percent: percent as f32,
            resets_at: limit
                .get("resets_at")
                .and_then(Value::as_str)
                .and_then(parse_timestamp),
        });
    }
    let credits = claude_extra_usage(&usage);
    Ok(UsageReport {
        plan: None,
        windows: keep_most_used(windows),
        credits,
    })
}

fn claude_extra_usage(usage: &Value) -> Option<SharedString> {
    let money = |value: &Value| -> Option<(f64, String)> {
        let amount = value.get("amount_minor")?.as_f64()?;
        let exponent = value.get("exponent").and_then(Value::as_i64).unwrap_or(2);
        let currency = value
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("USD")
            .to_string();
        Some((amount / 10f64.powi(exponent as i32), currency))
    };
    if let Some(spend) = usage.get("spend").filter(|spend| {
        spend
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }) {
        let (used, currency) = money(spend.get("used")?)?;
        return Some(
            match spend.get("limit").and_then(money) {
                Some((limit, _)) => format!("Extra usage {used:.2} of {limit:.2} {currency}"),
                None => format!("Extra usage {used:.2} {currency}"),
            }
            .into(),
        );
    }
    let extra = usage.get("extra_usage").filter(|extra| {
        extra
            .get("is_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    })?;
    let scale = 10f64.powi(
        extra
            .get("decimal_places")
            .and_then(Value::as_i64)
            .unwrap_or(2) as i32,
    );
    let used = extra.get("used_credits").and_then(Value::as_f64)? / scale;
    let currency = extra
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("USD");
    Some(
        match extra.get("monthly_limit").and_then(Value::as_f64) {
            Some(limit) => format!("Extra usage {used:.2} of {:.2} {currency}", limit / scale),
            None => format!("Extra usage {used:.2} {currency}"),
        }
        .into(),
    )
}

#[derive(Debug, PartialEq)]
struct CodexCredentials {
    access_token: String,
    account_id: Option<String>,
}

async fn codex_credentials(sources: &UsageSources) -> Result<CodexCredentials, UsageError> {
    let environment = &sources.environment;
    let codex_home = environment
        .codex_home
        .clone()
        .unwrap_or_else(|| environment.home.join(".codex"));
    let text = sources
        .fs
        .load(&codex_home.join("auth.json"))
        .await
        .map_err(|_| UsageError::NeedsUser("Codex is not signed in. Run codex login.".into()))?;
    parse_codex_credentials(&text)
}

fn parse_codex_credentials(text: &str) -> Result<CodexCredentials, UsageError> {
    #[derive(Deserialize)]
    struct File {
        tokens: Option<Tokens>,
    }
    #[derive(Deserialize)]
    struct Tokens {
        access_token: String,
        account_id: Option<String>,
        id_token: Option<String>,
    }

    let file: File = serde_json::from_str(text).context("parsing Codex's auth.json")?;
    let tokens = file.tokens.ok_or_else(|| {
        UsageError::NeedsUser("Codex uses an API key, which has no subscription limits.".into())
    })?;
    let account_id = tokens.account_id.or_else(|| {
        let claims = jwt_claims(tokens.id_token.as_deref()?)?;
        claims
            .pointer("/https:~1~1api.openai.com~1auth/chatgpt_account_id")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    });
    Ok(CodexCredentials {
        access_token: tokens.access_token,
        account_id,
    })
}

fn jwt_claims(token: &str) -> Option<Value> {
    use base64::Engine as _;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn parse_codex_usage(body: &str) -> Result<UsageReport> {
    let usage: Value = serde_json::from_str(body).context("parsing Codex usage")?;
    let mut windows = Vec::new();
    let mut push_limits = |rate_limit: &Value, prefix: Option<&str>| {
        for key in ["primary_window", "secondary_window"] {
            let Some(window) = rate_limit.get(key).filter(|window| window.is_object()) else {
                continue;
            };
            let Some(used_percent) = window.get("used_percent").and_then(Value::as_f64) else {
                continue;
            };
            let duration = window.get("limit_window_seconds").and_then(Value::as_i64);
            let label = window_label(duration);
            windows.push(UsageWindow {
                label: match prefix {
                    Some(prefix) => format!("{prefix} {label}").into(),
                    None => label.into(),
                },
                used_percent: used_percent as f32,
                resets_at: window
                    .get("reset_at")
                    .and_then(Value::as_i64)
                    .and_then(|seconds| Utc.timestamp_opt(seconds, 0).single()),
            });
        }
    };
    if let Some(rate_limit) = usage.get("rate_limit") {
        push_limits(rate_limit, None);
    }
    for additional in usage
        .get("additional_rate_limits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(rate_limit) = additional.get("rate_limit") {
            let name = additional
                .get("limit_name")
                .and_then(Value::as_str)
                .unwrap_or("Other");
            push_limits(rate_limit, Some(name));
        }
    }
    let credits = usage.get("credits").and_then(|credits| {
        if credits.get("unlimited").and_then(Value::as_bool) == Some(true) {
            return Some(SharedString::from("Unlimited credits"));
        }
        if credits.get("has_credits").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        let balance = credits.get("balance")?;
        let balance = balance
            .as_f64()
            .or_else(|| balance.as_str()?.parse::<f64>().ok())?;
        Some(format!("{balance:.0} credits left").into())
    });
    Ok(UsageReport {
        plan: usage
            .get("plan_type")
            .and_then(Value::as_str)
            .map(|plan| capitalize(plan).into()),
        windows: keep_most_used(windows),
        credits,
    })
}

/// The limits an agent reports through ACP's `quota/status`.
pub fn agent_usage(pools: &[schema::QuotaPool]) -> UsageReport {
    let meters = || {
        pools
            .iter()
            .flat_map(|pool| pool.meters.iter().map(move |meter| (pool, meter)))
    };
    let is_extra_usage = |pool: &schema::QuotaPool| pool.pool_id.0.as_ref() == "extra_usage";
    let windows = meters()
        .filter(|(pool, _)| !is_extra_usage(pool))
        .filter_map(|(pool, meter)| {
            let used_percent = meter.used_percent.or_else(|| {
                let limit = meter.limit.filter(|limit| *limit > 0.)?;
                Some(meter.used? / limit * 100.)
            })?;
            Some(UsageWindow {
                label: meter_label(pool, meter).into(),
                used_percent: used_percent as f32,
                resets_at: meter.resets_at.as_deref().and_then(parse_timestamp),
            })
        })
        .collect();
    let credits = meters().find_map(|(pool, meter)| {
        if is_extra_usage(pool) {
            let (used, currency) = (meter.used?, meter.unit.as_deref()?);
            return Some(match meter.limit {
                Some(limit) => format!("Extra usage {used:.2} of {limit:.2} {currency}").into(),
                None => format!("Extra usage {used:.2} {currency}").into(),
            });
        }
        let remaining = meter.remaining.filter(|remaining| *remaining > 0.)?;
        (meter.unit.as_deref() == Some("credits"))
            .then(|| format!("{remaining:.0} credits left").into())
    });
    UsageReport {
        plan: None,
        windows: keep_most_used(windows),
        credits,
    }
}

/// The plan in the identity that the adapters of Claude Code and Codex push
/// with `_auth/status_update`. The rest of it, such as the email address, is
/// not kept.
pub fn plan_of_identity(params: &Value) -> Option<SharedString> {
    let identity = params.get("authStatus")?;
    if identity.get("kind").and_then(Value::as_str) != Some("account") {
        return None;
    }
    let plan = identity.pointer("/account/plan")?.as_str()?.trim();
    // Claude Code says "max", "Claude Ultra", or only "Claude subscription".
    let name = plan
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("claude "))
        .map_or(plan, |prefix| plan[prefix.len()..].trim_start());
    let says_nothing = ["", "unknown", "subscription"]
        .iter()
        .any(|word| name.eq_ignore_ascii_case(word));
    (!says_nothing).then(|| capitalize(name).into())
}

/// Names a meter by its window, like the numbers read with a sign-in, and by
/// its pool unless that is the subscription itself.
fn meter_label(pool: &schema::QuotaPool, meter: &schema::QuotaMeter) -> String {
    let window = match meter.window.as_deref() {
        Some("P1M") => "Monthly".to_string(),
        Some(window) => window_label(duration_seconds(window)),
        None => meter.label.clone().unwrap_or_else(|| window_label(None)),
    };
    let pool_name = pool
        .label
        .as_deref()
        .filter(|_| !matches!(pool.pool_id.0.as_ref(), "plan" | "codex"));
    match pool_name {
        // Claude Code's own limit of one model, such as `Opus weekly`.
        Some(name) if window == "Weekly" => match name.strip_suffix(" weekly") {
            Some(model) => format!("Weekly {model}"),
            None => format!("{name} {window}"),
        },
        Some(name) => format!("{name} {window}"),
        None => window,
    }
}

/// The length of an ISO 8601 duration of one unit, such as `PT5H` or `P7D`.
fn duration_seconds(duration: &str) -> Option<i64> {
    let duration = duration.strip_prefix('P')?;
    let (amount, seconds) = match duration.strip_prefix('T') {
        Some(time) => match time.strip_suffix('H') {
            Some(hours) => (hours, 3_600),
            None => (time.strip_suffix('M')?, 60),
        },
        None => match duration.strip_suffix('W') {
            Some(weeks) => (weeks, 604_800),
            None => (duration.strip_suffix('D')?, 86_400),
        },
    };
    amount.parse::<i64>().ok()?.checked_mul(seconds)
}

/// Says from when old numbers are, on the clock of `now`.
pub fn stale_text<Zone: chrono::TimeZone>(
    told_at: Option<DateTime<Utc>>,
    now: DateTime<Zone>,
) -> String
where
    Zone::Offset: std::fmt::Display,
{
    match told_at.map(|told_at| told_at.with_timezone(&now.timezone())) {
        Some(told_at) if told_at.date_naive() == now.date_naive() => {
            format!("Not up to date, from {}", told_at.format("%H:%M"))
        }
        Some(told_at) => format!("Not up to date, from {}", told_at.format("%b %-d, %H:%M")),
        None => "Not up to date".to_string(),
    }
}

/// Says that a limit is used up and when it resets, on the clock of `now`.
/// Only without a reset time are the agent's own words needed to know more.
pub fn limit_reached_text<Zone: chrono::TimeZone>(
    agent: &str,
    message: &str,
    exceeded: &schema::QuotaExceededErrorData,
    pools: &[schema::QuotaPool],
    now: DateTime<Zone>,
) -> String
where
    Zone::Offset: std::fmt::Display,
{
    let limit = pools
        .iter()
        .find(|pool| Some(&pool.pool_id) == exceeded.pool_id.as_ref())
        .and_then(|pool| {
            let meter = pool
                .meters
                .iter()
                .find(|meter| Some(&meter.meter_id) == exceeded.meter_id.as_ref())?;
            Some(format!(" ({})", meter_label(pool, meter)))
        })
        .unwrap_or_default();
    let text = format!("{agent} reached its usage limit{limit}.");
    let resets_at = exceeded
        .resets_at
        .as_deref()
        .and_then(parse_timestamp)
        .map(|resets_at| resets_at.with_timezone(&now.timezone()));
    match resets_at {
        Some(resets_at) if resets_at.date_naive() == now.date_naive() => {
            format!("{text} It resets at {}.", resets_at.format("%H:%M"))
        }
        Some(resets_at) => format!(
            "{text} It resets on {}.",
            resets_at.format("%a, %b %-d at %H:%M")
        ),
        None => format!("{text} {message}").trim_end().to_string(),
    }
}

fn window_label(duration_seconds: Option<i64>) -> String {
    match duration_seconds {
        Some(18_000) => "5h".into(),
        Some(604_800) => "Weekly".into(),
        Some(seconds) if seconds >= 86_400 && seconds % 86_400 == 0 => {
            format!("{}d", seconds / 86_400)
        }
        Some(seconds) if seconds >= 3_600 => format!("{}h", seconds / 3_600),
        Some(seconds) => format!("{}m", (seconds / 60).max(1)),
        None => "Limit".into(),
    }
}

#[derive(Debug, PartialEq)]
struct KiroCredentials {
    access_token: String,
    region: String,
    profile_arn: Option<String>,
}

fn kiro_database(environment: &UsageEnvironment) -> PathBuf {
    if cfg!(target_os = "macos") {
        environment
            .home
            .join("Library/Application Support/kiro-cli/data.sqlite3")
    } else {
        environment
            .data_home
            .clone()
            .unwrap_or_else(|| environment.home.join(".local/share"))
            .join("kiro-cli/data.sqlite3")
    }
}

async fn kiro_credentials(
    sources: &UsageSources,
    now: DateTime<Utc>,
) -> Result<KiroCredentials, UsageError> {
    let database = kiro_database(&sources.environment);
    if sources
        .fs
        .metadata(&database)
        .await
        .ok()
        .flatten()
        .is_none()
    {
        return Err(UsageError::NeedsUser(
            "Kiro CLI is not signed in. Run kiro-cli login.".into(),
        ));
    }
    let database = database.to_string_lossy().to_string();
    let rows = sources
        .commands
        .run(
            "sqlite3",
            &[
                "-readonly",
                "-json",
                &database,
                "SELECT key, value FROM auth_kv WHERE key IN ('kirocli:odic:token', 'kirocli:social:token') \
                 UNION ALL SELECT key, value FROM state WHERE key = 'api.codewhisperer.profile';",
            ],
            COMMAND_TIMEOUT,
        )
        .await?;
    parse_kiro_credentials(&rows, now)
}

fn parse_kiro_credentials(rows: &str, now: DateTime<Utc>) -> Result<KiroCredentials, UsageError> {
    #[derive(Deserialize)]
    struct Row {
        key: String,
        value: String,
    }
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
        expires_at: Option<String>,
        region: Option<String>,
    }

    let rows: Vec<Row> = if rows.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(rows).context("parsing Kiro CLI's sign-in")?
    };
    let token_row = ["kirocli:odic:token", "kirocli:social:token"]
        .iter()
        .find_map(|key| rows.iter().find(|row| row.key == *key))
        .ok_or_else(|| {
            UsageError::NeedsUser("Kiro CLI is not signed in. Run kiro-cli login.".into())
        })?;
    let token: Token =
        serde_json::from_str(&token_row.value).context("parsing Kiro CLI's token")?;
    if token
        .expires_at
        .as_deref()
        .and_then(parse_timestamp)
        .is_some_and(|expires_at| expires_at <= now)
    {
        return Err(UsageError::NeedsUser(
            "Kiro CLI's sign-in expired. Run kiro-cli once to refresh it.".into(),
        ));
    }
    let profile_arn = rows
        .iter()
        .find(|row| row.key == "api.codewhisperer.profile")
        .and_then(|row| serde_json::from_str::<Value>(&row.value).ok())
        .and_then(|profile| profile.get("arn")?.as_str().map(ToOwned::to_owned));
    let region = profile_arn
        .as_deref()
        .and_then(|arn| arn.split(':').nth(3))
        .filter(|region| !region.is_empty())
        .map(ToOwned::to_owned)
        .or(token.region)
        .unwrap_or_else(|| "us-east-1".to_string());
    Ok(KiroCredentials {
        access_token: token.access_token,
        region,
        profile_arn,
    })
}

fn kiro_endpoint(region: &str) -> String {
    if region == "us-east-1" {
        "https://codewhisperer.us-east-1.amazonaws.com/".to_string()
    } else {
        format!("https://q.{region}.amazonaws.com/")
    }
}

fn parse_kiro_usage(body: &str) -> Result<UsageReport> {
    let usage: Value = serde_json::from_str(body).context("parsing Kiro usage")?;
    let breakdowns = usage
        .get("usageBreakdownList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let breakdown = breakdowns
        .iter()
        .find(|entry| entry.get("resourceType").and_then(Value::as_str) == Some("CREDIT"))
        .or_else(|| breakdowns.first());
    let number = |entry: &Value, key: &str| {
        entry
            .get(format!("{key}WithPrecision"))
            .and_then(Value::as_f64)
            .or_else(|| entry.get(key).and_then(Value::as_f64))
    };
    let mut windows = Vec::new();
    let mut credits = None;
    if let Some(entry) = breakdown {
        let overages = number(entry, "currentOverages").unwrap_or(0.);
        let used = (number(entry, "currentUsage").unwrap_or(0.) - overages).max(0.);
        if let Some(limit) = number(entry, "usageLimit").filter(|limit| *limit > 0.) {
            let resets_at = entry
                .get("nextDateReset")
                .or_else(|| usage.get("nextDateReset"))
                .and_then(Value::as_f64)
                .and_then(|seconds| Utc.timestamp_opt(seconds as i64, 0).single());
            windows.push(UsageWindow {
                label: "Monthly".into(),
                used_percent: (used / limit * 100.) as f32,
                resets_at,
            });
            let unit = entry
                .get("displayNamePlural")
                .and_then(Value::as_str)
                .unwrap_or("credits")
                .to_lowercase();
            credits = Some(
                if overages > 0. {
                    format!("{used:.1} of {limit:.0} {unit}, {overages:.1} over")
                } else {
                    format!("{used:.1} of {limit:.0} {unit}")
                }
                .into(),
            );
        }
    }
    Ok(UsageReport {
        plan: usage
            .pointer("/subscriptionInfo/subscriptionTitle")
            .and_then(Value::as_str)
            .map(|title| SharedString::from(title.to_string())),
        windows,
        credits,
    })
}

fn parse_omp_usage(output: &str) -> Result<UsageReport> {
    let usage: Value = serde_json::from_str(output).context("parsing omp usage")?;
    let mut windows = Vec::new();
    let mut credits = None;
    for report in usage
        .get("reports")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let provider = report
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("provider");
        for limit in report
            .get("limits")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(amount) = limit.get("amount") else {
                continue;
            };
            let used_fraction = amount
                .get("usedFraction")
                .and_then(Value::as_f64)
                .or_else(|| {
                    let used = amount.get("used")?.as_f64()?;
                    let limit = amount.get("limit")?.as_f64()?;
                    (limit > 0.).then(|| used / limit)
                });
            if amount.get("unit").and_then(Value::as_str) == Some("credits")
                && let Some(remaining) = amount.get("remaining").and_then(Value::as_f64)
            {
                credits = Some(SharedString::from(format!(
                    "{remaining:.0} {provider} credits left"
                )));
            }
            let Some(used_fraction) = used_fraction else {
                continue;
            };
            let window_label = limit
                .pointer("/window/label")
                .and_then(Value::as_str)
                .or_else(|| limit.get("label").and_then(Value::as_str))
                .unwrap_or("limit");
            windows.push(UsageWindow {
                label: format!("{provider} {window_label}").into(),
                used_percent: (used_fraction * 100.) as f32,
                resets_at: limit
                    .pointer("/window/resetsAt")
                    .and_then(Value::as_i64)
                    .and_then(|milliseconds| Utc.timestamp_millis_opt(milliseconds).single()),
            });
        }
    }
    Ok(UsageReport {
        plan: None,
        windows: keep_most_used(windows),
        credits,
    })
}

/// Providers whose subscription is one monthly bucket; others only report a
/// monthly side counter, which omp leaves out too.
const MONTHLY_SUBSCRIPTION_PROVIDERS: &[&str] = &[
    "alibaba-token-plan",
    "cursor",
    "google-ai-ultra",
    "opencode-go",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowClass {
    FiveHour,
    Daily,
    SevenDay,
    Monthly,
}

impl WindowClass {
    fn label(self) -> &'static str {
        match self {
            WindowClass::FiveHour => "5h",
            WindowClass::Daily => "1d",
            WindowClass::SevenDay => "7d",
            WindowClass::Monthly => "mo",
        }
    }
}

struct QuotaCandidate {
    limit_id: Option<String>,
    class: WindowClass,
    fraction: f64,
    resets_at: Option<DateTime<Utc>>,
}

struct ScopeGroup {
    key: String,
    priority: u8,
    tier: Option<String>,
    candidates: Vec<QuotaCandidate>,
}

fn normalized(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_lowercase)
}

fn window_class(
    window_id: Option<&str>,
    duration_ms: Option<f64>,
    monthly_provider: bool,
) -> Option<WindowClass> {
    match window_id {
        Some("5h") => return Some(WindowClass::FiveHour),
        Some("7d") => return Some(WindowClass::SevenDay),
        Some("daily" | "24h" | "1d") => return Some(WindowClass::Daily),
        _ => {}
    }
    const HOUR_MS: f64 = 3_600_000.;
    if let Some(duration_ms) = duration_ms {
        let near = |target: f64| (duration_ms - target).abs() <= 60_000.;
        if near(5. * HOUR_MS) {
            return Some(WindowClass::FiveHour);
        }
        if near(24. * HOUR_MS) {
            return Some(WindowClass::Daily);
        }
        if near(7. * 24. * HOUR_MS) {
            return Some(WindowClass::SevenDay);
        }
    }
    (monthly_provider && matches!(window_id, Some("monthly" | "30d")))
        .then_some(WindowClass::Monthly)
}

/// Cursor reports several monthly rails; its dashboard's own come first.
fn cursor_monthly_priority(limit_id: Option<&str>) -> u8 {
    match limit_id {
        Some("cursor:usd:individual-auto") => 0,
        Some("cursor:usd:individual-plan" | "cursor:usd:individual-overall") => 1,
        Some(id) if id.starts_with("cursor:usd:individual-") => 2,
        _ => 3,
    }
}

/// The subscription windows omp shows for the model in use, picked out of
/// its usage reports the way its own status line picks them: only the
/// model's provider, limits scoped to another model left out, and exact-model
/// scopes before provider-wide ones, untiered before tiered.
pub fn omp_quota(
    reports: &Value,
    provider: &str,
    model_id: &str,
    now: DateTime<Utc>,
) -> Option<UsageReport> {
    let monthly_provider = MONTHLY_SUBSCRIPTION_PROVIDERS.contains(&provider);
    let active_model = model_id.trim().to_lowercase();
    let mut groups: Vec<ScopeGroup> = Vec::new();
    let mut reset_reports = Vec::new();
    for report in reports.as_array()? {
        if report.get("provider").and_then(Value::as_str) != Some(provider) {
            continue;
        }
        if report.get("resetCredits").is_some_and(Value::is_object) {
            reset_reports.push(report);
        }
        let plan = report
            .pointer("/metadata/subscriptionPlan")
            .or_else(|| report.pointer("/metadata/planType"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|plan| !plan.is_empty());
        for limit in report
            .get("limits")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let (Some(scope), Some(fraction)) = (
                limit.get("scope"),
                limit
                    .pointer("/amount/usedFraction")
                    .and_then(Value::as_f64),
            ) else {
                continue;
            };
            let duration_ms = limit.pointer("/window/durationMs").and_then(Value::as_f64);
            let Some(class) = window_class(
                scope.get("windowId").and_then(Value::as_str),
                duration_ms,
                monthly_provider,
            ) else {
                continue;
            };
            let limit_model = normalized(scope.get("modelId"));
            if limit_model
                .as_ref()
                .is_some_and(|limit_model| *limit_model != active_model)
            {
                continue;
            }
            let tier = scope
                .get("tier")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|tier| !tier.is_empty())
                .or(plan)
                .map(str::to_string);
            let normalized_tier = tier.as_deref().map(str::to_lowercase);
            let key = format!(
                "{}\0{}",
                limit_model.as_deref().unwrap_or_default(),
                normalized_tier.as_deref().unwrap_or_default()
            );
            let priority = match (limit_model.is_some(), normalized_tier.is_some()) {
                (true, false) => 0,
                (true, true) => 1,
                (false, false) => 2,
                (false, true) => 3,
            };
            let candidate = QuotaCandidate {
                limit_id: limit.get("id").and_then(Value::as_str).map(str::to_string),
                class,
                fraction,
                resets_at: limit
                    .pointer("/window/resetsAt")
                    .and_then(Value::as_f64)
                    .and_then(|milliseconds| {
                        Utc.timestamp_millis_opt(milliseconds as i64).single()
                    }),
            };
            match groups.iter_mut().find(|group| group.key == key) {
                Some(group) => group.candidates.push(candidate),
                None => groups.push(ScopeGroup {
                    key,
                    priority,
                    tier,
                    candidates: vec![candidate],
                }),
            }
        }
    }

    let selected = groups
        .iter()
        .fold(None::<&ScopeGroup>, |selected, group| match selected {
            Some(selected) if selected.priority <= group.priority => Some(selected),
            _ => Some(group),
        });
    let mut windows: Vec<(WindowClass, UsageWindow)> = Vec::new();
    let mut monthly_priority = u8::MAX;
    for candidate in selected
        .map(|group| group.candidates.as_slice())
        .unwrap_or_default()
    {
        let window = UsageWindow {
            label: candidate.class.label().into(),
            used_percent: (candidate.fraction * 100.) as f32,
            resets_at: candidate.resets_at,
        };
        if candidate.class == WindowClass::Monthly {
            let priority = cursor_monthly_priority(candidate.limit_id.as_deref());
            if priority < monthly_priority {
                windows.retain(|(class, _)| *class != WindowClass::Monthly);
                windows.push((WindowClass::Monthly, window));
                monthly_priority = priority;
            }
        } else if !windows.iter().any(|(class, _)| *class == candidate.class) {
            windows.push((candidate.class, window));
        }
    }
    windows.sort_by_key(|(class, _)| *class as u8);
    let credits = match reset_reports.as_slice() {
        [report] => report
            .get("resetCredits")
            .and_then(|credits| reset_credits_text(credits, now)),
        _ => None,
    };
    if windows.is_empty() && credits.is_none() {
        return None;
    }
    Some(UsageReport {
        plan: selected
            .and_then(|group| group.tier.clone())
            .map(SharedString::from),
        windows: windows.into_iter().map(|(_, window)| window).collect(),
        credits,
    })
}

/// Banked resets, as omp shows them: `✦ 1 exp 6d 13h`.
fn reset_credits_text(credits: &Value, now: DateTime<Utc>) -> Option<SharedString> {
    let banked = credits
        .get("availableCount")
        .and_then(Value::as_f64)?
        .max(0.) as u64;
    if banked == 0 {
        return None;
    }
    let redeemable = credits
        .get("redeemableCount")
        .and_then(Value::as_f64)
        .map(|count| count.max(0.) as u64)
        .unwrap_or(banked);
    let mut soonest: Option<DateTime<Utc>> = None;
    let mut latest_expired: Option<DateTime<Utc>> = None;
    for credit in credits
        .get("credits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(expiry) = credit
            .get("expiresAt")
            .and_then(Value::as_str)
            .and_then(parse_timestamp)
        else {
            continue;
        };
        if expiry > now {
            soonest = Some(soonest.map_or(expiry, |soonest| soonest.min(expiry)));
        } else {
            latest_expired = Some(latest_expired.map_or(expiry, |latest| latest.max(expiry)));
        }
    }
    let mut text = format!("✦ {banked}");
    if redeemable != banked {
        text.push_str(&format!(" ({redeemable} usable)"));
    }
    match soonest.or(latest_expired) {
        Some(expiry) if expiry > now => {
            let milliseconds = (expiry - now).num_milliseconds() as f64;
            let hours = (milliseconds / 3_600_000.).ceil().max(1.) as i64;
            text.push_str(&format!(" exp {}", hour_span(hours)));
        }
        Some(_) => text.push_str(" expired"),
        None => {}
    }
    Some(text.into())
}

fn minute_span(minutes: i64) -> String {
    if minutes < 60 {
        return format!("{minutes}m");
    }
    match minutes % 60 {
        0 => format!("{}h", minutes / 60),
        rest => format!("{}h {rest}m", minutes / 60),
    }
}

fn hour_span(hours: i64) -> String {
    if hours < 24 {
        return format!("{hours}h");
    }
    match hours % 24 {
        0 => format!("{}d", hours / 24),
        rest => format!("{}d {rest}h", hours / 24),
    }
}

pub fn quota_label(window: &UsageWindow) -> String {
    match window.label.as_ref() {
        "Weekly" => "7d".to_string(),
        "Monthly" => "mo".to_string(),
        label => label.to_string(),
    }
}

pub fn quota_percent(window: &UsageWindow) -> String {
    let label = quota_label(window);
    let percent = if label == "mo" {
        window.used_percent.floor()
    } else {
        window.used_percent.round()
    };
    format!("{percent:.0}%")
}

pub fn quota_reset(window: &UsageWindow, now: DateTime<Utc>) -> Option<String> {
    let resets_at = window.resets_at?;
    let label = quota_label(window);
    let milliseconds = (resets_at - now).num_milliseconds().max(0) as f64;
    let span = label.rsplit(' ').next().unwrap_or(&label);
    Some(if matches!(span, "5h" | "1d") {
        minute_span((milliseconds / 60_000.).round() as i64)
    } else {
        hour_span((milliseconds / 3_600_000.).round() as i64)
    })
}

/// One window as omp's status line shows it: `5h 9% (2h 47m)`, `7d 14% (5d 6h)`.
#[cfg(test)]
pub fn quota_text(window: &UsageWindow, now: DateTime<Utc>) -> String {
    let mut text = format!("{} {}", quota_label(window), quota_percent(window));
    if let Some(reset) = quota_reset(window, now) {
        text.push_str(&format!(" ({reset})"));
    }
    text
}

/// The sidebar has room for a few bars; the windows closest to their limit
/// are the ones that decide whether an agent can keep going.
fn keep_most_used(mut windows: Vec<UsageWindow>) -> Vec<UsageWindow> {
    if windows.len() > MAX_WINDOWS {
        let mut ranked = windows
            .iter()
            .map(|window| window.used_percent)
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| right.total_cmp(left));
        let threshold = ranked[MAX_WINDOWS - 1];
        // Windows above the cut always stay; ties at the cut only fill the
        // room left, or an earlier tie could push out the most used window.
        let above = windows
            .iter()
            .filter(|window| window.used_percent > threshold)
            .count();
        let mut ties_left = MAX_WINDOWS.saturating_sub(above);
        windows.retain(|window| {
            if window.used_percent > threshold {
                return true;
            }
            let keep = window.used_percent >= threshold && ties_left > 0;
            ties_left -= usize::from(keep);
            keep
        });
    }
    windows
}

fn parse_timestamp(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|timestamp| timestamp.to_utc())
}

fn capitalize(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests;
