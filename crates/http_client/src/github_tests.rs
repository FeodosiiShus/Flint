use super::*;
use crate::{AsyncBody, HttpClient, RedirectPolicy, RequestTimeout, Response, StatusCode};
use futures::future::BoxFuture;
use http::{HeaderValue, Method, Request as HttpRequest};
use std::sync::{Arc, Mutex};
use url::Url;

#[derive(Debug, Clone)]
struct CapturedRequest {
    method: Method,
    uri: String,
    follow_redirects: Option<RedirectPolicy>,
    timeout: Option<RequestTimeout>,
    authorization: Option<String>,
}

struct StaticGithubClient {
    status: StatusCode,
    body: Vec<u8>,
    captured: Arc<Mutex<Option<CapturedRequest>>>,
}

impl StaticGithubClient {
    fn new(status: StatusCode, body: impl AsRef<[u8]>) -> Arc<Self> {
        Arc::new(Self {
            status,
            body: body.as_ref().to_vec(),
            captured: Arc::new(Mutex::new(None)),
        })
    }

    fn ok(body: impl AsRef<[u8]>) -> Arc<Self> {
        Self::new(StatusCode::OK, body)
    }

    fn captured(&self) -> CapturedRequest {
        self.captured
            .lock()
            .unwrap()
            .clone()
            .expect("request captured")
    }

    fn captured_opt(&self) -> Option<CapturedRequest> {
        self.captured.lock().unwrap().clone()
    }
}

impl HttpClient for StaticGithubClient {
    fn send(
        &self,
        req: HttpRequest<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        *self.captured.lock().unwrap() = Some(CapturedRequest {
            method: req.method().clone(),
            uri: req.uri().to_string(),
            follow_redirects: req.extensions().get::<RedirectPolicy>().cloned(),
            timeout: req.extensions().get::<RequestTimeout>().copied(),
            authorization: req
                .headers()
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned),
        });
        let status = self.status;
        let body = self.body.clone();
        Box::pin(async move {
            Ok(Response::builder()
                .status(status)
                .body(AsyncBody::from(body))
                .unwrap())
        })
    }

    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }
}

fn asset_json(digest_field: &str) -> String {
    format!(
        "{{\"name\":\"asset\",\"browser_download_url\":\"https://example.com/a\"{digest_field}}}"
    )
}

fn release_json(tag: &str, prerelease: bool, assets: &str) -> String {
    format!(
        "{{\"tag_name\":\"{tag}\",\"prerelease\":{prerelease},\"assets\":{assets},\"tarball_url\":\"https://example.com/tar\",\"zipball_url\":\"https://example.com/zip\"}}"
    )
}

fn parse_asset(digest_field: &str) -> Option<String> {
    serde_json::from_str::<GithubReleaseAsset>(&asset_json(digest_field))
        .unwrap()
        .digest
}

#[test]
fn asset_digest_strips_sha256_prefix() {
    assert_eq!(
        parse_asset(",\"digest\":\"sha256:deadbeef\""),
        Some("deadbeef".to_string())
    );
}

#[test]
fn asset_digest_is_case_sensitive_for_prefix() {
    assert_eq!(
        parse_asset(",\"digest\":\"SHA256:deadbeef\""),
        Some("SHA256:deadbeef".to_string())
    );
}

#[test]
fn asset_digest_without_prefix_is_unchanged() {
    assert_eq!(
        parse_asset(",\"digest\":\"deadbeef\""),
        Some("deadbeef".to_string())
    );
}

#[test]
fn asset_digest_empty_after_prefix_becomes_empty_string() {
    assert_eq!(parse_asset(",\"digest\":\"sha256:\""), Some(String::new()));
}

#[test]
fn asset_digest_null_becomes_none() {
    assert_eq!(parse_asset(",\"digest\":null"), None);
}

#[test]
fn asset_digest_missing_field_becomes_none() {
    assert_eq!(parse_asset(""), None);
}

#[test]
fn asset_digest_empty_string_stays_empty() {
    assert_eq!(parse_asset(",\"digest\":\"\""), Some(String::new()));
}

#[test]
fn asset_digest_other_algorithm_prefix_is_unchanged() {
    assert_eq!(
        parse_asset(",\"digest\":\"sha512:abcdef\""),
        Some("sha512:abcdef".to_string())
    );
}

#[test]
fn asset_digest_prefix_not_at_start_is_unchanged() {
    assert_eq!(
        parse_asset(",\"digest\":\"xsha256:abcdef\""),
        Some("xsha256:abcdef".to_string())
    );
}

#[test]
fn asset_digest_preserves_surrounding_whitespace() {
    assert_eq!(
        parse_asset(",\"digest\":\"  sha256:abc  \""),
        Some("  sha256:abc  ".to_string())
    );
}

#[test]
fn asset_digest_preserves_unicode_payload() {
    assert_eq!(
        parse_asset(",\"digest\":\"sha256:данные\""),
        Some("данные".to_string())
    );
}

#[test]
fn asset_deserializes_name_and_download_url() {
    let asset = serde_json::from_str::<GithubReleaseAsset>(
        "{\"name\":\"zed-linux.tar.gz\",\"browser_download_url\":\"https://example.com/zed\"}",
    )
    .unwrap();
    assert_eq!(asset.name, "zed-linux.tar.gz");
    assert_eq!(asset.browser_download_url, "https://example.com/zed");
    assert_eq!(asset.digest, None);
}

#[test]
fn asset_ignores_unknown_fields() {
    let asset = serde_json::from_str::<GithubReleaseAsset>(
        "{\"name\":\"a\",\"browser_download_url\":\"u\",\"size\":123,\"content_type\":\"application/octet-stream\"}",
    )
    .unwrap();
    assert_eq!(asset.name, "a");
    assert_eq!(asset.browser_download_url, "u");
}

#[test]
fn asset_rejects_non_string_digest() {
    assert!(
        serde_json::from_str::<GithubReleaseAsset>(
            "{\"name\":\"a\",\"browser_download_url\":\"u\",\"digest\":42}"
        )
        .is_err()
    );
}

#[test]
fn release_deserializes_core_fields() {
    let release =
        serde_json::from_str::<GithubRelease>(&release_json("v1.2.3", false, "[]")).unwrap();
    assert_eq!(release.tag_name, "v1.2.3");
    assert!(!release.pre_release);
    assert!(release.assets.is_empty());
    assert_eq!(release.tarball_url, "https://example.com/tar");
    assert_eq!(release.zipball_url, "https://example.com/zip");
}

#[test]
fn release_reads_prerelease_flag_from_json_property() {
    let release =
        serde_json::from_str::<GithubRelease>(&release_json("v2.0.0-beta", true, "[]")).unwrap();
    assert!(release.pre_release);
}

#[test]
fn release_deserializes_nested_assets() {
    let assets = "[{\"name\":\"one.zip\",\"browser_download_url\":\"https://example.com/one\",\"digest\":\"sha256:aa\"},{\"name\":\"two.zip\",\"browser_download_url\":\"https://example.com/two\"}]";
    let release =
        serde_json::from_str::<GithubRelease>(&release_json("v1", false, assets)).unwrap();
    assert_eq!(release.assets.len(), 2);
    assert_eq!(release.assets[0].name, "one.zip");
    assert_eq!(release.assets[0].digest.as_deref(), Some("aa"));
    assert_eq!(release.assets[1].name, "two.zip");
    assert_eq!(release.assets[1].digest, None);
}

#[test]
fn release_rejects_missing_tag_name() {
    let json = "{\"prerelease\":false,\"assets\":[],\"tarball_url\":\"t\",\"zipball_url\":\"z\"}";
    assert!(serde_json::from_str::<GithubRelease>(json).is_err());
}

#[test]
fn release_rejects_missing_prerelease() {
    let json = "{\"tag_name\":\"v1\",\"assets\":[],\"tarball_url\":\"t\",\"zipball_url\":\"z\"}";
    assert!(serde_json::from_str::<GithubRelease>(json).is_err());
}

#[test]
fn release_rejects_missing_assets() {
    let json =
        "{\"tag_name\":\"v1\",\"prerelease\":false,\"tarball_url\":\"t\",\"zipball_url\":\"z\"}";
    assert!(serde_json::from_str::<GithubRelease>(json).is_err());
}

#[test]
fn release_rejects_missing_tarball_url() {
    let json = "{\"tag_name\":\"v1\",\"prerelease\":false,\"assets\":[],\"zipball_url\":\"z\"}";
    assert!(serde_json::from_str::<GithubRelease>(json).is_err());
}

#[test]
fn release_rejects_missing_zipball_url() {
    let json = "{\"tag_name\":\"v1\",\"prerelease\":false,\"assets\":[],\"tarball_url\":\"t\"}";
    assert!(serde_json::from_str::<GithubRelease>(json).is_err());
}

#[test]
fn release_rejects_string_prerelease_value() {
    let json = "{\"tag_name\":\"v1\",\"prerelease\":\"false\",\"assets\":[],\"tarball_url\":\"t\",\"zipball_url\":\"z\"}";
    assert!(serde_json::from_str::<GithubRelease>(json).is_err());
}

#[test]
fn release_rejects_non_array_assets() {
    let json = "{\"tag_name\":\"v1\",\"prerelease\":false,\"assets\":{},\"tarball_url\":\"t\",\"zipball_url\":\"z\"}";
    assert!(serde_json::from_str::<GithubRelease>(json).is_err());
}

#[test]
fn release_ignores_unknown_fields() {
    let json = "{\"tag_name\":\"v1\",\"prerelease\":false,\"assets\":[],\"tarball_url\":\"t\",\"zipball_url\":\"z\",\"html_url\":\"ignored\",\"draft\":true}";
    let release = serde_json::from_str::<GithubRelease>(json).unwrap();
    assert_eq!(release.tag_name, "v1");
}

#[test]
fn release_preserves_empty_tag_name() {
    let release = serde_json::from_str::<GithubRelease>(&release_json("", false, "[]")).unwrap();
    assert_eq!(release.tag_name, "");
}

#[test]
fn release_preserves_unicode_tag_name() {
    let release =
        serde_json::from_str::<GithubRelease>(&release_json("版本/预览", false, "[]")).unwrap();
    assert_eq!(release.tag_name, "版本/预览");
}

fn asset_url(repo: &str, tag: &str, kind: AssetKind) -> String {
    build_asset_url(repo, tag, kind).unwrap()
}

#[test]
fn build_asset_url_tar_gz_simple_tag() {
    assert_eq!(
        asset_url("zed-industries/zed", "v1.0.0", AssetKind::TarGz),
        "https://github.com/zed-industries/zed/archive/refs/tags/v1.0.0.tar.gz"
    );
}

#[test]
fn build_asset_url_tar_bz2_simple_tag() {
    assert_eq!(
        asset_url("zed-industries/zed", "v1.0.0", AssetKind::TarBz2),
        "https://github.com/zed-industries/zed/archive/refs/tags/v1.0.0.tar.bz2"
    );
}

#[test]
fn build_asset_url_gz_simple_tag() {
    assert_eq!(
        asset_url("zed-industries/zed", "v1.0.0", AssetKind::Gz),
        "https://github.com/zed-industries/zed/archive/refs/tags/v1.0.0.gz"
    );
}

#[test]
fn build_asset_url_zip_simple_tag() {
    assert_eq!(
        asset_url("zed-industries/zed", "v1.0.0", AssetKind::Zip),
        "https://github.com/zed-industries/zed/archive/refs/tags/v1.0.0.zip"
    );
}

#[test]
fn build_asset_url_escapes_slash_in_tar_gz() {
    assert_eq!(
        asset_url("owner/repo", "release/2.3.5", AssetKind::TarGz),
        "https://github.com/owner/repo/archive/refs/tags/release%2F2.3.5.tar.gz"
    );
}

#[test]
fn build_asset_url_escapes_slash_in_tar_bz2() {
    assert_eq!(
        asset_url("owner/repo", "release/2.3.5", AssetKind::TarBz2),
        "https://github.com/owner/repo/archive/refs/tags/release%2F2.3.5.tar.bz2"
    );
}

#[test]
fn build_asset_url_escapes_slash_in_gz() {
    assert_eq!(
        asset_url("owner/repo", "release/2.3.5", AssetKind::Gz),
        "https://github.com/owner/repo/archive/refs/tags/release%2F2.3.5.gz"
    );
}

#[test]
fn build_asset_url_escapes_slash_in_zip() {
    assert_eq!(
        asset_url("owner/repo", "release/2.3.5", AssetKind::Zip),
        "https://github.com/owner/repo/archive/refs/tags/release%2F2.3.5.zip"
    );
}

#[test]
fn build_asset_url_escapes_space() {
    assert_eq!(
        asset_url("owner/repo", "my tag", AssetKind::Zip),
        "https://github.com/owner/repo/archive/refs/tags/my%20tag.zip"
    );
}

#[test]
fn build_asset_url_escapes_multiple_slashes() {
    assert_eq!(
        asset_url("owner/repo", "a/b/c", AssetKind::TarGz),
        "https://github.com/owner/repo/archive/refs/tags/a%2Fb%2Fc.tar.gz"
    );
}

#[test]
fn build_asset_url_preserves_dots_and_hyphens() {
    assert_eq!(
        asset_url("org/repo.name", "v2.0.0-beta.1", AssetKind::TarGz),
        "https://github.com/org/repo.name/archive/refs/tags/v2.0.0-beta.1.tar.gz"
    );
}

#[test]
fn build_asset_url_preserves_underscores() {
    assert_eq!(
        asset_url("org_1/repo_2", "tag_with_underscore", AssetKind::TarBz2),
        "https://github.com/org_1/repo_2/archive/refs/tags/tag_with_underscore.tar.bz2"
    );
}

#[test]
fn build_asset_url_different_kinds_differ() {
    let tar_gz = asset_url("owner/repo", "v1", AssetKind::TarGz);
    let tar_bz2 = asset_url("owner/repo", "v1", AssetKind::TarBz2);
    let gz = asset_url("owner/repo", "v1", AssetKind::Gz);
    let zip = asset_url("owner/repo", "v1", AssetKind::Zip);
    assert_ne!(tar_gz, tar_bz2);
    assert_ne!(tar_gz, gz);
    assert_ne!(tar_gz, zip);
    assert_ne!(tar_bz2, gz);
    assert_ne!(tar_bz2, zip);
    assert_ne!(gz, zip);
}

#[test]
fn asset_kind_is_copy_and_comparable() {
    let kind = AssetKind::Zip;
    let copied = kind;
    assert_eq!(kind, copied);
    assert_ne!(AssetKind::TarGz, AssetKind::Gz);
    assert_ne!(AssetKind::TarBz2, AssetKind::Zip);
}

#[test]
fn asset_kind_debug_names_variants() {
    assert_eq!(format!("{:?}", AssetKind::TarGz), "TarGz");
    assert_eq!(format!("{:?}", AssetKind::TarBz2), "TarBz2");
    assert_eq!(format!("{:?}", AssetKind::Gz), "Gz");
    assert_eq!(format!("{:?}", AssetKind::Zip), "Zip");
}

#[test]
fn github_api_request_uses_get_method() {
    let request =
        github_api_request("https://api.github.com/repos/zed-industries/zed/releases").unwrap();
    assert_eq!(request.method(), Method::GET);
    assert_eq!(
        request.uri().to_string(),
        "https://api.github.com/repos/zed-industries/zed/releases"
    );
}

#[test]
fn github_api_request_follows_all_redirects() {
    let request =
        github_api_request("https://api.github.com/repos/zed-industries/zed/releases").unwrap();
    assert_eq!(
        request.extensions().get::<RedirectPolicy>(),
        Some(&RedirectPolicy::FollowAll)
    );
}

#[test]
fn github_api_request_has_release_timeout() {
    let request =
        github_api_request("https://api.github.com/repos/zed-industries/zed/releases").unwrap();
    assert_eq!(
        request.extensions().get::<RequestTimeout>(),
        Some(&RequestTimeout(GITHUB_RELEASE_REQUEST_TIMEOUT))
    );
}

#[test]
fn github_api_request_has_empty_body() {
    let request =
        github_api_request("https://api.github.com/repos/zed-industries/zed/releases").unwrap();
    let mut body = request.into_body();
    let mut bytes = Vec::new();
    futures::executor::block_on(futures::AsyncReadExt::read_to_end(&mut body, &mut bytes)).unwrap();
    assert!(bytes.is_empty());
}

#[test]
fn github_api_request_token_header_matches_environment() {
    let request =
        github_api_request("https://api.github.com/repos/zed-industries/zed/releases").unwrap();
    let header = request
        .headers()
        .get("authorization")
        .map(|value| value.to_str().unwrap().to_string());
    match std::env::var("GITHUB_TOKEN") {
        Ok(token) => assert_eq!(header, Some(format!("Bearer {token}"))),
        Err(_) => assert_eq!(header, None),
    }
}

#[test]
fn github_api_request_rejects_invalid_url() {
    assert!(github_api_request("not a valid url").is_err());
}

#[test]
fn latest_release_skips_prerelease_when_stable_requested() {
    let body = format!(
        "[{},{}]",
        release_json("v2.0.0-beta", true, "[]"),
        release_json("v1.9.0", false, "[]")
    );
    let client = StaticGithubClient::ok(body);
    let release = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        false,
        client.clone(),
    ))
    .unwrap();
    assert_eq!(release.tag_name, "v1.9.0");
}

#[test]
fn latest_release_returns_prerelease_when_requested() {
    let body = format!(
        "[{},{}]",
        release_json("v1.9.0", false, "[]"),
        release_json("v2.0.0-beta", true, "[]")
    );
    let client = StaticGithubClient::ok(body);
    let release = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        true,
        client,
    ))
    .unwrap();
    assert_eq!(release.tag_name, "v2.0.0-beta");
}

#[test]
fn latest_release_requires_assets_when_flag_set() {
    let assets = "[{\"name\":\"a\",\"browser_download_url\":\"u\"}]";
    let body = format!(
        "[{},{}]",
        release_json("v2.0.0", false, "[]"),
        release_json("v1.0.0", false, assets)
    );
    let client = StaticGithubClient::ok(body);
    let release = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        true,
        false,
        client,
    ))
    .unwrap();
    assert_eq!(release.tag_name, "v1.0.0");
}

#[test]
fn latest_release_allows_missing_assets_when_not_required() {
    let body = format!("[{}]", release_json("v2.0.0", false, "[]"));
    let client = StaticGithubClient::ok(body);
    let release = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        false,
        client,
    ))
    .unwrap();
    assert_eq!(release.tag_name, "v2.0.0");
}

#[test]
fn latest_release_errors_when_no_matching_channel_exists() {
    let body = format!("[{}]", release_json("v2.0.0-beta", true, "[]"));
    let client = StaticGithubClient::ok(body);
    let error = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        false,
        client,
    ))
    .unwrap_err();
    assert!(error.to_string().contains("finding a prerelease"));
}

#[test]
fn latest_release_errors_when_assets_required_but_none_have_assets() {
    let body = format!("[{}]", release_json("v2.0.0", false, "[]"));
    let client = StaticGithubClient::ok(body);
    let error = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        true,
        false,
        client,
    ))
    .unwrap_err();
    assert!(error.to_string().contains("finding a prerelease"));
}

#[test]
fn latest_release_reports_client_error_status_and_body() {
    let client = StaticGithubClient::new(StatusCode::NOT_FOUND, "missing repository");
    let error = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        false,
        client,
    ))
    .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("404"));
    assert!(text.contains("missing repository"));
}

#[test]
fn latest_release_reports_bad_request_status() {
    let client = StaticGithubClient::new(StatusCode::BAD_REQUEST, "bad query");
    let error = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        false,
        client,
    ))
    .unwrap_err();
    assert!(error.to_string().contains("400"));
}

#[test]
fn latest_release_reports_deserialization_error() {
    let client = StaticGithubClient::ok("{\"not\":\"an array\"}");
    let error = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        false,
        client,
    ))
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("error deserializing latest release")
    );
}

#[test]
fn latest_release_errors_on_empty_release_list() {
    let client = StaticGithubClient::ok("[]");
    let error = futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        false,
        client,
    ))
    .unwrap_err();
    assert!(error.to_string().contains("finding a prerelease"));
}

#[test]
fn latest_release_requests_expected_endpoint() {
    let client = StaticGithubClient::ok(format!("[{}]", release_json("v1", false, "[]")));
    futures::executor::block_on(latest_github_release(
        "zed-industries/zed",
        false,
        false,
        client.clone(),
    ))
    .unwrap();
    assert_eq!(
        client.captured().uri,
        "https://api.github.com/repos/zed-industries/zed/releases"
    );
}

#[test]
fn latest_release_uses_get_method() {
    let client = StaticGithubClient::ok(format!("[{}]", release_json("v1", false, "[]")));
    futures::executor::block_on(latest_github_release(
        "owner/name",
        false,
        false,
        client.clone(),
    ))
    .unwrap();
    assert_eq!(client.captured().method, Method::GET);
}

#[test]
fn latest_release_request_has_deadline_and_redirect_policy() {
    let client = StaticGithubClient::ok(format!("[{}]", release_json("v1", false, "[]")));
    futures::executor::block_on(latest_github_release(
        "owner/name",
        false,
        false,
        client.clone(),
    ))
    .unwrap();
    let captured = client.captured();
    assert_eq!(captured.follow_redirects, Some(RedirectPolicy::FollowAll));
    assert_eq!(
        captured.timeout,
        Some(RequestTimeout(GITHUB_RELEASE_REQUEST_TIMEOUT))
    );
    match std::env::var("GITHUB_TOKEN") {
        Ok(token) => assert_eq!(captured.authorization, Some(format!("Bearer {token}"))),
        Err(_) => assert_eq!(captured.authorization, None),
    }
}

#[test]
fn latest_release_parses_asset_digests_in_returned_release() {
    let assets = "[{\"name\":\"a\",\"browser_download_url\":\"u\",\"digest\":\"sha256:abc123\"}]";
    let client = StaticGithubClient::ok(format!("[{}]", release_json("v1", false, assets)));
    let release =
        futures::executor::block_on(latest_github_release("owner/name", true, false, client))
            .unwrap();
    assert_eq!(release.assets[0].digest.as_deref(), Some("abc123"));
}

#[test]
fn latest_release_returns_first_matching_release() {
    let body = format!(
        "[{},{}]",
        release_json("v1.2.0", false, "[]"),
        release_json("v1.1.0", false, "[]")
    );
    let client = StaticGithubClient::ok(body);
    let release =
        futures::executor::block_on(latest_github_release("owner/name", false, false, client))
            .unwrap();
    assert_eq!(release.tag_name, "v1.2.0");
}

#[test]
fn latest_release_server_error_with_valid_body_still_deserializes() {
    let client = StaticGithubClient::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("[{}]", release_json("v1", false, "[]")),
    );
    let release =
        futures::executor::block_on(latest_github_release("owner/name", false, false, client))
            .unwrap();
    assert_eq!(release.tag_name, "v1");
}

#[test]
fn latest_release_returns_full_metadata() {
    let client = StaticGithubClient::ok(format!("[{}]", release_json("v3.1.4", false, "[]")));
    let release =
        futures::executor::block_on(latest_github_release("owner/name", false, false, client))
            .unwrap();
    assert_eq!(release.tag_name, "v3.1.4");
    assert_eq!(release.tarball_url, "https://example.com/tar");
    assert_eq!(release.zipball_url, "https://example.com/zip");
    assert!(!release.pre_release);
}

#[test]
fn release_by_tag_parses_release_fields() {
    let client = StaticGithubClient::ok(release_json("v4.0.0", false, "[]"));
    let release =
        futures::executor::block_on(get_release_by_tag_name("owner/name", "v4.0.0", client))
            .unwrap();
    assert_eq!(release.tag_name, "v4.0.0");
    assert!(!release.pre_release);
    assert!(release.assets.is_empty());
}

#[test]
fn release_by_tag_requests_tag_specific_endpoint() {
    let client = StaticGithubClient::ok(release_json("v4.0.0", false, "[]"));
    futures::executor::block_on(get_release_by_tag_name(
        "owner/name",
        "v4.0.0",
        client.clone(),
    ))
    .unwrap();
    assert_eq!(
        client.captured().uri,
        "https://api.github.com/repos/owner/name/releases/tags/v4.0.0"
    );
}

#[test]
fn release_by_tag_uses_get_method() {
    let client = StaticGithubClient::ok(release_json("v4.0.0", false, "[]"));
    futures::executor::block_on(get_release_by_tag_name(
        "owner/name",
        "v4.0.0",
        client.clone(),
    ))
    .unwrap();
    assert_eq!(client.captured().method, Method::GET);
}

#[test]
fn release_by_tag_reports_not_found_and_body() {
    let client = StaticGithubClient::new(StatusCode::NOT_FOUND, "no such tag");
    let error =
        futures::executor::block_on(get_release_by_tag_name("owner/name", "missing", client))
            .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("404"));
    assert!(text.contains("no such tag"));
}

#[test]
fn release_by_tag_reports_bad_request() {
    let client = StaticGithubClient::new(StatusCode::BAD_REQUEST, "bad tag");
    let error = futures::executor::block_on(get_release_by_tag_name("owner/name", "v1", client))
        .unwrap_err();
    assert!(error.to_string().contains("400"));
}

#[test]
fn release_by_tag_reports_deserialization_failure() {
    let client = StaticGithubClient::ok("not json");
    let error = futures::executor::block_on(get_release_by_tag_name("owner/name", "v1", client))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("error deserializing GitHub release")
    );
}

#[test]
fn release_by_tag_rejects_missing_required_fields() {
    let client = StaticGithubClient::ok("{\"tag_name\":\"v1\"}");
    let error = futures::executor::block_on(get_release_by_tag_name("owner/name", "v1", client))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("error deserializing GitHub release")
    );
}

#[test]
fn release_by_tag_parses_asset_digests() {
    let assets = "[{\"name\":\"a\",\"browser_download_url\":\"u\",\"digest\":\"sha256:ff00\"}]";
    let client = StaticGithubClient::ok(release_json("v1", false, assets));
    let release =
        futures::executor::block_on(get_release_by_tag_name("owner/name", "v1", client)).unwrap();
    assert_eq!(release.assets[0].digest.as_deref(), Some("ff00"));
}

#[test]
fn release_by_tag_preserves_prerelease_flag() {
    let client = StaticGithubClient::ok(release_json("v1-beta", true, "[]"));
    let release =
        futures::executor::block_on(get_release_by_tag_name("owner/name", "v1-beta", client))
            .unwrap();
    assert!(release.pre_release);
}

#[test]
fn release_by_tag_server_error_with_valid_json_is_parsed() {
    let client = StaticGithubClient::new(
        StatusCode::SERVICE_UNAVAILABLE,
        release_json("v1", false, "[]"),
    );
    let release =
        futures::executor::block_on(get_release_by_tag_name("owner/name", "v1", client)).unwrap();
    assert_eq!(release.tag_name, "v1");
}

#[test]
fn release_by_tag_utf8_error_body_is_lossily_reported() {
    let client = StaticGithubClient::new(StatusCode::NOT_FOUND, vec![0xff, b'o', b'k']);
    let error = futures::executor::block_on(get_release_by_tag_name("owner/name", "v1", client))
        .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("404"));
    assert!(text.contains("ok"));
}

#[test]
fn static_client_records_no_request_before_send() {
    let client = StaticGithubClient::ok("[]");
    assert!(client.captured_opt().is_none());
}
