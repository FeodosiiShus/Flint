use crate::{
    AsyncBody, BlockedHttpClient, Builder, CustomHeaders, HttpClient, HttpClientWithProxy,
    HttpClientWithUrl, HttpRequestExt, Inner, Json, Method, RedirectPolicy, Request,
    RequestBuilderExt, RequestTimeout, Response, StatusCode, Uri, Url,
};
use futures::future::BoxFuture;
use http::{HeaderName, HeaderValue};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn parse_follow(uri: &str) -> Request<AsyncBody> {
    Builder::new()
        .uri(uri)
        .body(AsyncBody::empty())
        .expect("valid test request")
}

fn header_pair(name: &'static str, value: &'static str) -> (HeaderName, HeaderValue) {
    (
        HeaderName::from_static(name),
        HeaderValue::from_static(value),
    )
}

fn read_all(mut body: AsyncBody) -> Vec<u8> {
    let mut bytes = Vec::new();
    futures::executor::block_on(futures::AsyncReadExt::read_to_end(&mut body, &mut bytes))
        .expect("reading AsyncBody");
    bytes
}

fn read_text(body: AsyncBody) -> String {
    String::from_utf8(read_all(body)).expect("utf8 body")
}

#[derive(Debug, Clone)]
struct RecordedRequest {
    method: Method,
    uri: Uri,
    headers: crate::http::HeaderMap,
    follow_redirects: Option<RedirectPolicy>,
}

struct RecordingClient {
    last_request: Arc<Mutex<Option<RecordedRequest>>>,
    status: StatusCode,
    body: Vec<u8>,
    user_agent: Option<HeaderValue>,
    proxy: Option<Url>,
}

impl RecordingClient {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            last_request: Arc::new(Mutex::new(None)),
            status: StatusCode::OK,
            body: Vec::new(),
            user_agent: None,
            proxy: None,
        })
    }

    fn with_status(status: StatusCode) -> Arc<Self> {
        Arc::new(Self {
            last_request: Arc::new(Mutex::new(None)),
            status,
            body: Vec::new(),
            user_agent: None,
            proxy: None,
        })
    }

    fn last(&self) -> Option<RecordedRequest> {
        self.last_request.lock().unwrap().clone()
    }
}

impl HttpClient for RecordingClient {
    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let recorded = RecordedRequest {
            method: req.method().clone(),
            uri: req.uri().clone(),
            headers: req.headers().clone(),
            follow_redirects: req.extensions().get::<RedirectPolicy>().cloned(),
        };
        *self.last_request.lock().unwrap() = Some(recorded);
        let status = self.status;
        let body = self.body.clone();
        Box::pin(async move {
            Ok(Response::builder()
                .status(status)
                .body(AsyncBody::from(body))
                .expect("valid test response"))
        })
    }

    fn user_agent(&self) -> Option<&HeaderValue> {
        self.user_agent.as_ref()
    }

    fn proxy(&self) -> Option<&Url> {
        self.proxy.as_ref()
    }
}

#[test]
fn redirect_policy_default_is_no_follow() {
    assert_eq!(RedirectPolicy::default(), RedirectPolicy::NoFollow);
}

#[test]
fn redirect_policy_follow_limit_preserves_limit() {
    assert_eq!(
        RedirectPolicy::FollowLimit(0),
        RedirectPolicy::FollowLimit(0)
    );
    assert_eq!(
        RedirectPolicy::FollowLimit(7),
        RedirectPolicy::FollowLimit(7)
    );
    assert_ne!(
        RedirectPolicy::FollowLimit(0),
        RedirectPolicy::FollowLimit(1)
    );
}

#[test]
fn redirect_policy_variants_differ() {
    assert_ne!(RedirectPolicy::NoFollow, RedirectPolicy::FollowAll);
    assert_ne!(
        RedirectPolicy::FollowAll,
        RedirectPolicy::FollowLimit(u32::MAX)
    );
}

#[test]
fn redirect_policy_hash_tracks_equality() {
    let mut set = HashSet::new();
    set.insert(RedirectPolicy::FollowLimit(5));
    assert!(set.contains(&RedirectPolicy::FollowLimit(5)));
    assert!(!set.contains(&RedirectPolicy::FollowLimit(6)));
    assert!(set.insert(RedirectPolicy::NoFollow));
    assert!(set.insert(RedirectPolicy::FollowAll));
    assert_eq!(set.len(), 3);
}

#[test]
fn redirect_policy_debug_names_variants() {
    assert_eq!(format!("{:?}", RedirectPolicy::NoFollow), "NoFollow");
    assert_eq!(format!("{:?}", RedirectPolicy::FollowAll), "FollowAll");
    assert_eq!(
        format!("{:?}", RedirectPolicy::FollowLimit(3)),
        "FollowLimit(3)"
    );
}

#[test]
fn follow_redirects_policy_no_follow_is_stored_in_extensions() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .follow_redirects(RedirectPolicy::NoFollow)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.extensions().get::<RedirectPolicy>(),
        Some(&RedirectPolicy::NoFollow)
    );
}

#[test]
fn follow_redirects_policy_follow_all_is_stored_in_extensions() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .follow_redirects(RedirectPolicy::FollowAll)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.extensions().get::<RedirectPolicy>(),
        Some(&RedirectPolicy::FollowAll)
    );
}

#[test]
fn follow_redirects_policy_follow_limit_is_stored_in_extensions() {
    let policy = RedirectPolicy::FollowLimit(4);
    let req = Builder::new()
        .uri("https://example.com/a")
        .follow_redirects(policy.clone())
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(req.extensions().get::<RedirectPolicy>(), Some(&policy));
}

#[test]
fn follow_redirects_later_policy_replaces_earlier_policy() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .follow_redirects(RedirectPolicy::FollowAll)
        .follow_redirects(RedirectPolicy::FollowLimit(2))
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.extensions().get::<RedirectPolicy>(),
        Some(&RedirectPolicy::FollowLimit(2))
    );
}

#[test]
fn follow_redirects_without_policy_has_no_extension() {
    let req = parse_follow("https://example.com/a");
    assert_eq!(req.extensions().get::<RedirectPolicy>(), None);
}

#[test]
fn timeout_extension_stores_positive_duration() {
    let duration = Duration::from_millis(250);
    let req = Builder::new()
        .uri("https://example.com/a")
        .timeout(duration)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.extensions().get::<RequestTimeout>(),
        Some(&RequestTimeout(duration))
    );
}

#[test]
fn timeout_extension_stores_seconds() {
    let duration = Duration::from_secs(17);
    let req = Builder::new()
        .uri("https://example.com/a")
        .timeout(duration)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.extensions().get::<RequestTimeout>(),
        Some(&RequestTimeout(duration))
    );
}

#[test]
fn timeout_extension_one_nanosecond_is_representable() {
    let duration = Duration::from_nanos(1);
    let req = Builder::new()
        .uri("https://example.com/a")
        .timeout(duration)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.extensions().get::<RequestTimeout>(),
        Some(&RequestTimeout(duration))
    );
}

#[test]
fn later_timeout_extension_replaces_earlier_value() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .timeout(Duration::from_secs(1))
        .timeout(Duration::from_secs(2))
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.extensions().get::<RequestTimeout>(),
        Some(&RequestTimeout(Duration::from_secs(2)))
    );
}

#[test]
fn request_timeout_equality_and_copy() {
    let timeout = RequestTimeout(Duration::from_millis(40));
    let copied = timeout;
    assert_eq!(timeout, copied);
    assert_ne!(copied, RequestTimeout(Duration::from_millis(41)));
}

#[test]
fn request_timeout_debug_contains_duration() {
    let text = format!("{:?}", RequestTimeout(Duration::from_millis(50)));
    assert!(text.contains("RequestTimeout"));
    assert!(text.contains("50ms"));
}

#[test]
fn when_true_applies_builder_transformation() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .when(true, |builder| builder.header("x-enabled", "yes"))
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.headers().get("x-enabled").unwrap().to_str().unwrap(),
        "yes"
    );
}

#[test]
fn when_false_skips_builder_transformation() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .when(false, |builder| builder.header("x-enabled", "yes"))
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(req.headers().get("x-enabled"), None);
}

#[test]
fn when_true_can_change_method() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .when(true, |builder| builder.method(Method::DELETE))
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(req.method(), Method::DELETE);
}

#[test]
fn when_some_applies_supplied_value() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .when_some(Some("token-value"), |builder, token| {
            builder.header("authorization", token)
        })
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.headers()
            .get("authorization")
            .unwrap()
            .to_str()
            .unwrap(),
        "token-value"
    );
}

#[test]
fn when_some_ignores_none_value() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .when_some(None::<&str>, |builder, token| {
            builder.header("authorization", token)
        })
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(req.headers().get("authorization"), None);
}

#[test]
fn when_some_can_replace_uri() {
    let req = Builder::new()
        .uri("https://example.com/a")
        .when_some(Some("https://other.example/b"), |builder, url| {
            builder.uri(url)
        })
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(req.uri().to_string(), "https://other.example/b");
}

#[test]
fn custom_headers_default_is_empty() {
    let headers = CustomHeaders::default();
    assert!(headers.is_empty());
    assert_eq!(headers.iter().len(), 0);
}

#[test]
fn custom_headers_constructed_from_empty_vec_is_empty() {
    let headers = CustomHeaders::new(Vec::new());
    assert!(headers.is_empty());
}

#[test]
fn custom_headers_from_one_pair_is_not_empty() {
    let headers = CustomHeaders::new(vec![header_pair("x-one", "1")]);
    assert!(!headers.is_empty());
    assert_eq!(headers.iter().len(), 1);
}

#[test]
fn custom_headers_preserve_iteration_order() {
    let headers = CustomHeaders::new(vec![
        header_pair("x-first", "1"),
        header_pair("x-second", "2"),
        header_pair("x-third", "3"),
    ]);
    let names = headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, vec!["x-first", "x-second", "x-third"]);
}

#[test]
fn custom_headers_iteration_values_match_inputs() {
    let headers = CustomHeaders::new(vec![
        header_pair("x-alpha", "alpha"),
        header_pair("x-beta", "beta"),
    ]);
    let values = headers
        .iter()
        .map(|(_, value)| value.to_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(values, vec!["alpha", "beta"]);
}

#[test]
fn custom_headers_equality_requires_same_order() {
    let first = CustomHeaders::new(vec![header_pair("x-a", "1"), header_pair("x-b", "2")]);
    let second = CustomHeaders::new(vec![header_pair("x-b", "2"), header_pair("x-a", "1")]);
    assert_ne!(first, second);
}

#[test]
fn custom_headers_equality_requires_same_names() {
    let first = CustomHeaders::new(vec![header_pair("x-a", "1")]);
    let second = CustomHeaders::new(vec![header_pair("x-b", "1")]);
    assert_ne!(first, second);
}

#[test]
fn custom_headers_equality_requires_same_values() {
    let first = CustomHeaders::new(vec![header_pair("x-a", "1")]);
    let second = CustomHeaders::new(vec![header_pair("x-a", "2")]);
    assert_ne!(first, second);
}

#[test]
fn custom_headers_equality_detects_length_difference() {
    let first = CustomHeaders::new(vec![header_pair("x-a", "1")]);
    let second = CustomHeaders::new(vec![header_pair("x-a", "1"), header_pair("x-b", "2")]);
    assert_ne!(first, second);
}

#[test]
fn custom_headers_clone_compares_equal() {
    let headers = CustomHeaders::new(vec![header_pair("x-a", "1"), header_pair("x-b", "2")]);
    let cloned = headers.clone();
    assert_eq!(headers, cloned);
}

#[test]
fn custom_headers_duplicate_names_are_preserved() {
    let headers = CustomHeaders::new(vec![
        header_pair("x-dup", "one"),
        header_pair("x-dup", "two"),
    ]);
    assert_eq!(headers.iter().len(), 2);
    let values = headers
        .iter()
        .map(|(_, value)| value.to_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(values, vec!["one", "two"]);
}

#[test]
fn extra_headers_with_empty_headers_leaves_request_unchanged() {
    let headers = CustomHeaders::default();
    let req = Builder::new()
        .uri("https://example.com/a")
        .header("x-existing", "yes")
        .extra_headers(&headers)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(req.headers().len(), 1);
    assert_eq!(
        req.headers().get("x-existing").unwrap().to_str().unwrap(),
        "yes"
    );
}

#[test]
fn extra_headers_appends_single_header() {
    let headers = CustomHeaders::new(vec![header_pair("x-extra", "value")]);
    let req = Builder::new()
        .uri("https://example.com/a")
        .extra_headers(&headers)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.headers().get("x-extra").unwrap().to_str().unwrap(),
        "value"
    );
}

#[test]
fn extra_headers_appends_multiple_headers() {
    let headers = CustomHeaders::new(vec![
        header_pair("x-one", "1"),
        header_pair("x-two", "2"),
        header_pair("x-three", "3"),
    ]);
    let req = Builder::new()
        .uri("https://example.com/a")
        .extra_headers(&headers)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(req.headers().get("x-one").unwrap().to_str().unwrap(), "1");
    assert_eq!(req.headers().get("x-two").unwrap().to_str().unwrap(), "2");
    assert_eq!(req.headers().get("x-three").unwrap().to_str().unwrap(), "3");
}

#[test]
fn extra_headers_preserves_existing_header() {
    let headers = CustomHeaders::new(vec![header_pair("x-extra", "extra")]);
    let req = Builder::new()
        .uri("https://example.com/a")
        .header("x-existing", "existing")
        .extra_headers(&headers)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(
        req.headers().get("x-existing").unwrap().to_str().unwrap(),
        "existing"
    );
    assert_eq!(
        req.headers().get("x-extra").unwrap().to_str().unwrap(),
        "extra"
    );
}

#[test]
fn extra_headers_appends_duplicate_name_instead_of_replacing() {
    let headers = CustomHeaders::new(vec![header_pair("x-dup", "second")]);
    let req = Builder::new()
        .uri("https://example.com/a")
        .header("x-dup", "first")
        .extra_headers(&headers)
        .body(AsyncBody::empty())
        .unwrap();
    let values = req
        .headers()
        .get_all("x-dup")
        .iter()
        .map(|value| value.to_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(values, vec!["first", "second"]);
}

#[test]
fn extra_headers_keeps_duplicates_within_custom_headers() {
    let headers = CustomHeaders::new(vec![
        header_pair("x-dup", "one"),
        header_pair("x-dup", "two"),
    ]);
    let req = Builder::new()
        .uri("https://example.com/a")
        .extra_headers(&headers)
        .body(AsyncBody::empty())
        .unwrap();
    let values = req
        .headers()
        .get_all("x-dup")
        .iter()
        .map(|value| value.to_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(values, vec!["one", "two"]);
}

#[test]
fn extra_headers_does_not_alter_uri_or_method() {
    let headers = CustomHeaders::new(vec![header_pair("x-extra", "1")]);
    let req = Builder::new()
        .uri("https://example.com/path?q=1")
        .method(Method::PUT)
        .extra_headers(&headers)
        .body(AsyncBody::empty())
        .unwrap();
    assert_eq!(req.uri().to_string(), "https://example.com/path?q=1");
    assert_eq!(req.method(), Method::PUT);
}

#[test]
fn proxy_client_exposes_supplied_proxy_url() {
    let inner = RecordingClient::new();
    let proxy = Url::parse("http://proxy.example:8080").unwrap();
    let client = HttpClientWithProxy::new_url(inner, Some(proxy.clone()));
    assert_eq!(client.proxy(), Some(&proxy));
}

#[test]
fn proxy_client_none_has_no_proxy_when_constructed_with_url() {
    let inner = RecordingClient::new();
    let client = HttpClientWithProxy::new_url(inner, None);
    assert_eq!(client.proxy(), None);
}

#[test]
fn proxy_client_parses_explicit_proxy_string() {
    let inner = RecordingClient::new();
    let client = HttpClientWithProxy::new(
        inner,
        Some("http://explicit-proxy.example:3128".to_string()),
    );
    assert_eq!(
        client.proxy().map(Url::as_str),
        Some("http://explicit-proxy.example:3128/")
    );
}

#[test]
fn proxy_client_delegates_user_agent() {
    let inner = Arc::new(RecordingClient {
        last_request: Arc::new(Mutex::new(None)),
        status: StatusCode::OK,
        body: Vec::new(),
        user_agent: Some(HeaderValue::from_static("test-agent/1")),
        proxy: None,
    });
    let client = HttpClientWithProxy::new_url(inner, None);
    assert_eq!(
        client.user_agent().unwrap().to_str().unwrap(),
        "test-agent/1"
    );
}

#[test]
fn proxy_client_without_user_agent_returns_none() {
    let inner = RecordingClient::new();
    let client = HttpClientWithProxy::new_url(inner, None);
    assert!(client.user_agent().is_none());
}

#[test]
fn proxy_client_send_delegates_and_returns_response() {
    let inner = RecordingClient::with_status(StatusCode::CREATED);
    let client = HttpClientWithProxy::new_url(inner.clone(), None);
    let response =
        futures::executor::block_on(client.send(parse_follow("https://example.com/x"))).unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        inner.last().unwrap().uri.to_string(),
        "https://example.com/x"
    );
}

#[test]
fn proxy_client_deref_exposes_inner_client() {
    let inner = RecordingClient::new();
    let client = HttpClientWithProxy::new_url(inner.clone(), None);
    assert!(client.proxy().is_none());
    let response = futures::executor::block_on(HttpClient::get(
        &client,
        "https://example.com/deref",
        AsyncBody::empty(),
        false,
    ))
    .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        inner.last().unwrap().uri.to_string(),
        "https://example.com/deref"
    );
}

#[test]
fn url_client_returns_initial_base_url() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://api.example", None);
    assert_eq!(client.base_url(), "https://api.example");
}

#[test]
fn url_client_set_base_url_replaces_value() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://old.example", None);
    client.set_base_url("https://new.example");
    assert_eq!(client.base_url(), "https://new.example");
}

#[test]
fn url_client_set_base_url_accepts_owned_string() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://old.example", None);
    client.set_base_url(String::from("https://owned.example"));
    assert_eq!(client.base_url(), "https://owned.example");
}

#[test]
fn url_client_build_url_joins_path_without_extra_slash() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://api.example", None);
    assert_eq!(
        client.build_url("/v1/users"),
        "https://api.example/v1/users"
    );
}

#[test]
fn url_client_build_url_preserves_path_without_leading_slash() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://api.example", None);
    assert_eq!(client.build_url("v1/users"), "https://api.examplev1/users");
}

#[test]
fn url_client_build_url_with_base_trailing_slash() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://api.example/", None);
    assert_eq!(client.build_url("v1/users"), "https://api.example/v1/users");
}

#[test]
fn url_client_build_url_empty_path_returns_base() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://api.example", None);
    assert_eq!(client.build_url(""), "https://api.example");
}

#[test]
fn url_client_build_url_preserves_query_string() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://api.example", None);
    assert_eq!(
        client.build_url("/search?q=rust&page=2"),
        "https://api.example/search?q=rust&page=2"
    );
}

#[test]
fn url_client_build_url_after_changing_base() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://old.example", None);
    client.set_base_url("https://new.example/");
    assert_eq!(client.build_url("health"), "https://new.example/health");
}

#[test]
fn url_client_constructed_with_string_base_url() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new(inner, String::from("https://string.example"), None);
    assert_eq!(client.base_url(), "https://string.example");
}

#[test]
fn url_client_exposes_proxy_from_inner_proxy_client() {
    let inner = RecordingClient::new();
    let proxy = Url::parse("socks5://proxy.example:1080").unwrap();
    let client = HttpClientWithUrl::new_url(inner, "https://api.example", Some(proxy.clone()));
    assert_eq!(client.proxy(), Some(&proxy));
}

#[test]
fn url_client_without_proxy_reports_none() {
    let inner = RecordingClient::new();
    let client = HttpClientWithUrl::new_url(inner, "https://api.example", None);
    assert_eq!(client.proxy(), None);
}

#[test]
fn url_client_delegates_send() {
    let inner = RecordingClient::with_status(StatusCode::ACCEPTED);
    let client = HttpClientWithUrl::new_url(inner.clone(), "https://api.example", None);
    let response =
        futures::executor::block_on(client.send(parse_follow("https://api.example/test"))).unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert_eq!(
        inner.last().unwrap().uri.to_string(),
        "https://api.example/test"
    );
}

#[test]
fn url_client_delegates_user_agent() {
    let inner = Arc::new(RecordingClient {
        last_request: Arc::new(Mutex::new(None)),
        status: StatusCode::OK,
        body: Vec::new(),
        user_agent: Some(HeaderValue::from_static("url-agent")),
        proxy: None,
    });
    let client = HttpClientWithUrl::new_url(inner, "https://api.example", None);
    assert_eq!(client.user_agent().unwrap().to_str().unwrap(), "url-agent");
}

#[test]
fn client_get_builds_get_request() {
    let client = RecordingClient::new();
    let response = futures::executor::block_on(HttpClient::get(
        client.as_ref(),
        "https://example.com/get",
        AsyncBody::empty(),
        false,
    ))
    .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let request = client.last().unwrap();
    assert_eq!(request.method, Method::GET);
    assert_eq!(request.uri.to_string(), "https://example.com/get");
}

#[test]
fn client_get_follow_true_sets_follow_all_extension() {
    let client = RecordingClient::new();
    futures::executor::block_on(HttpClient::get(
        client.as_ref(),
        "https://example.com/get",
        AsyncBody::empty(),
        true,
    ))
    .unwrap();
    assert_eq!(
        client.last().unwrap().follow_redirects,
        Some(RedirectPolicy::FollowAll)
    );
}

#[test]
fn client_get_with_follow_false_uses_no_follow_policy() {
    let client = RecordingClient::new();
    futures::executor::block_on(HttpClient::get(
        client.as_ref(),
        "https://example.com/get",
        AsyncBody::empty(),
        false,
    ))
    .unwrap();
    assert_eq!(
        client.last().unwrap().follow_redirects,
        Some(RedirectPolicy::NoFollow)
    );
}

#[test]
fn client_get_with_follow_false_returns_error_for_invalid_uri() {
    let client = RecordingClient::new();
    let result = futures::executor::block_on(HttpClient::get(
        client.as_ref(),
        "not a valid uri",
        AsyncBody::empty(),
        false,
    ));
    assert!(result.is_err());
    assert!(client.last().is_none());
}

#[test]
fn client_get_with_follow_true_returns_error_for_invalid_uri() {
    let client = RecordingClient::new();
    let result = futures::executor::block_on(HttpClient::get(
        client.as_ref(),
        "://bad uri",
        AsyncBody::empty(),
        true,
    ));
    assert!(result.is_err());
    assert!(client.last().is_none());
}

#[test]
fn client_post_json_builds_post_request() {
    let client = RecordingClient::new();
    let response = futures::executor::block_on(HttpClient::post_json(
        client.as_ref(),
        "https://example.com/post",
        AsyncBody::from("{}"),
    ))
    .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let request = client.last().unwrap();
    assert_eq!(request.method, Method::POST);
    assert_eq!(request.uri.to_string(), "https://example.com/post");
}

#[test]
fn client_post_json_sets_content_type_header() {
    let client = RecordingClient::new();
    futures::executor::block_on(HttpClient::post_json(
        client.as_ref(),
        "https://example.com/post",
        AsyncBody::from("{}"),
    ))
    .unwrap();
    let request = client.last().unwrap();
    assert_eq!(
        request
            .headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap(),
        "application/json"
    );
}

#[test]
fn client_post_json_rejects_invalid_uri() {
    let client = RecordingClient::new();
    let result = futures::executor::block_on(HttpClient::post_json(
        client.as_ref(),
        "not an uri",
        AsyncBody::empty(),
    ));
    assert!(result.is_err());
    assert!(client.last().is_none());
}

#[test]
fn blocked_client_new_is_unit_struct() {
    let client = BlockedHttpClient::new();
    assert!(client.user_agent().is_none());
    assert!(client.proxy().is_none());
}

#[test]
fn blocked_client_default_reports_no_metadata() {
    let client = BlockedHttpClient::default();
    assert!(client.user_agent().is_none());
    assert!(client.proxy().is_none());
}

#[test]
fn blocked_client_send_returns_permission_denied() {
    let client = BlockedHttpClient::new();
    match futures::executor::block_on(client.send(parse_follow("https://example.com"))) {
        Ok(_) => panic!("blocked client should reject send"),
        Err(error) => {
            let io_error = error.downcast_ref::<std::io::Error>().unwrap();
            assert_eq!(io_error.kind(), std::io::ErrorKind::PermissionDenied);
            assert!(io_error.to_string().contains("BlockedHttpClient"));
        }
    }
}

#[test]
fn blocked_client_get_propagates_permission_denied() {
    let client = BlockedHttpClient::new();
    match futures::executor::block_on(HttpClient::get(
        &client,
        "https://example.com",
        AsyncBody::empty(),
        false,
    )) {
        Ok(_) => panic!("blocked client should reject get"),
        Err(error) => {
            let io_error = error.downcast_ref::<std::io::Error>().unwrap();
            assert_eq!(io_error.kind(), std::io::ErrorKind::PermissionDenied);
        }
    }
}

#[test]
fn blocked_client_post_json_propagates_permission_denied() {
    let client = BlockedHttpClient::new();
    match futures::executor::block_on(HttpClient::post_json(
        &client,
        "https://example.com",
        AsyncBody::empty(),
    )) {
        Ok(_) => panic!("blocked client should reject post_json"),
        Err(error) => {
            let io_error = error.downcast_ref::<std::io::Error>().unwrap();
            assert_eq!(io_error.kind(), std::io::ErrorKind::PermissionDenied);
        }
    }
}

#[test]
fn blocked_client_invalid_uri_still_reports_builder_error() {
    let client = BlockedHttpClient::new();
    match futures::executor::block_on(HttpClient::get(
        &client,
        "bad uri here",
        AsyncBody::empty(),
        false,
    )) {
        Ok(_) => panic!("invalid uri should fail before reaching blocked client"),
        Err(error) => assert!(error.downcast_ref::<std::io::Error>().is_none()),
    }
}

#[test]
fn async_body_default_is_empty_variant() {
    let body = AsyncBody::default();
    assert!(matches!(body.0, Inner::Empty));
    assert!(read_all(body).is_empty());
}

#[test]
fn async_body_empty_constructor_reads_empty() {
    assert!(read_all(AsyncBody::empty()).is_empty());
}

#[test]
fn async_body_from_unit_reads_empty() {
    assert!(read_all(AsyncBody::from(())).is_empty());
}

#[test]
fn async_body_from_empty_vec_reads_empty() {
    assert!(read_all(AsyncBody::from(Vec::<u8>::new())).is_empty());
}

#[test]
fn async_body_from_empty_str_reads_empty() {
    assert!(read_all(AsyncBody::from("")).is_empty());
}

#[test]
fn async_body_from_vec_preserves_bytes() {
    let result = read_all(AsyncBody::from(vec![0, 1, 2, 127, 255]));
    assert_eq!(result, vec![0, 1, 2, 127, 255]);
}

#[test]
fn async_body_from_string_preserves_utf8() {
    let result = read_text(AsyncBody::from(String::from("hello, мир")));
    assert_eq!(result, "hello, мир");
}

#[test]
fn async_body_from_static_str_preserves_contents() {
    let result = read_text(AsyncBody::from("static payload"));
    assert_eq!(result, "static payload");
}

#[test]
fn async_body_from_static_bytes_preserves_contents() {
    let result = read_all(AsyncBody::from(&b"\x00\x7f\xff"[..]));
    assert_eq!(result, vec![0, 127, 255]);
}

#[test]
fn async_body_from_bytes_preserves_contents() {
    let bytes = bytes::Bytes::from_static(b"bytes payload");
    let result = read_text(AsyncBody::from(bytes));
    assert_eq!(result, "bytes payload");
}

#[test]
fn async_body_from_bytes_constructor_preserves_contents() {
    let body = AsyncBody::from_bytes(bytes::Bytes::from_static(b"direct bytes"));
    assert_eq!(read_text(body), "direct bytes");
}

#[test]
fn async_body_from_reader_streams_contents() {
    let reader = futures::io::Cursor::new(b"reader payload".to_vec());
    let body = AsyncBody::from_reader(reader);
    assert!(matches!(body.0, Inner::AsyncReader(_)));
    assert_eq!(read_text(body), "reader payload");
}

#[test]
fn async_body_from_reader_empty_reader_reads_empty() {
    let reader = futures::io::Cursor::new(Vec::<u8>::new());
    let body = AsyncBody::from_reader(reader);
    assert!(read_all(body).is_empty());
}

#[test]
fn async_body_from_option_some_uses_inner() {
    let body = AsyncBody::from(Some("optional body"));
    assert_eq!(read_text(body), "optional body");
}

#[test]
fn async_body_from_option_none_is_empty() {
    let body = AsyncBody::from(None::<String>);
    assert!(matches!(body.0, Inner::Empty));
    assert!(read_all(body).is_empty());
}

#[test]
fn async_body_from_option_some_unit_is_empty() {
    let body = AsyncBody::from(Some(()));
    assert!(read_all(body).is_empty());
}

#[test]
fn async_body_from_json_u32_serializes_number() {
    assert_eq!(read_text(AsyncBody::from(Json(42u32))), "42");
}

#[test]
fn async_body_from_json_string_serializes_quoted() {
    assert_eq!(read_text(AsyncBody::from(Json("hello"))), "\"hello\"");
}

#[test]
fn async_body_from_json_bool_true() {
    assert_eq!(read_text(AsyncBody::from(Json(true))), "true");
}

#[test]
fn async_body_from_json_bool_false() {
    assert_eq!(read_text(AsyncBody::from(Json(false))), "false");
}

#[test]
fn async_body_from_json_unit_serializes_null() {
    assert_eq!(read_text(AsyncBody::from(Json(()))), "null");
}

#[test]
fn async_body_from_json_vec_serializes_array() {
    assert_eq!(read_text(AsyncBody::from(Json(vec![1, 2, 3]))), "[1,2,3]");
}

#[test]
fn async_body_from_json_option_none_serializes_null() {
    assert_eq!(read_text(AsyncBody::from(Json(None::<String>))), "null");
}

#[test]
fn async_body_from_json_option_some_serializes_value() {
    assert_eq!(read_text(AsyncBody::from(Json(Some("value")))), "\"value\"");
}

#[test]
fn async_body_from_json_escapes_special_characters() {
    assert_eq!(
        read_text(AsyncBody::from(Json("line\nbreak"))),
        "\"line\\nbreak\""
    );
}

#[test]
fn async_body_reads_in_chunks_to_completion() {
    let mut body = AsyncBody::from(vec![1, 2, 3, 4, 5, 6, 7, 8]);
    let mut first = [0u8; 3];
    let mut second = [0u8; 5];
    let n1 =
        futures::executor::block_on(futures::AsyncReadExt::read(&mut body, &mut first)).unwrap();
    let n2 =
        futures::executor::block_on(futures::AsyncReadExt::read(&mut body, &mut second)).unwrap();
    let n3 =
        futures::executor::block_on(futures::AsyncReadExt::read(&mut body, &mut first)).unwrap();
    assert_eq!(n1, 3);
    assert_eq!(&first, &[1, 2, 3]);
    assert_eq!(n2, 5);
    assert_eq!(&second, &[4, 5, 6, 7, 8]);
    assert_eq!(n3, 0);
}

#[test]
fn async_body_read_after_exhaustion_stays_empty() {
    let mut body = AsyncBody::from("abc");
    let mut buffer = [0u8; 4];
    futures::executor::block_on(futures::AsyncReadExt::read(&mut body, &mut buffer)).unwrap();
    let n =
        futures::executor::block_on(futures::AsyncReadExt::read(&mut body, &mut buffer)).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn async_body_clone_from_string_into_independent_bodies() {
    let text = String::from("independent");
    let first = AsyncBody::from(text.clone());
    let second = AsyncBody::from(text);
    assert_eq!(read_text(first), "independent");
    assert_eq!(read_text(second), "independent");
}
