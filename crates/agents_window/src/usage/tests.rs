use super::*;
use fs::FakeFs;
use gpui::TestAppContext;
use http_client::FakeHttpClient;
use parking_lot::Mutex;
use serde_json::json;

pub(crate) struct FakeCommands {
    outputs: HashMap<String, Result<String, String>>,
    calls: Mutex<Vec<String>>,
}

impl FakeCommands {
    pub(crate) fn new(
        outputs: impl IntoIterator<Item = (&'static str, Result<String, String>)>,
    ) -> Arc<Self> {
        Arc::new(Self {
            outputs: outputs
                .into_iter()
                .map(|(program, output)| (program.to_string(), output))
                .collect(),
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
        match self.outputs.get(program) {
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
    let credentials = parse_kiro_credentials(&rows.to_string()).unwrap();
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
        parse_kiro_credentials(&expired.to_string()),
        Err(UsageError::NeedsUser(_))
    ));
    assert!(matches!(
        parse_kiro_credentials(""),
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
    let report = fetch_usage(Harness::ClaudeCode, &sources).await.unwrap();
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
async fn refused_sign_ins_wait_for_the_user(cx: &mut TestAppContext) {
    let fs = FakeFs::new(cx.executor());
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
    let commands =
        FakeCommands::new([("/usr/bin/security", Err("user denied access".to_string()))]);
    let sources = UsageSources::new(http_client, fs, commands.clone(), environment(true));

    let codex = fetch_usage(Harness::Codex, &sources).await;
    assert!(matches!(codex, Err(UsageError::NeedsUser(_))), "{codex:?}");

    let claude = fetch_usage(Harness::ClaudeCode, &sources).await;
    assert!(
        matches!(claude, Err(UsageError::NeedsUser(_))),
        "{claude:?}"
    );
    assert_eq!(
        commands.calls.lock().as_slice(),
        ["/usr/bin/security find-generic-password -s Claude Code-credentials -w"]
    );

    let kiro = fetch_usage(Harness::KiroCli, &sources).await;
    assert!(matches!(kiro, Err(UsageError::NeedsUser(_))), "{kiro:?}");
    let omp = fetch_usage(Harness::Omp, &sources).await;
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

    fetch_usage(Harness::ClaudeCode, &sources).await.unwrap();
    assert_eq!(keychain_reads(), 1);

    let refused = fetch_usage(Harness::ClaudeCode, &sources).await;
    assert!(
        matches!(refused, Err(UsageError::NeedsUser(_))),
        "{refused:?}"
    );
    assert_eq!(keychain_reads(), 1, "the kept token is used");

    fetch_usage(Harness::ClaudeCode, &sources).await.unwrap();
    assert_eq!(keychain_reads(), 2, "a refused token is read again");
}

#[gpui::test]
async fn a_harness_is_asked_again_after_its_session_ends(cx: &mut TestAppContext) {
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
