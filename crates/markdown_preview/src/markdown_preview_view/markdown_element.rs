use gpui::{Context, Window};
use markdown::{
    CodeBlockRenderer, CopyButtonVisibility, MarkdownElement, MarkdownFont, MarkdownStyle,
    WrapButtonVisibility,
};
use util::{ResultExt, paths::PathStyle};

use super::{MarkdownPreview, handle_url_click, resolve_preview_image, toggle_task_checkbox};

impl MarkdownPreview {
    pub(super) fn render_markdown_element(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MarkdownElement {
        let workspace_directory = self.project.as_ref().and_then(|project| {
            project
                .read(cx)
                .worktrees(cx)
                .next()
                .map(|tree| tree.read(cx).abs_path().to_path_buf())
        });
        let base_directory = self.base_directory();
        let project = self.project.clone();
        let source_project_path = self.source_project_path.clone();
        let preview = cx.entity().downgrade();

        MarkdownElement::new(
            self.markdown.clone(),
            crate::reading_page::style(
                MarkdownStyle::themed(MarkdownFont::Preview, window, cx),
                cx,
            ),
        )
        .input_focus_handle(self.focus_handle.clone())
        .code_block_renderer(CodeBlockRenderer::Default {
            copy_button_visibility: CopyButtonVisibility::AlwaysVisible,
            wrap_button_visibility: WrapButtonVisibility::AlwaysVisible,
            border: false,
        })
        .scroll_handle(self.scroll_handle.clone())
        .image_resolver(move |dest_url, cx| {
            resolve_preview_image(
                dest_url,
                base_directory.as_deref(),
                workspace_directory.as_deref(),
                project.as_ref(),
                source_project_path.as_ref(),
                PathStyle::local(),
                cx,
            )
        })
        .on_url_click({
            let preview = preview.clone();
            move |url, window, cx| {
                handle_url_click(url, &preview, window, cx);
            }
        })
        .on_url_hover({
            let preview = preview.clone();
            move |hovered_url, _window, cx| {
                preview
                    .update(cx, |preview, cx| {
                        if preview.hovered_url != hovered_url {
                            preview.hovered_link_label = hovered_url
                                .as_ref()
                                .map(|url| crate::reading_link_preview::link_preview_label(url));
                            preview.hovered_url = hovered_url;
                            cx.notify();
                        }
                    })
                    .log_err();
            }
        })
        .on_checkbox_toggle(move |source_range, checked, window, cx| {
            toggle_task_checkbox(&preview, source_range, checked, window, cx);
        })
    }
}

#[cfg(test)]
mod tests;
