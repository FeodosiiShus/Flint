use std::sync::Arc;

use futures::{executor::block_on, future::BoxFuture};
use http::HeaderValue;
use parking_lot::Mutex;

use super::*;
use crate::{RedirectPolicy, Response, StatusCode};

/// Answers every request with the same response and remembers what was asked for.
struct StaticClient {
    status: StatusCode,
    body: String,
    requested: Mutex<Option<(String, Option<RedirectPolicy>)>>,
}

impl StaticClient {
    fn new(status: StatusCode, body: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            status,
            body: body.into(),
            requested: Mutex::new(None),
        })
    }
}

impl HttpClient for StaticClient {
    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let redirects = request.extensions().get::<RedirectPolicy>().cloned();
        *self.requested.lock() = Some((request.uri().to_string(), redirects));
        let response = Response::builder()
            .status(self.status)
            .body(AsyncBody::from(self.body.clone()));
        Box::pin(async move { Ok(response?) })
    }

    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }
}

fn release(tag: &str, prerelease: bool, has_asset: bool) -> String {
    let assets = if has_asset {
        r#"[{"name": "a", "browser_download_url": "u"}]"#
    } else {
        "[]"
    };
    format!(
        r#"{{"tag_name": "{tag}", "prerelease": {prerelease}, "assets": {assets},
            "tarball_url": "t", "zipball_url": "z"}}"#
    )
}

#[test]
fn the_latest_release_is_the_first_of_the_channel_that_has_what_is_needed() {
    let releases = format!(
        "[{},{},{}]",
        release("beta", true, false),
        release("without-assets", false, false),
        release("with-assets", false, true)
    );
    let cases = [
        (false, true, Some("beta")),
        (false, false, Some("without-assets")),
        (true, false, Some("with-assets")),
        (true, true, None),
    ];
    for (require_assets, pre_release, expected) in cases {
        let client = StaticClient::new(StatusCode::OK, releases.clone());
        let found = block_on(latest_github_release(
            "owner/name",
            require_assets,
            pre_release,
            client.clone(),
        ));
        assert_eq!(
            found.ok().map(|release| release.tag_name).as_deref(),
            expected,
            "assets {require_assets}, prerelease {pre_release}"
        );
        assert_eq!(
            *client.requested.lock(),
            Some((
                "https://api.github.com/repos/owner/name/releases".to_string(),
                Some(RedirectPolicy::FollowAll)
            ))
        );
    }
}

#[test]
fn a_release_is_requested_by_its_tag() {
    let client = StaticClient::new(StatusCode::OK, release("v4", false, false));
    let found = block_on(get_release_by_tag_name("owner/name", "v4", client.clone()));
    assert_eq!(
        found.ok().map(|release| release.tag_name).as_deref(),
        Some("v4")
    );
    let requested = client.requested.lock().clone().map(|(url, _)| url);
    assert_eq!(
        requested.as_deref(),
        Some("https://api.github.com/repos/owner/name/releases/tags/v4")
    );
}

#[test]
fn an_answer_that_is_no_release_says_what_github_sent() {
    let cases = [
        (
            StatusCode::NOT_FOUND,
            "no such thing",
            "404",
            "no such thing",
        ),
        (StatusCode::OK, "not json", "deserializing", "release"),
    ];
    for (status, body, first, second) in cases {
        let by_channel = block_on(latest_github_release(
            "owner/name",
            false,
            false,
            StaticClient::new(status, body),
        ));
        let by_tag = block_on(get_release_by_tag_name(
            "owner/name",
            "v1",
            StaticClient::new(status, body),
        ));
        for result in [by_channel, by_tag] {
            let error = result.map(|_| ()).map_err(|error| error.to_string());
            assert!(
                matches!(&error, Err(message) if message.contains(first) && message.contains(second)),
                "{status}: {error:?}"
            );
        }
    }
}
