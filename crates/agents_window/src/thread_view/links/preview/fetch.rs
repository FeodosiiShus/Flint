//! Fetching a page and its picture, with limits of size, redirects and time.

use std::{io::Cursor, sync::Arc, time::Duration};

use futures::{AsyncReadExt as _, FutureExt as _, pin_mut, select_biased};
use gpui::{BackgroundExecutor, Image, ImageFormat};
use http_client::{AsyncBody, HttpClient, Request, Url, http::header};
use reqwest_client::is_public_web_url;

use super::{Page, page};

const DEADLINE: Duration = Duration::from_secs(3);
const MAX_PAGE_BYTES: u64 = 512 * 1024;
const MAX_PICTURE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
/// A small file can hold a huge picture.
const MAX_PICTURE_SIDE: u32 = 4096;

pub(super) fn allowed(address: &str) -> Option<Url> {
    Url::parse(address).ok().filter(is_public_web_url)
}

struct Answer {
    url: Url,
    content_type: String,
    body: Vec<u8>,
}

/// The body of `url`, redirects followed, each checked like the first address. At most
/// `limit` bytes of it are read.
async fn get(
    client: &Arc<dyn HttpClient>,
    mut url: Url,
    accept: &str,
    limit: u64,
) -> Option<Answer> {
    for _ in 0..=MAX_REDIRECTS {
        if !is_public_web_url(&url) {
            return None;
        }
        let request = Request::get(url.as_str())
            .header(header::ACCEPT, accept)
            .body(AsyncBody::empty())
            .ok()?;
        // A page that cannot be reached has no preview; the menu says nothing about it.
        let response = client.send(request).await.ok()?;
        let text = |name| response.headers().get(name)?.to_str().ok();
        if response.status().is_redirection() {
            url = url.join(text(header::LOCATION)?).ok()?;
            continue;
        }
        if !response.status().is_success() {
            return None;
        }
        let content_type = text(header::CONTENT_TYPE)?
            .split(';')
            .next()?
            .trim()
            .to_ascii_lowercase();
        let mut body = Vec::new();
        response
            .into_body()
            .take(limit)
            .read_to_end(&mut body)
            .await
            .ok()?;
        return Some(Answer {
            url,
            content_type,
            body,
        });
    }
    None
}

/// The first frame of a picture, made as small as it is shown.
fn thumbnail(bytes: &[u8]) -> Option<Arc<Image>> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PICTURE_SIDE);
    limits.max_image_height = Some(MAX_PICTURE_SIDE);
    reader.limits(limits);
    let small = reader.decode().ok()?.thumbnail(480, 160);
    let mut png = Cursor::new(Vec::new());
    small.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(Arc::new(Image::from_bytes(
        ImageFormat::Png,
        png.into_inner(),
    )))
}

async fn picture(client: &Arc<dyn HttpClient>, url: Url) -> Option<Arc<Image>> {
    let answer = get(client, url, "image/*", MAX_PICTURE_BYTES + 1).await?;
    let is_whole = answer.body.len() as u64 <= MAX_PICTURE_BYTES;
    let is_shown = ["image/png", "image/jpeg", "image/gif", "image/webp"]
        .contains(&answer.content_type.as_str());
    thumbnail(&answer.body).filter(|_| is_whole && is_shown)
}

/// What the page at `url` says about itself, within [`DEADLINE`]. A picture that is late or
/// refused leaves the words.
pub(super) async fn page(
    client: Arc<dyn HttpClient>,
    url: Url,
    executor: BackgroundExecutor,
) -> Option<Page> {
    let deadline = executor.timer(DEADLINE).fuse();
    pin_mut!(deadline);
    let answer = {
        let answer = get(&client, url, "text/html", MAX_PAGE_BYTES).fuse();
        pin_mut!(answer);
        select_biased! {
            answer = answer => answer?,
            () = deadline => return None,
        }
    };
    if answer.content_type != "text/html" {
        return None;
    }
    let said = page::read(&String::from_utf8_lossy(&answer.body));
    if said.title.is_empty() {
        return None;
    }
    let site = if said.site.is_empty() {
        answer.url.host_str()?.to_string().into()
    } else {
        said.site
    };
    let mut page = Page {
        title: said.title,
        site,
        description: said.description,
        picture: None,
    };
    if let Some(address) = said.picture
        && let Ok(address) = answer.url.join(&address)
    {
        let picture = picture(&client, address).fuse();
        pin_mut!(picture);
        select_biased! {
            picture = picture => page.picture = picture,
            () = deadline => {}
        }
    }
    Some(page)
}

#[cfg(test)]
mod temporary_real_sites {
    use super::*;
    use reqwest_client::PublicOnlyClient;

    /// Temporary, to be taken out again: fetches real sites, and fails to show what they gave.
    #[gpui::test]
    async fn temporary_real_sites_are_fetched(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let client: Arc<dyn HttpClient> =
            Arc::new(PublicOnlyClient::new("Flint").expect("the client is built"));
        let mut report = String::new();
        for address in ["https://example.com/", "https://github.com/"] {
            let url = allowed(address).expect("a public address");
            let request = Request::get(address)
                .body(AsyncBody::empty())
                .expect("a request");
            let status = match client.send(request).await {
                Ok(response) => response.status().to_string(),
                Err(error) => format!("{error:#}"),
            };
            let found = page(client.clone(), url, cx.executor()).await.map(|page| {
                format!(
                    "title {:?}, site {:?}, picture {}",
                    page.title,
                    page.site,
                    page.picture.is_some()
                )
            });
            report.push_str(&format!(
                "\nREAL-SITE {address}: status {status}; {found:?}"
            ));
        }
        panic!("{report}");
    }
}
