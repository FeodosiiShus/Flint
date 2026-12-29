use std::sync::Arc;

use futures::{AsyncReadExt as _, executor::block_on, future::BoxFuture};
use http::{HeaderName, HeaderValue};
use parking_lot::Mutex;

use crate::{
    AsyncBody, BlockedHttpClient, Builder, CustomHeaders, HttpClient, HttpClientWithUrl, Json,
    Method, RedirectPolicy, Request, RequestBuilderExt, Response, Url,
};

#[derive(Default)]
struct RecordingClient {
    requests: Mutex<Vec<Request<AsyncBody>>>,
}

impl HttpClient for RecordingClient {
    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        self.requests.lock().push(request);
        Box::pin(async { Ok(Response::new(AsyncBody::empty())) })
    }

    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }
}

fn headers(pairs: &[(&'static str, &'static str)]) -> CustomHeaders {
    CustomHeaders::new(
        pairs
            .iter()
            .map(|(name, value)| {
                (
                    HeaderName::from_static(name),
                    HeaderValue::from_static(value),
                )
            })
            .collect(),
    )
}

#[test]
fn get_and_post_build_the_request_they_are_named_after() {
    let client = RecordingClient::default();
    let sent = block_on(async {
        client
            .get("https://a.example/1", AsyncBody::empty(), true)
            .await?;
        client
            .get("https://a.example/2", AsyncBody::empty(), false)
            .await?;
        client.post_json("https://a.example/3", "{}".into()).await
    });
    assert!(sent.is_ok());
    let requests = client.requests.lock();
    let summary: Vec<_> = requests
        .iter()
        .map(|request| {
            (
                request.method().clone(),
                request.uri().path(),
                request.extensions().get::<RedirectPolicy>().cloned(),
                request
                    .headers()
                    .get("content-type")
                    .and_then(|value| value.to_str().ok()),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (Method::GET, "/1", Some(RedirectPolicy::FollowAll), None),
            (Method::GET, "/2", Some(RedirectPolicy::NoFollow), None),
            (Method::POST, "/3", None, Some("application/json")),
        ]
    );
}

#[test]
fn an_invalid_address_or_a_blocked_client_fails_without_sending() {
    let client = RecordingClient::default();
    let get = block_on(client.get("not an address", AsyncBody::empty(), false));
    let post = block_on(client.post_json("not an address", AsyncBody::empty()));
    assert!(get.is_err() && post.is_err());
    assert!(client.requests.lock().is_empty());

    let blocked =
        block_on(BlockedHttpClient::new().get("https://a.example", AsyncBody::empty(), false));
    let kind = blocked.err().and_then(|error| {
        error
            .downcast_ref::<std::io::Error>()
            .map(|error| error.kind())
    });
    assert_eq!(kind, Some(std::io::ErrorKind::PermissionDenied));
}

#[test]
fn custom_headers_are_added_to_the_ones_already_there() {
    let request = Builder::new()
        .uri("https://a.example")
        .header("x-a", "first")
        .extra_headers(&headers(&[("x-a", "second"), ("x-b", "third")]))
        .body(AsyncBody::empty());
    let sent: Vec<_> = request
        .iter()
        .flat_map(|request| request.headers())
        .map(|(name, value)| (name.as_str(), value.to_str().unwrap_or_default()))
        .collect();
    assert_eq!(
        sent,
        [("x-a", "first"), ("x-a", "second"), ("x-b", "third")]
    );
}

#[test]
fn custom_headers_differ_by_name_value_order_and_count() {
    let original = headers(&[("x-a", "1"), ("x-b", "2")]);
    assert_eq!(original, headers(&[("x-a", "1"), ("x-b", "2")]));
    for other in [
        headers(&[("x-c", "1"), ("x-b", "2")]),
        headers(&[("x-a", "3"), ("x-b", "2")]),
        headers(&[("x-b", "2"), ("x-a", "1")]),
        headers(&[("x-a", "1")]),
    ] {
        assert_ne!(original, other);
    }
}

#[test]
fn a_path_is_appended_to_the_base_url_as_it_is_written() {
    let client = HttpClientWithUrl::new_url(
        Arc::new(RecordingClient::default()),
        "https://old.example",
        None,
    );
    client.set_base_url("https://new.example");
    assert_eq!(client.build_url("/a?b=c"), "https://new.example/a?b=c");
}

#[test]
fn every_kind_of_body_is_read_back() {
    let cases = [
        (AsyncBody::empty(), ""),
        (AsyncBody::from(None::<String>), ""),
        (AsyncBody::from("text"), "text"),
        (AsyncBody::from(String::from("string")), "string"),
        (AsyncBody::from(b"vector".to_vec()), "vector"),
        (
            AsyncBody::from_bytes(bytes::Bytes::from_static(b"bytes")),
            "bytes",
        ),
        (
            AsyncBody::from_reader(futures::io::Cursor::new(b"reader".to_vec())),
            "reader",
        ),
        (AsyncBody::from(Json(vec![1, 2])), "[1,2]"),
    ];
    for (mut body, expected) in cases {
        let mut text = String::new();
        let read = block_on(body.read_to_string(&mut text));
        assert!(read.is_ok(), "{expected}");
        assert_eq!(text, expected);
    }
}
