//! The text of an agent as it is drawn: in answers, thoughts, plans and subagents.

use std::{rc::Rc, sync::Arc};

use gpui::{App, Entity, Image, Window};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};

use crate::text_style::answer_element;

use super::{
    super::{file_cards::html_pages, links, links::NamedFiles, picture_viewer},
    Timeline,
};

/// Shows a diagram large, in the viewer of the pictures.
fn open_diagram(image: Arc<Image>, window: &mut Window, cx: &mut App) {
    let pictures = [picture_viewer::ViewedPicture::Data {
        image,
        name: Some("Diagram".into()),
    }];
    let action = picture_viewer::ViewPictures {
        pictures: pictures.into(),
        index: 0,
    };
    window.dispatch_action(Box::new(action), cx);
}

impl Timeline {
    pub(super) fn agent_markdown(
        &self,
        markdown: &Entity<Markdown>,
        style: &MarkdownStyle,
        cx: &App,
    ) -> MarkdownElement {
        let timeline = self.this.clone();
        let directory = self.thread.read(cx).working_directory().to_path_buf();
        let named_files = self.named_files.clone();
        let named_from = directory.clone();
        let clicked_markdown = markdown.clone();
        html_pages::with_page_buttons(answer_element(markdown.clone(), style.clone()))
            .on_url_click(move |url, window, cx| {
                if let Some(slug) = links::heading_slug(&url) {
                    let markdown = clicked_markdown.clone();
                    window.defer(cx, move |_, cx| {
                        markdown.update(cx, |markdown, cx| {
                            markdown.scroll_to_heading_when_parsed(slug, cx);
                        });
                    });
                } else {
                    links::follow(&url, &directory, &timeline, window, cx)
                }
            })
            .on_code_span_link(move |code, cx| {
                NamedFiles::link(&named_files, code, &named_from, cx)
            })
            .diagrams(Rc::new(open_diagram))
    }
}
