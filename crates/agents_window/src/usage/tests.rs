#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2719 lines")
)]
use super::*;
use fs::FakeFs;
use gpui::TestAppContext;
use http_client::FakeHttpClient;
use parking_lot::Mutex;
use serde_json::json;

pub(crate) struct FakeCommands {
    outputs: Mutex<HashMap<String, Result<String, String>>>,
    calls: Mutex<Vec<String>>,
}

impl FakeCommands {
    pub(crate) fn new(
        outputs: impl IntoIterator<Item = (&'static str, Result<String, String>)>,
    ) -> Arc<Self> {
        Arc::new(Self {
            outputs: Mutex::new(
                outputs
                    .into_iter()
                    .map(|(program, output)| (program.to_string(), output))
                    .collect(),
            ),
            calls: Mutex::new(Vec::new()),
        })
    }
}

#[async_trait]
impl CommandRunner for FakeCommands {
    async fn run(&self, program: &str, arguments: &[&str], _timeout: Duration) -> Result<String> {
        self.calls
            .lock()
            .push(format!("{program} {}", arguments.join(" ")));
        match self.outputs.lock().get(program) {
            Some(Ok(output)) => Ok(output.clone()),
            Some(Err(error)) => Err(anyhow!("{error}")),
            None => Err(anyhow!("{program} is not installed")),
        }
    }
}

fn environment(use_keychain: bool) -> UsageEnvironment {
    UsageEnvironment {
        home: PathBuf::from("/home/dev"),
        claude_config_dir: None,
        codex_home: None,
        data_home: None,
        use_keychain,
    }
}

fn percent(report: &UsageReport) -> Vec<(String, f32)> {
    report
        .windows
        .iter()
        .map(|window| (window.label.to_string(), window.used_percent))
        .collect()
}

fn at(text: &str) -> Option<DateTime<Utc>> {
    parse_timestamp(text)
}

fn current_time() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 19, 16, 0, 0).unwrap()
}

#[test]
fn claude_usage_reads_session_weekly_and_per_model_limits() {
    let report = parse_claude_usage(
        &json!({
            "five_hour": {"utilization": 42.5, "resets_at": "2026-12-19T15:00:00Z"},
            "seven_day": {"utilization": 12.0, "resets_at": "2026-12-23T00:00:00+00:00"},
            "seven_day_opus": null,
            "seven_day_sonnet": null,
            "limits": [
                {"kind": "weekly_scoped", "percent": 64, "resets_at": "2026-12-23T00:00:00Z",
                 "scope": {"model": {"display_name": "Fable"}}, "is_active": false},
                {"kind": "something_else", "percent": 99}
            ],
            "extra_usage": {"is_enabled": true, "monthly_limit": 5000, "used_credits": 1234,
                            "currency": "USD", "decimal_places": 2}
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        percent(&report),
        [
            ("5h".to_string(), 42.5),
            ("Weekly".to_string(), 12.),
            ("Weekly Fable".to_string(), 64.)
        ]
    );
    assert_eq!(report.windows[0].resets_at, at("2026-12-19T15:00:00Z"));
    assert_eq!(
        report.credits.as_deref(),
        Some("Extra usage 12.34 of 50.00 USD")
    );

    let spend = parse_claude_usage(
        &json!({"spend": {"enabled": true, "used": {"amount_minor": 250, "exponent": 2, "currency": "EUR"}, "limit": null}})
            .to_string(),
    )
    .unwrap();
    assert_eq!(spend.credits.as_deref(), Some("Extra usage 2.50 EUR"));
    assert!(spend.windows.is_empty());
}

#[test]
fn claude_credentials_need_a_subscription_token_that_can_read_usage() {
    let credentials = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "token", "refreshToken": "refresh",
            "expiresAt": 1_900_000_000_000i64, "scopes": ["user:inference", "user:profile"],
            "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}})
        .to_string(),
    )
    .unwrap();
    assert_eq!(credentials.access_token, "token");
    assert_eq!(credentials.plan.as_deref(), Some("Max"));
    assert_eq!(
        credentials.expires_at,
        Utc.timestamp_millis_opt(1_900_000_000_000).single()
    );

    let from_tier = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "rateLimitTier": "default_claude_max_5x"}})
            .to_string(),
    )
    .unwrap();
    assert_eq!(from_tier.plan.as_deref(), Some("Max 5x"));

    let inference_only = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "scopes": ["user:inference"]}}).to_string(),
    );
    assert!(matches!(inference_only, Err(UsageError::NeedsUser(_))));
    let mcp_only = parse_claude_credentials(&json!({"mcpOAuth": {}}).to_string());
    assert!(matches!(mcp_only, Err(UsageError::NeedsUser(_))));
}

#[test]
fn claude_keychain_items_follow_the_config_directory() {
    assert_eq!(claude_keychain_service(None), "Claude Code-credentials");
    let custom = claude_keychain_service(Some(Path::new("/tmp/claude")));
    assert!(custom.starts_with("Claude Code-credentials-"), "{custom}");
    assert_eq!(custom.len(), "Claude Code-credentials-".len() + 8);
}

#[test]
fn codex_usage_reads_windows_credits_and_plan() {
    let report = parse_codex_usage(
        &json!({
            "plan_type": "pro",
            "rate_limit": {
                "allowed": true, "limit_reached": false,
                "primary_window": {"used_percent": 15, "limit_window_seconds": 18000,
                                   "reset_after_seconds": 1234, "reset_at": 1_766_160_000},
                "secondary_window": {"used_percent": 91, "limit_window_seconds": 604800,
                                     "reset_after_seconds": 99, "reset_at": 1_766_700_000}
            },
            "additional_rate_limits": [
                {"limit_name": "Spark", "rate_limit": {"primary_window": {"used_percent": 3, "limit_window_seconds": 86400, "reset_at": 1_766_200_000}}}
            ],
            "credits": {"has_credits": true, "unlimited": false, "balance": "150.0"}
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(report.plan.as_deref(), Some("Pro"));
    assert_eq!(
        percent(&report),
        [
            ("5h".to_string(), 15.),
            ("Weekly".to_string(), 91.),
            ("Spark 1d".to_string(), 3.)
        ]
    );
    assert_eq!(
        report.windows[0].resets_at,
        Utc.timestamp_opt(1_766_160_000, 0).single()
    );
    assert_eq!(report.credits.as_deref(), Some("150 credits left"));

    let unlimited = parse_codex_usage(
        &json!({"credits": {"has_credits": false, "unlimited": true}}).to_string(),
    )
    .unwrap();
    assert_eq!(unlimited.credits.as_deref(), Some("Unlimited credits"));
}

#[test]
fn codex_accounts_come_from_the_token_when_auth_json_lacks_one() {
    use base64::Engine as _;
    let claims = json!({"https://api.openai.com/auth": {"chatgpt_account_id": "account-from-jwt"}});
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.to_string());
    let credentials = parse_codex_credentials(
        &json!({"auth_mode": "chatgpt", "tokens": {"access_token": "access",
            "refresh_token": "refresh", "account_id": null, "id_token": format!("header.{payload}.sig")}})
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        credentials,
        CodexCredentials {
            access_token: "access".into(),
            account_id: Some("account-from-jwt".into()),
        }
    );
    let api_key = parse_codex_credentials(&json!({"OPENAI_API_KEY": "sk-test"}).to_string());
    assert!(matches!(api_key, Err(UsageError::NeedsUser(_))));
}

#[test]
fn kiro_usage_excludes_overage_from_the_plan_share() {
    let report = parse_kiro_usage(
        &json!({
            "nextDateReset": 1_767_225_600.0,
            "subscriptionInfo": {"subscriptionTitle": "KIRO PRO"},
            "usageBreakdownList": [
                {"resourceType": "AGENTIC_REQUEST", "currentUsage": 1, "usageLimit": 2},
                {"resourceType": "CREDIT", "currentUsageWithPrecision": 1100.5,
                 "currentOveragesWithPrecision": 100.5, "usageLimitWithPrecision": 1000.0,
                 "displayNamePlural": "Credits"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(report.plan.as_deref(), Some("KIRO PRO"));
    assert_eq!(percent(&report), [("Monthly".to_string(), 100.)]);
    assert_eq!(
        report.windows[0].resets_at,
        Utc.timestamp_opt(1_767_225_600, 0).single()
    );
    assert_eq!(
        report.credits.as_deref(),
        Some("1000.0 of 1000 credits, 100.5 over")
    );
}

#[test]
fn kiro_credentials_take_the_region_from_the_profile() {
    let rows = json!([
        {"key": "kirocli:social:token", "value": json!({"access_token": "social", "expires_at": "2999-01-01T00:00:00Z", "region": "us-east-1"}).to_string()},
        {"key": "api.codewhisperer.profile", "value": json!({"arn": "arn:aws:codewhisperer:eu-central-1:123:profile/abc"}).to_string()}
    ]);
    let credentials = parse_kiro_credentials(&rows.to_string(), current_time()).unwrap();
    assert_eq!(credentials.access_token, "social");
    assert_eq!(credentials.region, "eu-central-1");
    assert_eq!(
        kiro_endpoint(&credentials.region),
        "https://q.eu-central-1.amazonaws.com/"
    );
    assert_eq!(
        kiro_endpoint("us-east-1"),
        "https://codewhisperer.us-east-1.amazonaws.com/"
    );

    let expired = json!([{"key": "kirocli:odic:token",
        "value": json!({"access_token": "old", "expires_at": "2001-01-01T00:00:00Z"}).to_string()}]);
    assert!(matches!(
        parse_kiro_credentials(&expired.to_string(), current_time()),
        Err(UsageError::NeedsUser(_))
    ));
    assert!(matches!(
        parse_kiro_credentials("", current_time()),
        Err(UsageError::NeedsUser(_))
    ));
}

#[test]
fn omp_usage_merges_every_provider_and_keeps_the_tightest_windows() {
    let report = parse_omp_usage(
        &json!({
            "generatedAt": 1,
            "reports": [
                {"provider": "anthropic", "limits": [
                    {"id": "a", "label": "Session", "window": {"id": "5h", "label": "5h", "resetsAt": 1_766_160_000_000i64},
                     "amount": {"usedFraction": 0.5, "unit": "percent"}, "status": "ok"},
                    {"id": "b", "window": {"id": "7d", "label": "7d"}, "amount": {"used": 9, "limit": 10, "unit": "percent"}}
                ]},
                {"provider": "openai-codex", "limits": [
                    {"id": "c", "window": {"id": "5h", "label": "5h"}, "amount": {"usedFraction": 0.1}},
                    {"id": "d", "window": {"id": "7d", "label": "7d"}, "amount": {"usedFraction": 0.2}},
                    {"id": "e", "window": {"id": "monthly", "label": "Monthly"},
                     "amount": {"used": 10, "limit": 1000, "remaining": 990, "unit": "credits"}}
                ]}
            ]
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(
        percent(&report),
        [
            ("anthropic 5h".to_string(), 50.),
            ("anthropic 7d".to_string(), 90.),
            ("openai-codex 5h".to_string(), 10.),
            ("openai-codex 7d".to_string(), 20.)
        ]
    );
    assert_eq!(
        report.windows[0].resets_at,
        Utc.timestamp_millis_opt(1_766_160_000_000).single()
    );
    assert_eq!(
        report.credits.as_deref(),
        Some("990 openai-codex credits left")
    );
}

#[test]
fn window_labels_name_the_window_length() {
    assert_eq!(window_label(Some(18_000)), "5h");
    assert_eq!(window_label(Some(604_800)), "Weekly");
    assert_eq!(window_label(Some(2 * 86_400)), "2d");
    assert_eq!(window_label(Some(7_200)), "2h");
    assert_eq!(window_label(Some(30)), "1m");
    assert_eq!(window_label(None), "Limit");
}

#[gpui::test]
async fn claude_usage_is_fetched_with_the_stored_token(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/home/dev/.claude",
        json!({".credentials.json": json!({"claudeAiOauth": {"accessToken": "secret-token",
            "expiresAt": 4_000_000_000_000i64, "subscriptionType": "pro"}}).to_string()}),
    )
    .await;
    let requests = Arc::new(Mutex::new(Vec::new()));
    let http_client = FakeHttpClient::create({
        let requests = requests.clone();
        move |request| {
            let requests = requests.clone();
            async move {
                requests.lock().push((
                    request.uri().to_string(),
                    request
                        .headers()
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        .map(ToOwned::to_owned),
                    request
                        .headers()
                        .get("anthropic-beta")
                        .and_then(|value| value.to_str().ok())
                        .map(ToOwned::to_owned),
                ));
                Ok(http_client::Response::builder()
                    .status(200)
                    .body(AsyncBody::from(
                        json!({"five_hour": {"utilization": 7, "resets_at": null}}).to_string(),
                    ))
                    .unwrap())
            }
        }
    });
    let sources = UsageSources::new(http_client, fs, FakeCommands::new([]), environment(false));
    let report = fetch_usage(Harness::ClaudeCode, &sources, current_time())
        .await
        .unwrap();
    assert_eq!(report.plan.as_deref(), Some("Pro"));
    assert_eq!(percent(&report), [("5h".to_string(), 7.)]);
    assert_eq!(
        requests.lock().as_slice(),
        [(
            CLAUDE_USAGE_URL.to_string(),
            Some("Bearer secret-token".to_string()),
            Some("oauth-2025-04-20".to_string())
        )]
    );
}

#[gpui::test]
async fn an_expired_claude_sign_in_is_read_again_on_the_timer(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    let credentials = |expires_at: i64| {
        json!({"claudeAiOauth": {"accessToken": "token", "expiresAt": expires_at}}).to_string()
    };
    fs.insert_tree(
        "/home/dev/.claude",
        json!({".credentials.json": credentials(1_000_000_000_000)}),
    )
    .await;
    let http_client = FakeHttpClient::create(|_| async {
        Ok(http_client::Response::builder()
            .status(200)
            .body(AsyncBody::from(
                json!({"five_hour": {"utilization": 7, "resets_at": null}}).to_string(),
            ))
            .unwrap())
    });
    let sources = UsageSources::new(
        http_client,
        fs.clone(),
        FakeCommands::new([]),
        environment(false),
    );
    let monitor = cx.new(|cx| UsageMonitor::new(sources, cx));
    monitor.update(cx, |monitor, cx| {
        monitor.read_from_sign_in(Harness::ClaudeCode, cx);
        monitor.watch_harnesses(vec![Harness::ClaudeCode], cx)
    });
    cx.run_until_parked();
    monitor.read_with(cx, |monitor, _| match monitor.state(Harness::ClaudeCode) {
        UsageState::Unavailable(reason) => assert!(reason.contains("expired"), "{reason}"),
        other => panic!("an expired sign-in has no numbers: {other:?}"),
    });

    fs.insert_file(
        "/home/dev/.claude/.credentials.json",
        credentials(4_000_000_000_000).into_bytes(),
    )
    .await;
    cx.executor().advance_clock(REFRESH_INTERVAL);
    cx.run_until_parked();

    monitor.read_with(cx, |monitor, _| {
        assert!(
            matches!(monitor.state(Harness::ClaudeCode), UsageState::Ready(_)),
            "{:?}",
            monitor.state(Harness::ClaudeCode)
        );
    });
}

#[gpui::test]
async fn refused_sign_ins_wait_for_the_user(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    let kiro_database = kiro_database(&environment(true));
    fs.create_dir(kiro_database.parent().unwrap())
        .await
        .unwrap();
    fs.insert_file(kiro_database, Vec::new()).await;
    fs.insert_tree(
        "/home/dev/.codex",
        json!({"auth.json": json!({"tokens": {"access_token": "stale", "account_id": "acct"}}).to_string()}),
    )
    .await;
    let http_client = FakeHttpClient::create(|_| async {
        Ok(http_client::Response::builder()
            .status(401)
            .body(AsyncBody::empty())
            .unwrap())
    });
    let kiro_sign_in = json!([kiro_token(
        "kirocli:odic:token",
        json!({"access_token": "stale"})
    )]);
    let commands = FakeCommands::new([
        ("/usr/bin/security", Err("user denied access".to_string())),
        ("sqlite3", Ok(kiro_sign_in.to_string())),
    ]);
    let sources = UsageSources::new(http_client, fs, commands.clone(), environment(true));

    let codex = fetch_usage(Harness::Codex, &sources, current_time()).await;
    assert!(matches!(codex, Err(UsageError::NeedsUser(_))), "{codex:?}");

    let claude = fetch_usage(Harness::ClaudeCode, &sources, current_time()).await;
    assert!(
        matches!(claude, Err(UsageError::NeedsUser(_))),
        "{claude:?}"
    );
    assert_eq!(
        commands.calls.lock().as_slice(),
        ["/usr/bin/security find-generic-password -s Claude Code-credentials -w"]
    );

    let kiro = fetch_usage(Harness::KiroCli, &sources, current_time()).await;
    assert!(
        matches!(&kiro, Err(UsageError::NeedsUser(message)) if message.contains("refused")),
        "{kiro:?}"
    );
    let omp = fetch_usage(Harness::Omp, &sources, current_time()).await;
    assert!(
        matches!(omp, Err(UsageError::Failed(_))),
        "a failing omp is retried on the timer: {omp:?}"
    );
}

#[gpui::test]
async fn the_monitor_stops_polling_harnesses_that_need_the_user(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    let commands = FakeCommands::new([(
        "omp",
        Ok(json!({"reports": [{"provider": "anthropic", "limits": [
            {"window": {"label": "5h"}, "amount": {"usedFraction": 0.25}}]}]})
        .to_string()),
    )]);
    let sources = UsageSources::new(
        FakeHttpClient::with_404_response(),
        fs,
        commands.clone(),
        environment(true),
    );
    let monitor = cx.new(|cx| UsageMonitor::new(sources, cx));
    cx.run_until_parked();
    assert!(
        commands.calls.lock().is_empty(),
        "nothing is read before the window says which harnesses are installed"
    );
    monitor.update(cx, |monitor, cx| {
        monitor.read_from_sign_in(Harness::ClaudeCode, cx);
        monitor.read_from_sign_in(Harness::Codex, cx);
        monitor.watch_harnesses(Harness::ALL.to_vec(), cx)
    });
    cx.run_until_parked();

    monitor.read_with(cx, |monitor, _| {
        match monitor.state(Harness::Omp) {
            UsageState::Ready(report) => {
                assert_eq!(percent(report), [("anthropic 5h".to_string(), 25.)])
            }
            other => panic!("omp usage not ready: {other:?}"),
        }
        assert!(matches!(
            monitor.state(Harness::Codex),
            UsageState::Unavailable(_)
        ));
        assert!(monitor.waiting_for_user.contains(&Harness::ClaudeCode));
    });
    let keychain_reads = || {
        commands
            .calls
            .lock()
            .iter()
            .filter(|call| call.starts_with("/usr/bin/security"))
            .count()
    };
    assert_eq!(keychain_reads(), 1);

    cx.executor().advance_clock(REFRESH_INTERVAL);
    cx.run_until_parked();
    assert_eq!(
        keychain_reads(),
        1,
        "a refused Keychain read is not retried on the timer"
    );

    monitor.update(cx, |monitor, cx| monitor.retry(Harness::ClaudeCode, cx));
    cx.run_until_parked();
    assert_eq!(keychain_reads(), 2, "a finished session asks again");
}

#[gpui::test]
async fn the_claude_token_is_kept_until_it_is_refused(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    let statuses = Arc::new(Mutex::new(vec![200, 401, 200]));
    let http_client = FakeHttpClient::create({
        let statuses = statuses.clone();
        move |_| {
            let status = statuses.lock().remove(0);
            async move {
                Ok(http_client::Response::builder()
                    .status(status)
                    .body(AsyncBody::from(
                        json!({"five_hour": {"utilization": 7, "resets_at": null}}).to_string(),
                    ))
                    .unwrap())
            }
        }
    });
    let commands = FakeCommands::new([(
        "/usr/bin/security",
        Ok(json!({"claudeAiOauth": {"accessToken": "keychain-token",
            "expiresAt": 4_000_000_000_000i64}})
        .to_string()),
    )]);
    let sources = UsageSources::new(http_client, fs, commands.clone(), environment(true));
    let keychain_reads = || commands.calls.lock().len();

    fetch_usage(Harness::ClaudeCode, &sources, current_time())
        .await
        .unwrap();
    assert_eq!(keychain_reads(), 1);

    let refused = fetch_usage(Harness::ClaudeCode, &sources, current_time()).await;
    assert!(
        matches!(refused, Err(UsageError::NeedsUser(_))),
        "{refused:?}"
    );
    assert_eq!(keychain_reads(), 1, "the kept token is used");

    fetch_usage(Harness::ClaudeCode, &sources, current_time())
        .await
        .unwrap();
    assert_eq!(keychain_reads(), 2, "a refused token is read again");
}

#[gpui::test]
async fn a_harness_is_asked_again_on_request(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    let commands = FakeCommands::new([("/usr/bin/security", Err("denied".to_string()))]);
    let sources = UsageSources::new(
        FakeHttpClient::with_404_response(),
        fs,
        commands.clone(),
        environment(true),
    );
    let monitor = cx.new(|cx| UsageMonitor::new(sources, cx));
    monitor.update(cx, |monitor, cx| {
        monitor.retry(Harness::ClaudeCode, cx);
    });
    cx.run_until_parked();
    assert!(
        commands.calls.lock().is_empty(),
        "harnesses that are not installed are never read"
    );

    monitor.update(cx, |monitor, cx| {
        monitor.read_from_sign_in(Harness::ClaudeCode, cx);
        monitor.watch_harnesses(vec![Harness::ClaudeCode], cx)
    });
    cx.run_until_parked();
    monitor.read_with(cx, |monitor, _| {
        assert!(monitor.waiting_for_user.contains(&Harness::ClaudeCode))
    });
    assert_eq!(commands.calls.lock().len(), 1);

    monitor.update(cx, |monitor, cx| monitor.retry(Harness::ClaudeCode, cx));
    cx.run_until_parked();
    assert_eq!(commands.calls.lock().len(), 2);
}

#[gpui::test]
async fn a_failed_poll_keeps_the_last_numbers(cx: &mut TestAppContext) {
    let commands = FakeCommands::new([(
        "omp",
        Ok(json!({"reports": [{"provider": "anthropic", "limits": [
            {"window": {"label": "5h"}, "amount": {"usedFraction": 0.25}}]}]})
        .to_string()),
    )]);
    let sources = UsageSources::new(
        FakeHttpClient::with_404_response(),
        FakeFs::new(cx.executor()),
        commands.clone(),
        environment(true),
    );
    let monitor = cx.new(|cx| UsageMonitor::new(sources, cx));
    monitor.update(cx, |monitor, cx| {
        monitor.watch_harnesses(vec![Harness::Omp], cx)
    });
    cx.run_until_parked();
    let good = monitor.read_with(cx, |monitor, _| monitor.state(Harness::Omp).clone());
    let UsageState::Ready(good) = good else {
        panic!("omp usage not ready: {good:?}");
    };

    let answer = commands
        .outputs
        .lock()
        .insert("omp".into(), Err("omp is busy".into()));
    cx.executor().advance_clock(REFRESH_INTERVAL);
    cx.run_until_parked();
    monitor.read_with(cx, |monitor, _| {
        assert_eq!(
            monitor.state(Harness::Omp),
            &UsageState::Stale {
                report: good.clone(),
                reason: "omp is busy".into()
            }
        )
    });

    commands
        .outputs
        .lock()
        .insert("omp".into(), answer.expect("omp's first answer"));
    cx.executor().advance_clock(REFRESH_INTERVAL);
    cx.run_until_parked();
    monitor.read_with(cx, |monitor, _| {
        assert_eq!(monitor.state(Harness::Omp), &UsageState::Ready(good))
    });
}

fn omp_reports(now_ms: i64) -> Value {
    let limit = |id: &str, window: &str, fraction: f64, resets_in_ms: i64, scope: Value| {
        json!({
            "id": id,
            "label": id,
            "scope": scope,
            "window": {"id": window, "label": window, "resetsAt": now_ms + resets_in_ms},
            "amount": {"usedFraction": fraction, "unit": "percent"},
        })
    };
    let hour = 3_600_000;
    json!([
        {
            "provider": "openai-codex",
            "fetchedAt": now_ms,
            "metadata": {"planType": "plus"},
            "limits": [
                limit("codex:5h", "5h", 0.09, 2 * hour + 47 * 60_000,
                    json!({"provider": "openai-codex", "windowId": "5h"})),
                limit("codex:7d", "7d", 0.14, (5 * 24 + 6) * hour,
                    json!({"provider": "openai-codex", "windowId": "7d"})),
                limit("codex:spark:5h", "5h", 0.6, hour,
                    json!({"provider": "openai-codex", "windowId": "5h", "modelId": "gpt-spark"})),
            ],
            "resetCredits": {
                "availableCount": 1,
                "credits": [{"id": "reset-1", "expiresAt": "2026-12-26T13:30:00Z"}],
            },
        },
        {
            "provider": "anthropic",
            "fetchedAt": now_ms,
            "metadata": {"subscriptionPlan": "max"},
            "limits": [
                limit("claude:5h", "5h", 0.31, 3 * hour,
                    json!({"provider": "anthropic", "windowId": "5h"})),
                limit("claude:7d", "7d", 0.52, 30 * hour,
                    json!({"provider": "anthropic", "windowId": "7d"})),
                limit("claude:7d:opus", "7d", 0.81, 30 * hour,
                    json!({"provider": "anthropic", "windowId": "7d", "modelId": "claude-opus-4-5"})),
            ],
        },
        {
            "provider": "opencode-go",
            "fetchedAt": now_ms,
            "limits": [
                limit("go:weekly", "7d", 0.55, 30 * hour,
                    json!({"provider": "opencode-go", "windowId": "7d"})),
                limit("go:monthly", "monthly", 0.46, 211 * hour,
                    json!({"provider": "opencode-go", "windowId": "monthly"})),
            ],
        },
        // A second opencode-go account repeats the same windows; the status
        // line shows them once, not once per account.
        {
            "provider": "opencode-go",
            "fetchedAt": now_ms,
            "limits": [
                limit("go:weekly", "7d", 0.55, 30 * hour,
                    json!({"provider": "opencode-go", "windowId": "7d"})),
                limit("go:monthly", "monthly", 0.46, 211 * hour,
                    json!({"provider": "opencode-go", "windowId": "monthly"})),
            ],
        },
    ])
}

fn quota_line(report: &UsageReport, now: DateTime<Utc>) -> String {
    report
        .plan
        .iter()
        .map(ToString::to_string)
        .chain(report.windows.iter().map(|window| quota_text(window, now)))
        .chain(report.credits.iter().map(ToString::to_string))
        .collect::<Vec<_>>()
        .join(" · ")
}

#[test]
fn omp_quota_follows_the_provider_and_model_of_the_session() {
    let now = at("2026-12-19T16:00:00Z").expect("a time");
    let reports = omp_reports(now.timestamp_millis());

    let codex = omp_quota(&reports, "openai-codex", "gpt-6.3-astra", now).expect("codex quota");
    assert_eq!(
        quota_line(&codex, now),
        "plus · 5h 9% (2h 47m) · 7d 14% (5d 6h) · ✦ 1 exp 6d 22h"
    );

    let spark = omp_quota(&reports, "openai-codex", "gpt-spark", now).expect("spark quota");
    assert_eq!(
        spark
            .windows
            .first()
            .map(|window| window.used_percent.round()),
        Some(60.),
        "a limit scoped to the model wins over the provider-wide one"
    );

    let opus = omp_quota(&reports, "anthropic", "claude-opus-4-5", now).expect("opus quota");
    assert_eq!(quota_line(&opus, now), "max · 7d 81% (1d 6h)");
    let sonnet = omp_quota(&reports, "anthropic", "claude-sonnet-4-5", now).expect("sonnet quota");
    assert_eq!(
        quota_line(&sonnet, now),
        "max · 5h 31% (3h) · 7d 52% (1d 6h)"
    );

    let go = omp_quota(&reports, "opencode-go", "deepseek-v4.1-flash", now).expect("go quota");
    assert_eq!(quota_line(&go, now), "7d 55% (1d 6h) · mo 46% (8d 19h)");

    assert_eq!(omp_quota(&reports, "cursor", "auto", now), None);
    assert_eq!(
        omp_quota(&json!({"reports": []}), "anthropic", "x", now),
        None
    );
}

#[test]
fn quota_windows_read_like_the_omp_status_line() {
    let now = at("2026-12-19T16:00:00Z").expect("a time");
    let window = |label: &str, used_percent: f32, resets_in_minutes: i64| UsageWindow {
        label: label.to_string().into(),
        used_percent,
        resets_at: Some(now + chrono::Duration::minutes(resets_in_minutes)),
    };
    assert_eq!(quota_text(&window("5h", 9.4, 42), now), "5h 9% (42m)");
    assert_eq!(quota_text(&window("5h", 9.5, 120), now), "5h 10% (2h)");
    assert_eq!(
        quota_text(&window("Weekly", 14., 7_560), now),
        "7d 14% (5d 6h)"
    );
    assert_eq!(quota_text(&window("Weekly", 14., 600), now), "7d 14% (10h)");
    assert_eq!(
        quota_text(&window("Monthly", 46.9, 2_880), now),
        "mo 46% (2d)"
    );
    let without_reset = UsageWindow {
        resets_at: None,
        ..window("7d", 3., 0)
    };
    assert_eq!(quota_text(&without_reset, now), "7d 3%");
}

#[test]
fn minute_spans_switch_to_hours_at_sixty() {
    for (minutes, expected) in [
        (0, "0m"),
        (1, "1m"),
        (59, "59m"),
        (60, "1h"),
        (61, "1h 1m"),
        (119, "1h 59m"),
        (120, "2h"),
        (1_500, "25h"),
    ] {
        assert_eq!(minute_span(minutes), expected, "{minutes}");
    }
}

#[test]
fn hour_spans_switch_to_days_at_twenty_four() {
    for (hours, expected) in [
        (0, "0h"),
        (1, "1h"),
        (23, "23h"),
        (24, "1d"),
        (25, "1d 1h"),
        (48, "2d"),
        (167, "6d 23h"),
        (24 * 400, "400d"),
    ] {
        assert_eq!(hour_span(hours), expected, "{hours}");
    }
}

#[test]
fn capitalize_raises_only_the_first_letter() {
    for (text, expected) in [
        ("", ""),
        ("plus", "Plus"),
        ("Pro", "Pro"),
        ("tEAM", "TEAM"),
        ("éclair", "Éclair"),
        ("ßig", "SSig"),
        ("1st", "1st"),
        (" max", " max"),
        ("б", "Б"),
    ] {
        assert_eq!(capitalize(text), expected, "{text:?}");
    }
}

#[test]
fn timestamps_are_read_as_rfc3339_in_utc() {
    let utc = at("2026-12-19T16:00:00Z").expect("a time");
    assert_eq!(at("2026-12-19T19:00:00+03:00"), Some(utc));
    assert_eq!(at("2026-12-19T08:00:00-08:00"), Some(utc));
    assert_eq!(
        at("2026-12-19T16:00:00.250Z").map(|time| time.timestamp_subsec_millis()),
        Some(250)
    );
    for malformed in [
        "",
        "2026-12-19",
        "16:00:00",
        "2026-13-01T00:00:00Z",
        "2026-12-19T16:00:00",
        "1766160000",
        "garbage",
    ] {
        assert_eq!(at(malformed), None, "{malformed:?}");
    }
}

fn token_with(payload: &str) -> String {
    use base64::Engine as _;
    format!(
        "header.{}.signature",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload)
    )
}

#[test]
fn jwt_claims_are_read_from_the_middle_part() {
    assert_eq!(
        jwt_claims(&token_with(r#"{"sub":"dev","n":1}"#)),
        Some(json!({"sub": "dev", "n": 1}))
    );
}

#[test]
fn padded_jwt_payloads_are_read_too() {
    use base64::Engine as _;
    let payload = base64::engine::general_purpose::URL_SAFE.encode(r#"{"a":1}"#);
    assert!(payload.ends_with('='), "{payload}");
    assert_eq!(jwt_claims(&format!("h.{payload}.s")), Some(json!({"a": 1})));
}

#[test]
fn malformed_jwts_have_no_claims() {
    for token in [
        "",
        "no-dots-at-all",
        "header..signature",
        "header.!!!not-base64!!!.signature",
    ] {
        assert_eq!(jwt_claims(token), None, "{token:?}");
    }
    assert_eq!(jwt_claims(&token_with("not json")), None);
}

#[test]
fn codex_prefers_the_account_in_auth_json_to_the_tokens() {
    let id_token = token_with(
        &json!({"https://api.openai.com/auth": {"chatgpt_account_id": "from-jwt"}}).to_string(),
    );
    let credentials = parse_codex_credentials(
        &json!({"tokens": {"access_token": "a", "account_id": "from-file", "id_token": id_token}})
            .to_string(),
    )
    .expect("credentials");
    assert_eq!(credentials.account_id.as_deref(), Some("from-file"));
}

#[test]
fn codex_has_no_account_when_neither_place_names_one() {
    for tokens in [
        json!({"access_token": "a"}),
        json!({"access_token": "a", "id_token": "not-a-jwt"}),
        json!({"access_token": "a", "id_token": token_with(r#"{"other":1}"#)}),
    ] {
        let credentials =
            parse_codex_credentials(&json!({ "tokens": tokens }).to_string()).expect("credentials");
        assert_eq!(credentials.account_id, None, "{tokens}");
    }
}

#[test]
fn unreadable_codex_auth_files_fail_rather_than_ask_the_user() {
    for text in ["", "{", "[]", r#"{"tokens": {"account_id": "x"}}"#] {
        assert!(
            matches!(parse_codex_credentials(text), Err(UsageError::Failed(_))),
            "{text:?}"
        );
    }
}

#[test]
fn claude_credentials_without_scopes_are_trusted() {
    let credentials = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "subscriptionType": "pro"}}).to_string(),
    )
    .expect("credentials");
    assert_eq!(credentials.plan.as_deref(), Some("Pro"));
    assert_eq!(credentials.expires_at, None);
    assert!(!credentials.is_expired(current_time()));
}

#[test]
fn claude_plans_fall_back_to_the_rate_limit_tier() {
    for (subscription, tier, expected) in [
        (Some(""), Some("default_claude_max_20x"), Some("Max 20x")),
        (None, Some("default_claude_max_5x"), Some("Max 5x")),
        (None, Some("default_claude_pro"), None),
        (None, None, None),
        (Some("team"), Some("default_claude_max_20x"), Some("Team")),
    ] {
        let credentials = parse_claude_credentials(
            &json!({"claudeAiOauth": {"accessToken": "t", "subscriptionType": subscription,
                "rateLimitTier": tier}})
            .to_string(),
        )
        .expect("credentials");
        assert_eq!(
            credentials.plan.as_deref(),
            expected,
            "{subscription:?} {tier:?}"
        );
    }
}

#[test]
fn claude_credentials_tolerate_surrounding_whitespace() {
    let text = format!("\n  {}  \n", json!({"claudeAiOauth": {"accessToken": "t"}}));
    assert!(parse_claude_credentials(&text).is_ok());
}

#[test]
fn unreadable_claude_credentials_fail() {
    for text in ["", "not json", r#"{"claudeAiOauth": {"expiresAt": 1}}"#] {
        assert!(
            matches!(parse_claude_credentials(text), Err(UsageError::Failed(_))),
            "{text:?}"
        );
    }
}

#[test]
fn claude_tokens_expire_at_their_time() {
    let credentials = |expires_at: Option<DateTime<Utc>>| ClaudeCredentials {
        access_token: "t".into(),
        expires_at,
        plan: None,
    };
    let now = current_time();
    assert!(credentials(at("2001-01-01T00:00:00Z")).is_expired(now));
    assert!(credentials(Some(now)).is_expired(now));
    assert!(!credentials(Some(now + chrono::Duration::seconds(1))).is_expired(now));
    assert!(!credentials(None).is_expired(now));
}

#[test]
fn kiro_tokens_expire_at_their_time() {
    let token = |expires_at: DateTime<Utc>| {
        json!([kiro_token(
            "kirocli:odic:token",
            json!({"access_token": "t", "expires_at": expires_at.to_rfc3339()})
        )])
        .to_string()
    };
    let now = current_time();
    assert!(matches!(
        parse_kiro_credentials(&token(now), now),
        Err(UsageError::NeedsUser(_))
    ));
    assert!(parse_kiro_credentials(&token(now + chrono::Duration::seconds(1)), now).is_ok());
}

#[test]
fn keychain_items_differ_per_config_directory() {
    let first = claude_keychain_service(Some(Path::new("/Users/dev/.claude-work")));
    let second = claude_keychain_service(Some(Path::new("/Users/dev/.claude-home")));
    assert_ne!(first, second);
    assert_eq!(
        first,
        claude_keychain_service(Some(Path::new("/Users/dev/.claude-work")))
    );
    let suffix = first
        .strip_prefix("Claude Code-credentials-")
        .expect("a suffix");
    assert!(
        suffix
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase()),
        "{suffix}"
    );
    assert_eq!(
        claude_keychain_service(Some(Path::new("/Users/дев/クロード"))).len(),
        "Claude Code-credentials-".len() + 8
    );
}

#[test]
fn claude_extra_usage_reads_spend_in_minor_units() {
    let usage = json!({"spend": {"enabled": true,
        "used": {"amount_minor": 1234, "currency": "EUR"},
        "limit": {"amount_minor": 5000}}});
    assert_eq!(
        claude_extra_usage(&usage).as_deref(),
        Some("Extra usage 12.34 of 50.00 EUR")
    );
    let yen = json!({"spend": {"enabled": true,
        "used": {"amount_minor": 700, "exponent": 0, "currency": "JPY"}}});
    assert_eq!(
        claude_extra_usage(&yen).as_deref(),
        Some("Extra usage 700.00 JPY")
    );
}

#[test]
fn claude_extra_usage_reads_the_older_credit_fields() {
    let usage = json!({"extra_usage": {"is_enabled": true, "used_credits": 250,
        "monthly_limit": 1000, "decimal_places": 2}});
    assert_eq!(
        claude_extra_usage(&usage).as_deref(),
        Some("Extra usage 2.50 of 10.00 USD")
    );
    let three_places = json!({"extra_usage": {"is_enabled": true, "used_credits": 1500,
        "decimal_places": 3, "currency": "GBP"}});
    assert_eq!(
        claude_extra_usage(&three_places).as_deref(),
        Some("Extra usage 1.50 GBP")
    );
}

#[test]
fn disabled_or_missing_extra_usage_shows_nothing() {
    for usage in [
        json!({}),
        json!({"spend": {"enabled": false, "used": {"amount_minor": 1}}}),
        json!({"extra_usage": {"is_enabled": false, "used_credits": 1}}),
        json!({"extra_usage": {"is_enabled": true}}),
        json!({"spend": {"used": {"amount_minor": 1}}}),
    ] {
        assert_eq!(claude_extra_usage(&usage), None, "{usage}");
    }
    let disabled_spend = json!({"spend": {"enabled": false},
        "extra_usage": {"is_enabled": true, "used_credits": 100}});
    assert_eq!(
        claude_extra_usage(&disabled_spend).as_deref(),
        Some("Extra usage 1.00 USD")
    );
}

#[test]
fn claude_usage_skips_windows_it_cannot_read() {
    let report = parse_claude_usage(
        &json!({
            "five_hour": null,
            "seven_day": {"utilization": "high"},
            "seven_day_opus": {"utilization": 12.5, "resets_at": "not a time"},
            "limits": [
                {"kind": "weekly_scoped", "percent": 40},
                {"kind": "monthly", "percent": 99},
                {"kind": "weekly_scoped"}
            ]
        })
        .to_string(),
    )
    .expect("a report");
    assert_eq!(
        percent(&report),
        [
            ("Weekly Opus".to_string(), 12.5),
            ("Weekly model".to_string(), 40.)
        ]
    );
    assert_eq!(report.windows[0].resets_at, None);
    assert_eq!(report.plan, None);
}

#[test]
fn empty_or_malformed_claude_usage() {
    let empty = parse_claude_usage("{}").expect("a report");
    assert!(empty.windows.is_empty());
    assert_eq!(empty.credits, None);
    assert!(parse_claude_usage("").is_err());
    assert!(parse_claude_usage("<html>").is_err());
}

#[test]
fn codex_credits_read_numbers_and_numeric_text() {
    let credits = |credits: Value| {
        parse_codex_usage(&json!({ "credits": credits }).to_string())
            .expect("a report")
            .credits
    };
    assert_eq!(
        credits(json!({"unlimited": true})).as_deref(),
        Some("Unlimited credits")
    );
    assert_eq!(
        credits(json!({"has_credits": true, "balance": "12.4"})).as_deref(),
        Some("12 credits left")
    );
    assert_eq!(
        credits(json!({"has_credits": true, "balance": 7})).as_deref(),
        Some("7 credits left")
    );
    assert_eq!(credits(json!({"has_credits": false, "balance": 7})), None);
    assert_eq!(
        credits(json!({"has_credits": true, "balance": "lots"})),
        None
    );
    assert_eq!(credits(json!({"has_credits": true})), None);
}

#[test]
fn codex_extra_limits_without_a_name_are_called_other() {
    let report = parse_codex_usage(
        &json!({
            "plan_type": "pro",
            "rate_limit": {"primary_window": {"limit_window_seconds": 18_000}},
            "additional_rate_limits": [
                {"rate_limit": {"primary_window": {"used_percent": 3, "limit_window_seconds": 3_600}}},
                {"limit_name": "GPT-5"}
            ]
        })
        .to_string(),
    )
    .expect("a report");
    assert_eq!(report.plan.as_deref(), Some("Pro"));
    assert_eq!(percent(&report), [("Other 1h".to_string(), 3.)]);
}

#[test]
fn malformed_codex_usage_is_an_error() {
    assert!(parse_codex_usage("").is_err());
    assert!(parse_codex_usage("[").is_err());
    let empty = parse_codex_usage("{}").expect("a report");
    assert!(empty.windows.is_empty());
    assert_eq!(empty.plan, None);
}

#[test]
fn window_labels_round_down_odd_lengths() {
    for (seconds, expected) in [
        (0, "1m"),
        (-5, "1m"),
        (59, "1m"),
        (60, "1m"),
        (3_599, "59m"),
        (3_600, "1h"),
        (5_400, "1h"),
        (18_001, "5h"),
        (86_400, "1d"),
        (90_000, "25h"),
        (30 * 86_400, "30d"),
    ] {
        assert_eq!(window_label(Some(seconds)), expected, "{seconds}");
    }
}

fn kiro_token(key: &str, token: Value) -> Value {
    json!({"key": key, "value": token.to_string()})
}

#[test]
fn kiro_prefers_the_odic_token_to_the_social_one() {
    let rows = json!([
        kiro_token("kirocli:social:token", json!({"access_token": "social"})),
        kiro_token("kirocli:odic:token", json!({"access_token": "odic"})),
    ]);
    let credentials =
        parse_kiro_credentials(&rows.to_string(), current_time()).expect("credentials");
    assert_eq!(credentials.access_token, "odic");
    assert_eq!(credentials.region, "us-east-1");
    assert_eq!(credentials.profile_arn, None);
}

#[test]
fn kiro_regions_come_from_the_profile_then_the_token() {
    let with_profile = |arn: &str| {
        json!([
            kiro_token(
                "kirocli:odic:token",
                json!({"access_token": "t", "region": "ap-south-1"})
            ),
            {"key": "api.codewhisperer.profile", "value": json!({"arn": arn}).to_string()},
        ])
        .to_string()
    };
    for (arn, expected) in [
        ("arn:aws:codewhisperer:eu-west-1:1:profile/x", "eu-west-1"),
        ("arn:aws:codewhisperer::1:profile/x", "ap-south-1"),
        ("short", "ap-south-1"),
    ] {
        let credentials =
            parse_kiro_credentials(&with_profile(arn), current_time()).expect("credentials");
        assert_eq!(credentials.region, expected, "{arn}");
        assert_eq!(credentials.profile_arn.as_deref(), Some(arn));
    }
}

#[test]
fn an_unreadable_kiro_profile_is_ignored() {
    let rows = json!([
        kiro_token("kirocli:odic:token", json!({"access_token": "t"})),
        {"key": "api.codewhisperer.profile", "value": "not json"},
    ]);
    let credentials =
        parse_kiro_credentials(&rows.to_string(), current_time()).expect("credentials");
    assert_eq!(credentials.profile_arn, None);
    assert_eq!(credentials.region, "us-east-1");
}

#[test]
fn kiro_sign_ins_without_a_token_ask_the_user() {
    for rows in [
        "   \n",
        "[]",
        r#"[{"key": "api.codewhisperer.profile", "value": "{}"}]"#,
    ] {
        assert!(
            matches!(
                parse_kiro_credentials(rows, current_time()),
                Err(UsageError::NeedsUser(_))
            ),
            "{rows:?}"
        );
    }
}

#[test]
fn malformed_kiro_rows_fail() {
    assert!(matches!(
        parse_kiro_credentials("not json", current_time()),
        Err(UsageError::Failed(_))
    ));
    let bad_token = json!([{"key": "kirocli:odic:token", "value": "{"}]);
    assert!(matches!(
        parse_kiro_credentials(&bad_token.to_string(), current_time()),
        Err(UsageError::Failed(_))
    ));
}

#[test]
fn kiro_tokens_with_unreadable_expiry_are_kept() {
    let rows = json!([kiro_token(
        "kirocli:odic:token",
        json!({"access_token": "t", "expires_at": "soon"})
    )]);
    assert!(parse_kiro_credentials(&rows.to_string(), current_time()).is_ok());
}

#[test]
fn kiro_endpoints_follow_the_region() {
    for (region, expected) in [
        (
            "us-east-1",
            "https://codewhisperer.us-east-1.amazonaws.com/",
        ),
        ("eu-central-1", "https://q.eu-central-1.amazonaws.com/"),
        ("us-west-2", "https://q.us-west-2.amazonaws.com/"),
    ] {
        assert_eq!(kiro_endpoint(region), expected);
    }
}

#[test]
fn kiro_usage_without_a_breakdown_only_names_the_plan() {
    let report = parse_kiro_usage(
        &json!({"subscriptionInfo": {"subscriptionTitle": "KIRO FREE"}}).to_string(),
    )
    .expect("a report");
    assert_eq!(report.plan.as_deref(), Some("KIRO FREE"));
    assert!(report.windows.is_empty());
    assert_eq!(report.credits, None);
}

#[test]
fn kiro_usage_falls_back_to_the_first_breakdown() {
    let report = parse_kiro_usage(
        &json!({"usageBreakdownList": [
            {"resourceType": "AGENTIC_REQUEST", "currentUsage": 25, "usageLimit": 50,
             "nextDateReset": 1_767_225_600}
        ]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Monthly".to_string(), 50.)]);
    assert_eq!(report.credits.as_deref(), Some("25.0 of 50 credits"));
    assert_eq!(
        report.windows[0].resets_at,
        Utc.timestamp_opt(1_767_225_600, 0).single()
    );
}

#[test]
fn kiro_usage_without_a_limit_has_no_window() {
    for entry in [
        json!({"resourceType": "CREDIT", "currentUsage": 5, "usageLimit": 0}),
        json!({"resourceType": "CREDIT", "currentUsage": 5}),
        json!({"resourceType": "CREDIT", "currentUsage": 5, "usageLimit": -1}),
    ] {
        let report = parse_kiro_usage(&json!({ "usageBreakdownList": [entry] }).to_string())
            .expect("a report");
        assert!(report.windows.is_empty(), "{entry}");
        assert_eq!(report.credits, None);
    }
}

#[test]
fn kiro_overages_beyond_the_usage_count_as_nothing_used() {
    let report = parse_kiro_usage(
        &json!({"usageBreakdownList": [{"resourceType": "CREDIT", "currentUsage": 5,
            "currentOverages": 8, "usageLimit": 100, "displayNamePlural": "Vibe Requests"}]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Monthly".to_string(), 0.)]);
    assert_eq!(
        report.credits.as_deref(),
        Some("0.0 of 100 vibe requests, 8.0 over")
    );
}

#[test]
fn malformed_kiro_usage_is_an_error() {
    assert!(parse_kiro_usage("").is_err());
    assert!(parse_kiro_usage("nope").is_err());
}

#[test]
fn omp_usage_computes_the_share_from_used_and_limit() {
    let report = parse_omp_usage(
        &json!({"reports": [{"limits": [
            {"amount": {"used": 30, "limit": 120}},
            {"amount": {"used": 1, "limit": 0}},
            {"label": "daily", "amount": {"usedFraction": 0.5}},
            {"window": {"label": "5h", "resetsAt": 1_767_225_600_000i64},
             "amount": {"usedFraction": 0.1}},
            {"label": "no amount"}
        ]}]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(
        percent(&report),
        [
            ("provider limit".to_string(), 25.),
            ("provider daily".to_string(), 50.),
            ("provider 5h".to_string(), 10.),
        ]
    );
    assert_eq!(
        report.windows[2].resets_at,
        Utc.timestamp_millis_opt(1_767_225_600_000).single()
    );
}

#[test]
fn omp_credits_come_from_credit_limits_even_without_a_share() {
    let report = parse_omp_usage(
        &json!({"reports": [{"provider": "zai", "limits": [
            {"amount": {"unit": "credits", "remaining": 41.6}}
        ]}]})
        .to_string(),
    )
    .expect("a report");
    assert!(report.windows.is_empty());
    assert_eq!(report.credits.as_deref(), Some("42 zai credits left"));
}

#[test]
fn empty_or_malformed_omp_usage() {
    for output in [
        "{}",
        r#"{"reports": []}"#,
        r#"{"reports": [{}]}"#,
        r#"{"reports": 3}"#,
    ] {
        let report = parse_omp_usage(output).expect("a report");
        assert!(report.windows.is_empty(), "{output}");
        assert_eq!(report.credits, None);
    }
    assert!(parse_omp_usage("").is_err());
    assert!(parse_omp_usage("Usage: omp [options]").is_err());
}

#[test]
fn normalized_values_are_trimmed_lowercase_text() {
    assert_eq!(normalized(None), None);
    assert_eq!(normalized(Some(&json!(5))), None);
    assert_eq!(normalized(Some(&json!(null))), None);
    assert_eq!(normalized(Some(&json!("   "))), None);
    assert_eq!(
        normalized(Some(&json!("  GPT-5.1 Codex "))).as_deref(),
        Some("gpt-5.1 codex")
    );
    assert_eq!(normalized(Some(&json!("ÄPFEL"))).as_deref(), Some("äpfel"));
}

#[test]
fn window_classes_come_from_the_id_then_the_length() {
    const HOUR: f64 = 3_600_000.;
    for (window_id, duration_ms, monthly_provider, expected) in [
        (Some("5h"), None, false, Some(WindowClass::FiveHour)),
        (Some("7d"), Some(HOUR), false, Some(WindowClass::SevenDay)),
        (Some("daily"), None, false, Some(WindowClass::Daily)),
        (Some("24h"), None, false, Some(WindowClass::Daily)),
        (Some("1d"), None, false, Some(WindowClass::Daily)),
        (None, Some(5. * HOUR), false, Some(WindowClass::FiveHour)),
        (
            None,
            Some(5. * HOUR + 60_000.),
            false,
            Some(WindowClass::FiveHour),
        ),
        (None, Some(5. * HOUR + 60_001.), false, None),
        (
            None,
            Some(24. * HOUR - 30_000.),
            false,
            Some(WindowClass::Daily),
        ),
        (None, Some(168. * HOUR), false, Some(WindowClass::SevenDay)),
        (Some("monthly"), None, true, Some(WindowClass::Monthly)),
        (Some("30d"), None, true, Some(WindowClass::Monthly)),
        (Some("monthly"), None, false, None),
        (Some("5H"), None, false, None),
        (Some("weekly"), None, false, None),
        (None, None, true, None),
    ] {
        assert_eq!(
            window_class(window_id, duration_ms, monthly_provider),
            expected,
            "{window_id:?} {duration_ms:?} {monthly_provider}"
        );
    }
}

#[test]
fn window_classes_are_labelled_like_omp() {
    assert_eq!(
        [
            WindowClass::FiveHour,
            WindowClass::Daily,
            WindowClass::SevenDay,
            WindowClass::Monthly
        ]
        .map(WindowClass::label),
        ["5h", "1d", "7d", "mo"]
    );
}

#[test]
fn cursors_own_monthly_rails_come_first() {
    for (limit_id, expected) in [
        (Some("cursor:usd:individual-auto"), 0),
        (Some("cursor:usd:individual-plan"), 1),
        (Some("cursor:usd:individual-overall"), 1),
        (Some("cursor:usd:individual-api"), 2),
        (Some("cursor:usd:team-auto"), 3),
        (Some(""), 3),
        (None, 3),
    ] {
        assert_eq!(cursor_monthly_priority(limit_id), expected, "{limit_id:?}");
    }
}

fn windows_used(percents: &[f32]) -> Vec<UsageWindow> {
    percents
        .iter()
        .enumerate()
        .map(|(index, used_percent)| UsageWindow {
            label: format!("w{index}").into(),
            used_percent: *used_percent,
            resets_at: None,
        })
        .collect()
}

fn labels(windows: &[UsageWindow]) -> Vec<String> {
    windows
        .iter()
        .map(|window| window.label.to_string())
        .collect()
}

#[test]
fn a_few_windows_are_all_kept() {
    assert!(keep_most_used(Vec::new()).is_empty());
    assert_eq!(
        labels(&keep_most_used(windows_used(&[1., 2., 3., 4.]))),
        ["w0", "w1", "w2", "w3"]
    );
}

#[test]
fn the_most_used_windows_are_kept_in_their_order() {
    assert_eq!(
        labels(&keep_most_used(windows_used(&[
            10., 90., 5., 50., 70., 60.
        ]))),
        ["w1", "w3", "w4", "w5"]
    );
}

#[test]
fn ties_at_the_cut_keep_the_earlier_windows() {
    assert_eq!(
        labels(&keep_most_used(windows_used(&[
            20., 20., 20., 20., 20., 99.
        ]))),
        ["w0", "w1", "w2", "w5"]
    );
}

#[test]
fn reset_credits_need_a_banked_reset() {
    let now = at("2026-12-19T16:00:00Z").expect("a time");
    for credits in [
        json!({}),
        json!({"availableCount": 0}),
        json!({"availableCount": -2}),
        json!({"availableCount": "3"}),
    ] {
        assert_eq!(reset_credits_text(&credits, now), None, "{credits}");
    }
    assert_eq!(
        reset_credits_text(&json!({"availableCount": 2}), now).as_deref(),
        Some("✦ 2")
    );
}

#[test]
fn reset_credits_show_how_many_can_be_used() {
    let now = at("2026-12-19T16:00:00Z").expect("a time");
    assert_eq!(
        reset_credits_text(&json!({"availableCount": 3, "redeemableCount": 1}), now).as_deref(),
        Some("✦ 3 (1 usable)")
    );
    assert_eq!(
        reset_credits_text(&json!({"availableCount": 3, "redeemableCount": 3}), now).as_deref(),
        Some("✦ 3")
    );
}

#[test]
fn reset_credits_show_the_soonest_expiry_in_whole_hours() {
    let now = at("2026-12-19T16:00:00Z").expect("a time");
    let credits = |expiries: &[&str]| {
        let credits = expiries
            .iter()
            .map(|expiry| json!({ "expiresAt": expiry }))
            .collect::<Vec<_>>();
        reset_credits_text(&json!({"availableCount": 1, "credits": credits}), now)
            .map(|text| text.to_string())
    };
    assert_eq!(
        credits(&["2026-12-21T22:00:00Z", "2026-12-19T17:30:00Z"]).as_deref(),
        Some("✦ 1 exp 2h")
    );
    assert_eq!(
        credits(&["2026-12-19T16:00:01Z"]).as_deref(),
        Some("✦ 1 exp 1h")
    );
    assert_eq!(
        credits(&["2026-12-20T22:00:00Z"]).as_deref(),
        Some("✦ 1 exp 1d 6h")
    );
    assert_eq!(
        credits(&["2026-12-18T16:00:00Z", "2026-12-19T16:00:00Z"]).as_deref(),
        Some("✦ 1 expired")
    );
    assert_eq!(
        credits(&["2026-12-18T16:00:00Z", "2026-12-22T16:00:00Z"]).as_deref(),
        Some("✦ 1 exp 3d")
    );
    assert_eq!(credits(&["whenever"]).as_deref(), Some("✦ 1"));
}

#[test]
fn quota_text_counts_daily_resets_in_minutes() {
    let now = at("2026-12-19T16:00:00Z").expect("a time");
    let window = |label: &str, used_percent: f32, resets_at: Option<DateTime<Utc>>| UsageWindow {
        label: label.to_string().into(),
        used_percent,
        resets_at,
    };
    assert_eq!(
        quota_text(
            &window("1d", 20., Some(now + chrono::Duration::minutes(90))),
            now
        ),
        "1d 20% (1h 30m)"
    );
    assert_eq!(
        quota_text(
            &window("5h", 0.4, Some(now - chrono::Duration::hours(1))),
            now
        ),
        "5h 0% (0m)",
        "a reset in the past reads as now"
    );
    assert_eq!(
        quota_text(&window("Monthly", 99.9, None), now),
        "mo 99%",
        "monthly shares round down like omp's"
    );
    assert_eq!(
        quota_text(
            &window("Weekly Opus", 50.5, Some(now + chrono::Duration::hours(30))),
            now
        ),
        "Weekly Opus 51% (1d 6h)"
    );
    assert_eq!(quota_text(&window("7d", 100., None), now), "7d 100%");
}

#[test]
fn the_kiro_database_follows_the_data_home() {
    let mut environment = environment(false);
    let default = if cfg!(target_os = "macos") {
        "/home/dev/Library/Application Support/kiro-cli/data.sqlite3"
    } else {
        "/home/dev/.local/share/kiro-cli/data.sqlite3"
    };
    assert_eq!(kiro_database(&environment), PathBuf::from(default));
    environment.data_home = Some(PathBuf::from("/data"));
    let custom = if cfg!(target_os = "macos") {
        default
    } else {
        "/data/kiro-cli/data.sqlite3"
    };
    assert_eq!(kiro_database(&environment), PathBuf::from(custom));
}

fn read_span(text: &str, units: &[(char, i64)]) -> Option<i64> {
    text.split(' ')
        .map(|part| {
            let unit = part.chars().last()?;
            let value: i64 = part.get(..part.len() - unit.len_utf8())?.parse().ok()?;
            let scale = units.iter().find(|(name, _)| *name == unit)?.1;
            Some(value * scale)
        })
        .sum()
}

proptest::proptest! {
    #[test]
    fn minute_spans_read_back_as_their_minutes(minutes in 0i64..10_000_000) {
        proptest::prop_assert_eq!(
            read_span(&minute_span(minutes), &[('h', 60), ('m', 1)]),
            Some(minutes)
        );
    }

    #[test]
    fn hour_spans_read_back_as_their_hours(hours in 0i64..10_000_000) {
        proptest::prop_assert_eq!(
            read_span(&hour_span(hours), &[('d', 24), ('h', 1)]),
            Some(hours)
        );
    }

    #[test]
    fn every_window_length_has_a_short_label(seconds in proptest::option::of(proptest::num::i64::ANY)) {
        let label = window_label(seconds);
        proptest::prop_assert!(!label.is_empty() && !label.contains(' '), "{}", label);
    }

    #[test]
    fn at_most_four_windows_are_kept_and_none_less_used_than_one_dropped(
        percents in proptest::collection::vec(0f32..=100., 0..10),
    ) {
        let windows = windows_used(&percents);
        let kept = keep_most_used(windows.clone());
        proptest::prop_assert_eq!(kept.len(), percents.len().min(MAX_WINDOWS));
        let kept_labels = labels(&kept);
        let mut original_order = labels(&windows);
        original_order.retain(|label| kept_labels.contains(label));
        proptest::prop_assert_eq!(&kept_labels, &original_order, "kept windows keep their order");
        let least_kept = kept
            .iter()
            .map(|window| window.used_percent)
            .fold(f32::INFINITY, f32::min);
        for window in &windows {
            if !kept_labels.contains(&window.label.to_string()) {
                proptest::prop_assert!(window.used_percent <= least_kept, "{:?}", percents);
            }
        }
    }

    #[test]
    fn parsers_never_panic_on_any_text(text in "\\PC{0,200}") {
        parse_claude_usage(&text).ok();
        parse_codex_usage(&text).ok();
        parse_kiro_usage(&text).ok();
        parse_omp_usage(&text).ok();
        parse_claude_credentials(&text).ok();
        parse_codex_credentials(&text).ok();
        parse_kiro_credentials(&text, current_time()).ok();
        jwt_claims(&text);
    }

    #[test]
    fn kiro_shares_are_never_negative(
        usage in -1e9f64..1e9,
        overages in -1e9f64..1e9,
        limit in 0.001f64..1e9,
    ) {
        let report = parse_kiro_usage(
            &json!({"usageBreakdownList": [{"resourceType": "CREDIT", "currentUsage": usage,
                "currentOverages": overages, "usageLimit": limit}]})
            .to_string(),
        )
        .expect("a report");
        proptest::prop_assert_eq!(report.windows.len(), 1);
        proptest::prop_assert!(report.windows[0].used_percent >= 0.);
        proptest::prop_assert!(report.credits.is_some());
    }

    #[test]
    fn codex_windows_keep_the_reported_share(
        used in 0f64..=100.,
        seconds in 1i64..10_000_000,
        reset in proptest::option::of(0i64..4_000_000_000),
    ) {
        let report = parse_codex_usage(
            &json!({"rate_limit": {"primary_window": {"used_percent": used,
                "limit_window_seconds": seconds, "reset_at": reset}}})
            .to_string(),
        )
        .expect("a report");
        proptest::prop_assert_eq!(report.windows.len(), 1);
        proptest::prop_assert_eq!(report.windows[0].used_percent, used as f32);
        proptest::prop_assert_eq!(report.windows[0].label.to_string(), window_label(Some(seconds)));
        proptest::prop_assert_eq!(
            report.windows[0].resets_at,
            reset.and_then(|seconds| Utc.timestamp_opt(seconds, 0).single())
        );
    }

    #[test]
    fn quota_text_starts_with_the_window_and_a_whole_percent(
        label in proptest::sample::select(vec!["5h", "1d", "7d", "Weekly", "Monthly", "Opus"]),
        used in 0f32..=150.,
        minutes in proptest::option::of(-100_000i64..100_000),
    ) {
        let now = current_time();
        let window = UsageWindow {
            label: label.into(),
            used_percent: used,
            resets_at: minutes.map(|minutes| now + chrono::Duration::minutes(minutes)),
        };
        let text = quota_text(&window, now);
        let mut parts = text.split(' ');
        let shown_label = parts.next().unwrap_or_default();
        let expected_label = match label {
            "Weekly" => "7d",
            "Monthly" => "mo",
            other => other,
        };
        proptest::prop_assert_eq!(shown_label, expected_label);
        let percent = parts.next().and_then(|part| part.strip_suffix('%'));
        proptest::prop_assert!(percent.is_some_and(|percent| percent.parse::<u32>().is_ok()), "{}", text);
        proptest::prop_assert_eq!(text.ends_with(')'), minutes.is_some());
    }

    #[test]
    fn reset_credits_count_whole_resets(available in -10f64..1_000., redeemable in proptest::option::of(-10f64..1_000.)) {
        let text = reset_credits_text(
            &json!({"availableCount": available, "redeemableCount": redeemable}),
            current_time(),
        );
        let banked = available.max(0.) as u64;
        match text {
            None => proptest::prop_assert_eq!(banked, 0),
            Some(text) => {
                let expected = format!("✦ {banked}");
                proptest::prop_assert!(text.starts_with(&expected), "{}", text);
            }
        }
    }
}

#[test]
fn claude_usage_reads_weekly_sonnet_window() {
    let report = parse_claude_usage(
        &json!({"seven_day_sonnet": {"utilization": 33.0, "resets_at": null}}).to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Weekly Sonnet".to_string(), 33.)]);
}

#[test]
fn claude_usage_skips_non_object_windows() {
    let report = parse_claude_usage(
        &json!({"five_hour": [], "seven_day": "x", "seven_day_opus": 12}).to_string(),
    )
    .expect("a report");
    assert!(report.windows.is_empty());
}

#[test]
fn claude_usage_skips_non_numeric_percent() {
    let report = parse_claude_usage(
        &json!({"five_hour": {"utilization": "42"}, "seven_day": {"utilization": null}})
            .to_string(),
    )
    .expect("a report");
    assert!(report.windows.is_empty());
}

#[test]
fn claude_usage_scoped_limit_missing_model_name_uses_model() {
    let report = parse_claude_usage(
        &json!({"limits": [{"kind": "weekly_scoped", "percent": 5, "scope": {}}]}).to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Weekly model".to_string(), 5.)]);
}

#[test]
fn claude_usage_scoped_limit_skips_other_kinds() {
    let report = parse_claude_usage(
        &json!({"limits": [
            {"kind": "monthly", "percent": 10},
            {"kind": "weekly_scoped", "percent": "x"},
            {"kind": "weekly_scoped", "percent": 20, "scope": {"model": {"display_name": "Opus"}}}
        ]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Weekly Opus".to_string(), 20.)]);
}

#[test]
fn claude_usage_limits_windows_to_four_most_used() {
    let report = parse_claude_usage(
        &json!({
            "five_hour": {"utilization": 10},
            "seven_day": {"utilization": 50},
            "seven_day_opus": {"utilization": 80},
            "seven_day_sonnet": {"utilization": 40},
            "limits": [{"kind": "weekly_scoped", "percent": 90, "scope": {"model": {"display_name": "Top"}}}]
        })
        .to_string(),
    )
    .expect("a report");
    assert_eq!(report.windows.len(), 4);
    assert!(
        percent(&report)
            .iter()
            .any(|(label, used)| label == "Weekly Top" && *used == 90.)
    );
    assert!(!percent(&report).iter().any(|(label, _)| label == "5h"));
}

#[test]
fn claude_extra_usage_spend_without_limit_shows_used() {
    let usage = json!({"spend": {"enabled": true, "used": {"amount_minor": 99, "exponent": 2, "currency": "CAD"}}});
    assert_eq!(
        claude_extra_usage(&usage).as_deref(),
        Some("Extra usage 0.99 CAD")
    );
}

#[test]
fn claude_extra_usage_spend_exponent_zero_keeps_whole_units() {
    let usage = json!({"spend": {"enabled": true, "used": {"amount_minor": 7, "exponent": 0}}});
    assert_eq!(
        claude_extra_usage(&usage).as_deref(),
        Some("Extra usage 7.00 USD")
    );
}

#[test]
fn claude_extra_usage_extra_without_limit_shows_used() {
    let usage = json!({"extra_usage": {"is_enabled": true, "used_credits": 250}});
    assert_eq!(
        claude_extra_usage(&usage).as_deref(),
        Some("Extra usage 2.50 USD")
    );
}

#[test]
fn claude_extra_usage_extra_decimal_places_zero() {
    let usage = json!({"extra_usage": {"is_enabled": true, "used_credits": 5, "decimal_places": 0, "currency": "EUR"}});
    assert_eq!(
        claude_extra_usage(&usage).as_deref(),
        Some("Extra usage 5.00 EUR")
    );
}

#[test]
fn claude_extra_usage_spend_missing_used_is_none() {
    assert_eq!(
        claude_extra_usage(&json!({"spend": {"enabled": true}})),
        None
    );
}

#[test]
fn claude_extra_usage_extra_missing_used_is_none() {
    assert_eq!(
        claude_extra_usage(&json!({"extra_usage": {"is_enabled": true, "used_credits": "x"}})),
        None
    );
}

#[test]
fn claude_credentials_out_of_range_expiry_is_ignored() {
    let credentials = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "expiresAt": i64::MAX}}).to_string(),
    )
    .expect("credentials");
    assert_eq!(credentials.expires_at, None);
}

#[test]
fn claude_credentials_require_access_token() {
    assert!(matches!(
        parse_claude_credentials(&json!({"claudeAiOauth": {}}).to_string()),
        Err(UsageError::Failed(_))
    ));
}

#[test]
fn claude_credentials_profile_scope_only_is_trusted() {
    let credentials = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "scopes": ["user:profile"]}}).to_string(),
    )
    .expect("credentials");
    assert_eq!(credentials.access_token, "t");
}

#[test]
fn claude_credentials_empty_scopes_are_trusted() {
    let credentials = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "scopes": []}}).to_string(),
    )
    .expect("credentials");
    assert_eq!(credentials.access_token, "t");
}

#[test]
fn claude_credentials_profile_with_other_scopes_is_trusted() {
    let credentials = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "scopes": ["user:inference", "user:profile", "extra"]}})
            .to_string(),
    )
    .expect("credentials");
    assert_eq!(credentials.access_token, "t");
}

#[test]
fn claude_credentials_lowercase_subscription_is_capitalized() {
    let credentials = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "subscriptionType": "max"}}).to_string(),
    )
    .expect("credentials");
    assert_eq!(credentials.plan.as_deref(), Some("Max"));
}

#[test]
fn claude_credentials_uppercase_subscription_keeps_rest() {
    let credentials = parse_claude_credentials(
        &json!({"claudeAiOauth": {"accessToken": "t", "subscriptionType": "MAX pro"}}).to_string(),
    )
    .expect("credentials");
    assert_eq!(credentials.plan.as_deref(), Some("MAX pro"));
}

#[test]
fn codex_usage_reads_primary_only() {
    let report = parse_codex_usage(
        &json!({"rate_limit": {"primary_window": {"used_percent": 42, "limit_window_seconds": 3600}}})
            .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("1h".to_string(), 42.)]);
}

#[test]
fn codex_usage_reads_secondary_only() {
    let report = parse_codex_usage(
        &json!({"rate_limit": {"secondary_window": {"used_percent": 12, "limit_window_seconds": 604800}}})
            .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Weekly".to_string(), 12.)]);
}

#[test]
fn codex_usage_ignores_additional_limits_without_rate_limit() {
    let report = parse_codex_usage(
        &json!({"additional_rate_limits": [{"limit_name": "Spark"}]}).to_string(),
    )
    .expect("a report");
    assert!(report.windows.is_empty());
}

#[test]
fn codex_usage_names_additional_limit() {
    let report = parse_codex_usage(
        &json!({"additional_rate_limits": [{"limit_name": "Spark", "rate_limit": {
            "primary_window": {"used_percent": 7, "limit_window_seconds": 86400}}}]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Spark 1d".to_string(), 7.)]);
}

#[test]
fn codex_usage_skips_non_numeric_used_percent() {
    let report = parse_codex_usage(
        &json!({"rate_limit": {"primary_window": {"used_percent": "15"}}}).to_string(),
    )
    .expect("a report");
    assert!(report.windows.is_empty());
}

#[test]
fn codex_usage_capitalizes_lowercase_plan() {
    let report = parse_codex_usage(&json!({"plan_type": "team"}).to_string()).expect("a report");
    assert_eq!(report.plan.as_deref(), Some("Team"));
}

#[test]
fn codex_credentials_null_tokens_ask_the_user() {
    assert!(matches!(
        parse_codex_credentials(&json!({"tokens": null}).to_string()),
        Err(UsageError::NeedsUser(_))
    ));
}

#[test]
fn codex_credentials_missing_access_token_fail() {
    assert!(matches!(
        parse_codex_credentials(&json!({"tokens": {"account_id": "a"}}).to_string()),
        Err(UsageError::Failed(_))
    ));
}

#[test]
fn codex_credentials_non_string_account_id_fail() {
    assert!(matches!(
        parse_codex_credentials(
            &json!({"tokens": {"access_token": "a", "account_id": 42}}).to_string()
        ),
        Err(UsageError::Failed(_))
    ));
}

#[test]
fn window_label_604799_seconds_rounds_down_to_hours() {
    assert_eq!(window_label(Some(604_799)), "167h");
}

#[test]
fn window_label_86400_is_one_day() {
    assert_eq!(window_label(Some(86_400)), "1d");
}

#[test]
fn window_label_3600_is_one_hour() {
    assert_eq!(window_label(Some(3_600)), "1h");
}

#[test]
fn window_label_negative_is_one_minute() {
    assert_eq!(window_label(Some(-10)), "1m");
}

#[test]
fn kiro_usage_top_level_reset_is_used_when_entry_lacks_one() {
    let report = parse_kiro_usage(
        &json!({
            "nextDateReset": 1_767_225_600,
            "usageBreakdownList": [{"resourceType": "CREDIT", "currentUsage": 5, "usageLimit": 10}]
        })
        .to_string(),
    )
    .expect("a report");
    assert_eq!(
        report.windows[0].resets_at,
        Utc.timestamp_opt(1_767_225_600, 0).single()
    );
}

#[test]
fn kiro_usage_precision_fields_win_over_plain_fields() {
    let report = parse_kiro_usage(
        &json!({"usageBreakdownList": [{"resourceType": "CREDIT",
            "currentUsage": 99, "currentUsageWithPrecision": 25.0,
            "usageLimit": 1, "usageLimitWithPrecision": 100.0,
            "displayNamePlural": "Credits"}]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Monthly".to_string(), 25.)]);
    assert_eq!(report.credits.as_deref(), Some("25.0 of 100 credits"));
}

#[test]
fn kiro_usage_credit_unit_is_lowercased() {
    let report = parse_kiro_usage(
        &json!({"usageBreakdownList": [{"resourceType": "CREDIT",
            "currentUsage": 2, "usageLimit": 10, "displayNamePlural": "Vibe Credits"}]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(report.credits.as_deref(), Some("2.0 of 10 vibe credits"));
}

#[test]
fn kiro_usage_chooses_credit_breakdown_over_agentic_requests() {
    let report = parse_kiro_usage(
        &json!({"usageBreakdownList": [
            {"resourceType": "AGENTIC_REQUEST", "currentUsage": 1, "usageLimit": 2},
            {"resourceType": "CREDIT", "currentUsage": 5, "usageLimit": 10}
        ]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Monthly".to_string(), 50.)]);
}

#[test]
fn kiro_usage_agentic_entry_with_limit_is_used_when_alone() {
    let report = parse_kiro_usage(
        &json!({"usageBreakdownList": [{"resourceType": "AGENTIC_REQUEST",
            "currentUsage": 1, "usageLimit": 4}]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("Monthly".to_string(), 25.)]);
    assert_eq!(report.credits.as_deref(), Some("1.0 of 4 credits"));
}

#[test]
fn kiro_usage_empty_list_has_no_windows() {
    let report =
        parse_kiro_usage(&json!({"usageBreakdownList": []}).to_string()).expect("a report");
    assert!(report.windows.is_empty());
    assert_eq!(report.credits, None);
}

#[test]
fn kiro_endpoint_uses_q_for_non_default_region() {
    assert_eq!(
        kiro_endpoint("ap-south-1"),
        "https://q.ap-south-1.amazonaws.com/"
    );
}

#[test]
fn kiro_endpoint_with_empty_region_uses_q_host() {
    assert_eq!(kiro_endpoint(""), "https://q..amazonaws.com/");
}

#[test]
fn omp_usage_defaults_provider_name() {
    let report = parse_omp_usage(
        &json!({"reports": [{"limits": [{"label": "daily", "amount": {"usedFraction": 0.5}}]}]})
            .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("provider daily".to_string(), 50.)]);
}

#[test]
fn omp_usage_window_label_falls_back_to_limit_label() {
    let report = parse_omp_usage(
        &json!({"reports": [{"provider": "p", "limits": [
            {"label": "custom", "amount": {"usedFraction": 0.1}}
        ]}]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(percent(&report), [("p custom".to_string(), 10.)]);
}

#[test]
fn omp_usage_resets_at_is_milliseconds() {
    let report = parse_omp_usage(
        &json!({"reports": [{"provider": "p", "limits": [
            {"window": {"label": "5h", "resetsAt": 1_767_225_600_000i64},
             "amount": {"usedFraction": 0.2}}
        ]}]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(
        report.windows[0].resets_at,
        Utc.timestamp_millis_opt(1_767_225_600_000).single()
    );
}

#[test]
fn omp_usage_negative_limit_fraction_is_ignored() {
    let report = parse_omp_usage(
        &json!({"reports": [{"limits": [{"amount": {"used": 1, "limit": -1}}]}]}).to_string(),
    )
    .expect("a report");
    assert!(report.windows.is_empty());
}

#[test]
fn omp_usage_later_credits_report_wins() {
    let report = parse_omp_usage(
        &json!({"reports": [
            {"provider": "first", "limits": [{"amount": {"unit": "credits", "remaining": 5}}]},
            {"provider": "second", "limits": [{"amount": {"unit": "credits", "remaining": 9}}]}
        ]})
        .to_string(),
    )
    .expect("a report");
    assert_eq!(report.credits.as_deref(), Some("9 second credits left"));
}

#[test]
fn omp_usage_credits_do_not_create_windows() {
    let report = parse_omp_usage(
        &json!({"reports": [{"provider": "p", "limits": [{"amount": {"unit": "credits", "remaining": 2}}]}]})
            .to_string(),
    )
    .expect("a report");
    assert!(report.windows.is_empty());
    assert_eq!(report.credits.as_deref(), Some("2 p credits left"));
}

#[test]
fn omp_quota_returns_none_for_non_array_reports() {
    let now = current_time();
    assert_eq!(omp_quota(&json!({"reports": []}), "p", "m", now), None);
    assert_eq!(omp_quota(&json!(null), "p", "m", now), None);
    assert_eq!(omp_quota(&json!("text"), "p", "m", now), None);
}

#[test]
fn omp_quota_ignores_reports_of_other_providers() {
    let now = current_time();
    let reports = json!([{"provider": "other", "limits": [
        {"scope": {"provider": "other", "windowId": "5h"}, "amount": {"usedFraction": 0.5}}
    ]}]);
    assert_eq!(omp_quota(&reports, "wanted", "m", now), None);
}

#[test]
fn omp_quota_requires_scope_and_fraction() {
    let now = current_time();
    let reports = json!([{"provider": "p", "limits": [
        {"amount": {"usedFraction": 0.5}},
        {"scope": {"provider": "p", "windowId": "5h"}}
    ]}]);
    assert_eq!(omp_quota(&reports, "p", "m", now), None);
}

#[test]
fn omp_quota_prefers_exact_model_scope_over_provider_wide() {
    let now = current_time();
    let reports = json!([{"provider": "p", "limits": [
        {"scope": {"provider": "p", "windowId": "5h"}, "amount": {"usedFraction": 0.1}},
        {"scope": {"provider": "p", "windowId": "5h", "modelId": "m"}, "amount": {"usedFraction": 0.7}}
    ]}]);
    let quota = omp_quota(&reports, "p", "m", now).expect("quota");
    assert_eq!(
        quota
            .windows
            .iter()
            .map(|w| w.used_percent)
            .collect::<Vec<_>>(),
        [70.]
    );
}

#[test]
fn omp_quota_derives_window_class_from_duration() {
    let now = current_time();
    let reports = json!([{"provider": "p", "limits": [
        {"scope": {"provider": "p", "windowId": "custom"},
         "window": {"durationMs": 18_000_000.0},
         "amount": {"usedFraction": 0.3}}
    ]}]);
    let quota = omp_quota(&reports, "p", "m", now).expect("quota");
    assert_eq!(quota.windows[0].label.as_ref(), "5h");
}

#[test]
fn omp_quota_scope_tier_wins_over_plan() {
    let now = current_time();
    let reports = json!([{"provider": "p", "metadata": {"subscriptionPlan": "max"}, "limits": [
        {"scope": {"provider": "p", "windowId": "5h", "tier": "pro"}, "amount": {"usedFraction": 0.2}}
    ]}]);
    let quota = omp_quota(&reports, "p", "m", now).expect("quota");
    assert_eq!(quota.plan.as_deref(), Some("pro"));
}

#[test]
fn omp_quota_monthly_window_requires_monthly_provider() {
    let now = current_time();
    let reports = json!([{"provider": "p", "limits": [
        {"scope": {"provider": "p", "windowId": "monthly"}, "amount": {"usedFraction": 0.4}}
    ]}]);
    assert_eq!(omp_quota(&reports, "p", "m", now), None);
    let reports = json!([{"provider": "cursor", "limits": [
        {"scope": {"provider": "cursor", "windowId": "monthly"}, "amount": {"usedFraction": 0.4}}
    ]}]);
    let quota = omp_quota(&reports, "cursor", "m", now).expect("quota");
    assert_eq!(quota.windows[0].label.as_ref(), "mo");
}

#[test]
fn omp_quota_cursor_monthly_prefers_dashboard_rail() {
    let now = current_time();
    let reports = json!([{"provider": "cursor", "limits": [
        {"id": "cursor:usd:team-auto", "scope": {"provider": "cursor", "windowId": "monthly"},
         "amount": {"usedFraction": 0.9}},
        {"id": "cursor:usd:individual-auto", "scope": {"provider": "cursor", "windowId": "monthly"},
         "amount": {"usedFraction": 0.2}}
    ]}]);
    let quota = omp_quota(&reports, "cursor", "m", now).expect("quota");
    assert_eq!(quota.windows.len(), 1);
    assert_eq!(quota.windows[0].used_percent, 20.);
}

#[test]
fn omp_quota_keeps_first_window_of_each_class() {
    let now = current_time();
    let reports = json!([{"provider": "p", "limits": [
        {"scope": {"provider": "p", "windowId": "5h"}, "amount": {"usedFraction": 0.1}},
        {"scope": {"provider": "p", "windowId": "5h"}, "amount": {"usedFraction": 0.9}}
    ]}]);
    let quota = omp_quota(&reports, "p", "m", now).expect("quota");
    assert_eq!(quota.windows.len(), 1);
    assert_eq!(quota.windows[0].used_percent, 10.);
}

#[test]
fn omp_quota_skips_unknown_window_classes() {
    let now = current_time();
    let reports = json!([{"provider": "p", "limits": [
        {"scope": {"provider": "p", "windowId": "forever"}, "amount": {"usedFraction": 0.5}}
    ]}]);
    assert_eq!(omp_quota(&reports, "p", "m", now), None);
}

#[test]
fn omp_quota_reset_credits_alone_still_report() {
    let now = current_time();
    let reports = json!([{"provider": "p", "limits": [], "resetCredits": {"availableCount": 2}}]);
    let quota = omp_quota(&reports, "p", "m", now).expect("quota");
    assert!(quota.windows.is_empty());
    assert_eq!(quota.credits.as_deref(), Some("✦ 2"));
}

#[test]
fn omp_quota_multiple_reset_reports_omit_credits() {
    let now = current_time();
    let reports = json!([
        {"provider": "p", "resetCredits": {"availableCount": 2}},
        {"provider": "p", "resetCredits": {"availableCount": 3}}
    ]);
    assert_eq!(omp_quota(&reports, "p", "m", now), None);
}

#[test]
fn omp_quota_compares_model_ids_without_case() {
    let now = current_time();
    let reports = json!([{"provider": "p", "limits": [
        {"scope": {"provider": "p", "windowId": "5h", "modelId": "GPT-5"},
         "amount": {"usedFraction": 0.25}}
    ]}]);
    let quota = omp_quota(&reports, "p", "gpt-5", now).expect("quota");
    assert_eq!(quota.windows[0].used_percent, 25.);
}

#[test]
fn quota_text_maps_weekly_label_to_7d() {
    let now = current_time();
    let window = UsageWindow {
        label: "Weekly".into(),
        used_percent: 14.,
        resets_at: Some(now + chrono::Duration::hours(5)),
    };
    assert_eq!(quota_text(&window, now), "7d 14% (5h)");
}

#[test]
fn quota_text_maps_monthly_label_to_mo() {
    let now = current_time();
    let window = UsageWindow {
        label: "Monthly".into(),
        used_percent: 46.9,
        resets_at: None,
    };
    assert_eq!(quota_text(&window, now), "mo 46%");
}

#[test]
fn quota_text_weekly_rounds_hours() {
    let now = current_time();
    let window = UsageWindow {
        label: "7d".into(),
        used_percent: 5.,
        resets_at: Some(now + chrono::Duration::minutes(91)),
    };
    assert_eq!(quota_text(&window, now), "7d 5% (2h)");
}

#[test]
fn reset_credits_zero_redeemable_is_shown() {
    let now = current_time();
    assert_eq!(
        reset_credits_text(&json!({"availableCount": 2, "redeemableCount": 0}), now).as_deref(),
        Some("✦ 2 (0 usable)")
    );
}

#[test]
fn reset_credits_negative_redeemable_clamps_to_zero() {
    let now = current_time();
    assert_eq!(
        reset_credits_text(&json!({"availableCount": 2, "redeemableCount": -1}), now).as_deref(),
        Some("✦ 2 (0 usable)")
    );
}

#[test]
fn reset_credits_fractional_available_truncates() {
    let now = current_time();
    assert_eq!(
        reset_credits_text(&json!({"availableCount": 2.9}), now).as_deref(),
        Some("✦ 2")
    );
}

#[test]
fn reset_credits_without_valid_expiry_shows_count_only() {
    let now = current_time();
    assert_eq!(
        reset_credits_text(
            &json!({"availableCount": 1, "credits": [{"expiresAt": "nope"}]}),
            now
        )
        .as_deref(),
        Some("✦ 1")
    );
}

#[test]
fn minute_span_negative_minutes_stays_minutes() {
    assert_eq!(minute_span(-5), "-5m");
}

#[test]
fn hour_span_negative_hours_stays_hours() {
    assert_eq!(hour_span(-5), "-5h");
}

#[test]
fn hour_span_23_hours_59_sequence() {
    assert_eq!(hour_span(23), "23h");
    assert_eq!(hour_span(25), "1d 1h");
}

#[test]
fn capitalize_lowercase_unicode_word() {
    assert_eq!(capitalize("привет мир"), "Привет мир");
}

#[test]
fn parse_timestamp_keeps_utc_instant_across_offset() {
    let utc = at("2026-05-10T12:00:00Z").expect("a time");
    assert_eq!(at("2026-05-10T15:30:00+03:30"), Some(utc));
}

#[test]
fn quota_text_counts_named_five_hour_windows_in_minutes() {
    let now = at("2026-12-19T16:00:00Z").expect("a time");
    let window = UsageWindow {
        label: "codex_other 5h".into(),
        used_percent: 20.,
        resets_at: Some(now + chrono::Duration::minutes(20)),
    };
    assert_eq!(quota_text(&window, now), "codex_other 5h 20% (20m)");
}

/// What claude-agent-acp 0.119.2 sent after a turn.
pub(crate) fn claude_pools() -> Value {
    json!([
        {"poolId": "plan", "label": "Plan usage", "url": "https://claude.ai/settings/usage",
            "state": "available", "meters": [
                {"meterId": "five_hour", "label": "5-hour limit", "usedPercent": 2, "window": "PT5H",
                    "resetsAt": "2026-12-25T05:50:00.000Z", "status": "ok"},
                {"meterId": "seven_day", "label": "Weekly limit", "usedPercent": 69, "window": "P7D",
                    "resetsAt": "2026-12-28T02:00:00.000Z", "status": "ok"}]},
        {"poolId": "extra_usage", "label": "Extra usage",
            "description": "Disabled by your organization", "state": "unavailable", "meters": []},
    ])
}

fn pools(pools: Value) -> Vec<schema::QuotaPool> {
    serde_json::from_value(pools).unwrap()
}

#[test]
fn limits_an_agent_reports_read_like_those_of_its_sign_in() {
    let report = agent_usage(&pools(claude_pools()));
    assert_eq!(
        percent(&report),
        [("5h".to_string(), 2.), ("Weekly".to_string(), 69.)]
    );
    assert_eq!(report.windows[0].resets_at, at("2026-12-25T05:50:00Z"));
    assert_eq!(report.credits, None);

    let report = agent_usage(&pools(json!([
        {"poolId": "seven_day_opus", "label": "Opus weekly", "meters": [
            {"meterId": "seven_day", "label": "Weekly limit", "usedPercent": 30, "window": "P7D"}]},
        {"poolId": "codex", "label": "Codex", "meters": [
            {"meterId": "primary", "usedPercent": 10, "window": "PT5H"}]},
        {"poolId": "other", "label": "Reviews", "meters": [
            {"meterId": "primary", "usedPercent": 20, "window": "P1D"}]},
        {"poolId": "credits", "label": "Credits", "state": "available", "meters": [
            {"meterId": "balance", "unit": "credits", "remaining": 41.6},
            {"meterId": "spend_cap", "window": "P1M", "used": 5, "limit": 20}]},
    ])));
    assert_eq!(
        percent(&report),
        [
            ("Weekly Opus".to_string(), 30.),
            ("5h".to_string(), 10.),
            ("Reviews 1d".to_string(), 20.),
            ("Credits Monthly".to_string(), 25.),
        ]
    );
    assert_eq!(report.credits.as_deref(), Some("42 credits left"));
    assert_eq!(agent_usage(&[]), UsageReport::default());

    let report = agent_usage(&pools(json!([
        {"poolId": "extra_usage", "label": "Extra usage", "state": "available", "meters": [
            {"meterId": "monthly_cap", "label": "Monthly spend limit", "usedPercent": 24.8,
                "used": 12.4, "limit": 50, "unit": "USD"}]},
    ])));
    assert!(report.windows.is_empty());
    assert_eq!(
        report.credits.as_deref(),
        Some("Extra usage 12.40 of 50.00 USD")
    );
}

#[test]
fn the_plan_comes_from_the_identity_an_agent_pushes() {
    let plan = |kind: &str, plan: &str| {
        plan_of_identity(&json!({"authStatus": {"kind": kind, "label": "A label",
            "account": {"plan": plan, "email": "someone@example.com"}}}))
    };
    assert_eq!(plan("account", "max").as_deref(), Some("Max"));
    assert_eq!(plan("account", "Claude Ultra").as_deref(), Some("Ultra"));
    assert_eq!(plan("account", "plus").as_deref(), Some("Plus"));
    assert_eq!(plan("account", "Claude subscription"), None);
    assert_eq!(plan("account", "unknown"), None);
    assert_eq!(plan("api_key", "max"), None);
    // What codex-acp 2.18.0 sends without a login.
    assert_eq!(
        plan_of_identity(&json!({"authStatus": {"kind": "none", "label": "Not logged in"}})),
        None
    );
}

#[test]
fn a_used_up_limit_says_when_it_resets_on_the_users_clock() {
    let pools = pools(claude_pools());
    let zone = chrono::FixedOffset::east_opt(3 * 3600).unwrap();
    let now = at("2026-12-25T01:00:00Z").unwrap().with_timezone(&zone);
    let text = |data: Value| {
        limit_reached_text(
            "Claude Code",
            "You've hit your limit",
            &serde_json::from_value(data).unwrap(),
            &pools,
            now,
        )
    };
    assert_eq!(
        text(json!({"poolId": "plan", "meterId": "five_hour",
            "resetsAt": "2026-12-25T05:50:00.000Z", "errorKind": "rate_limit",
            "rateLimit": {"status": "rejected"}})),
        "Claude Code reached its usage limit (5h). It resets at 08:50."
    );
    assert_eq!(
        text(json!({"poolId": "plan", "meterId": "seven_day",
            "resetsAt": "2026-12-27T23:30:00Z"})),
        "Claude Code reached its usage limit (Weekly). It resets on Mon, Dec 28 at 02:30."
    );
    assert_eq!(
        text(json!({})),
        "Claude Code reached its usage limit. You've hit your limit"
    );
}

#[gpui::test]
async fn sign_ins_are_left_alone_until_an_agent_does_not_tell_its_limits(cx: &mut TestAppContext) {
    let commands = FakeCommands::new([("/usr/bin/security", Err("denied".to_string()))]);
    let sources = UsageSources::new(
        FakeHttpClient::with_404_response(),
        FakeFs::new(cx.executor()),
        commands.clone(),
        environment(true),
    );
    let monitor = cx.new(|cx| UsageMonitor::new(sources, cx));
    monitor.update(cx, |monitor, cx| {
        monitor.watch_harnesses(vec![Harness::ClaudeCode, Harness::Codex], cx);
        monitor.retry(Harness::ClaudeCode, cx);
    });
    cx.executor().advance_clock(REFRESH_INTERVAL);
    cx.run_until_parked();
    assert!(commands.calls.lock().is_empty());
    monitor.read_with(cx, |monitor, _| {
        assert_eq!(monitor.state(Harness::ClaudeCode), &UsageState::Loading);
        assert_eq!(monitor.state(Harness::Codex), &UsageState::Loading);
    });

    monitor.update(cx, |monitor, cx| {
        monitor.read_from_sign_in(Harness::ClaudeCode, cx);
        monitor.read_from_sign_in(Harness::ClaudeCode, cx);
    });
    cx.run_until_parked();
    assert_eq!(commands.calls.lock().len(), 1);
}

#[test]
fn old_limits_say_from_when_they_are() {
    let zone = chrono::FixedOffset::east_opt(3 * 3600).unwrap();
    let now = at("2026-12-25T12:00:00Z").unwrap().with_timezone(&zone);
    assert_eq!(
        stale_text(at("2026-12-25T11:05:00Z"), now),
        "Not up to date, from 14:05"
    );
    assert_eq!(
        stale_text(at("2026-12-24T11:05:00Z"), now),
        "Not up to date, from Dec 24, 14:05"
    );
}
