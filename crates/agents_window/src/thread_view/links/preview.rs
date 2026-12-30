//! What a clicked web link leads to, shown in its menu: the title, the site, two lines of
//! description and the picture of the page. Only the click that opens the menu fetches, and
//! everything the page says is shown as plain text.

mod fetch;
mod page;

use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Global, Image, ObjectFit, SharedString,
    Task, img,
};
use http_client::HttpClient;
use reqwest_client::PublicOnlyClient;
use settings::Settings as _;
use ui::prelude::*;
use util::ResultExt as _;
use workspace::{AppState, WorkspaceSettings};

use crate::design;

/// The client previews are fetched with, made for the first one. Without this global, as in the
/// tests of everything else, nothing is fetched. Tests of previews put a fake client here.
#[derive(Default)]
pub(crate) struct PreviewClient(pub(crate) Option<Arc<dyn HttpClient>>);

impl Global for PreviewClient {}

#[derive(Debug, Default)]
struct Page {
    title: SharedString,
    site: SharedString,
    description: SharedString,
    picture: Option<Arc<Image>>,
}

pub(crate) struct Preview {
    /// `None` while the page is fetched.
    page: Option<Option<Page>>,
    _fetch: Task<()>,
}

/// The guarded client, unless the user goes through a proxy: that would be gone around, and a
/// proxy itself would resolve names unchecked.
fn client(cx: &mut App) -> Option<Arc<dyn HttpClient>> {
    if let Some(client) = &cx.try_global::<PreviewClient>()?.0 {
        return Some(client.clone());
    }
    if AppState::try_global(cx)?
        .client
        .http_client()
        .proxy()
        .is_some()
    {
        return None;
    }
    let client: Arc<dyn HttpClient> = Arc::new(PublicOnlyClient::new("Flint").log_err()?);
    cx.set_global(PreviewClient(Some(client.clone())));
    Some(client)
}

pub(crate) fn init(cx: &mut App) {
    cx.set_global(PreviewClient::default());
}

impl Preview {
    /// Starts to fetch `address`, if it has a preview. Call this for a click only.
    pub(super) fn start(address: &str, cx: &mut App) -> Option<Entity<Self>> {
        let is_on = WorkspaceSettings::try_get(cx)
            .is_some_and(|settings| settings.agents_window_link_preview);
        let url = fetch::allowed(address).filter(|_| is_on)?;
        let client = client(cx)?;
        Some(cx.new(|cx: &mut Context<Self>| {
            let executor = cx.background_executor().clone();
            let fetched = cx.background_spawn(fetch::page(client, url, executor));
            Self {
                page: None,
                _fetch: cx.spawn(async move |this, cx| {
                    let page = fetched.await;
                    this.update(cx, |this, cx| {
                        this.page = Some(page);
                        cx.notify();
                    })
                    .log_err();
                }),
            }
        }))
    }

    /// Whether the menu is to hold no room for it: there is nothing to show.
    pub(super) fn is_missing(&self) -> bool {
        matches!(self.page, Some(None))
    }

    /// Lets the decoded picture go with the menu.
    pub(super) fn forget(&self, cx: &mut App) {
        if let Some(Some(page)) = &self.page
            && let Some(picture) = &page.picture
        {
            picture.clone().remove_asset(cx);
        }
    }

    /// As high while the page is fetched as with it, so that the menu does not jump.
    pub(super) fn render(&self) -> AnyElement {
        let block = h_flex()
            .w_full()
            .h(design::THUMBNAIL_HEIGHT)
            .gap_2()
            .items_start()
            .overflow_hidden();
        let Some(Some(page)) = &self.page else {
            return block
                .debug_selector(|| "link-preview-loading".into())
                .child(
                    Label::new("Loading preview…")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
                .into_any_element();
        };
        let line = |name: &'static str, text: &SharedString| {
            let shown = text.clone();
            div()
                .w_full()
                .debug_selector(move || format!("link-preview-{name}: {shown}"))
        };
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                line("title", &page.title).child(
                    Label::new(page.title.clone())
                        .size(LabelSize::Small)
                        .truncate(),
                ),
            )
            .child(
                line("site", &page.site).child(
                    Label::new(page.site.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .child(
                line("description", &page.description).child(
                    Label::new(page.description.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .line_clamp(2),
                ),
            );
        block
            .child(words)
            .children(page.picture.clone().map(|picture| {
                div()
                    .flex_none()
                    .debug_selector(|| "link-preview-picture".into())
                    .child(
                        img(picture)
                            .size(design::THUMBNAIL_HEIGHT)
                            .object_fit(ObjectFit::Cover)
                            .rounded_md(),
                    )
            }))
            .into_any_element()
    }
}
