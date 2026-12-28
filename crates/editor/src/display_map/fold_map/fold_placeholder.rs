use super::FoldId;
use gpui::{AnyElement, App, SharedString, Stateful, StatefulInteractiveElement, px};
use multi_buffer::Anchor;
use std::{any::TypeId, fmt, ops::Range, sync::Arc};
use ui::{
    CHIP_HEIGHT, GLASS_RADIUS_XSMALL, IntoElement as _, OPEN_FILL_OPACITY, PRESSED_FILL_OPACITY,
    light_fill,
};

#[derive(Clone)]
pub struct FoldPlaceholder {
    /// Creates an element to represent this fold's placeholder.
    pub render: Arc<dyn Send + Sync + Fn(FoldId, Range<Anchor>, &mut App) -> AnyElement>,
    /// If true, the element is constrained to the shaped width of an ellipsis.
    pub constrain_width: bool,
    /// If true, merges the fold with an adjacent one.
    pub merge_adjacent: bool,
    /// Category of the fold. Useful for carefully removing from overlapping folds.
    pub type_tag: Option<TypeId>,
    /// Text provided by the language server to display in place of the folded range.
    /// When set, this is used instead of the default "⋯" ellipsis.
    pub collapsed_text: Option<SharedString>,
}

impl Default for FoldPlaceholder {
    fn default() -> Self {
        Self {
            render: Arc::new(|_, _, _| gpui::Empty.into_any_element()),
            constrain_width: true,
            merge_adjacent: true,
            type_tag: None,
            collapsed_text: None,
        }
    }
}

impl FoldPlaceholder {
    /// Returns a styled `Div` container with the standard fold‐placeholder
    /// look (background, hover, active, rounded corners, full size).
    /// Callers add children and event handlers on top.
    pub fn fold_element_with(
        fold_id: FoldId,
        content: impl gpui::IntoElement,
        cx: &App,
    ) -> AnyElement {
        use gpui::{Element as _, ParentElement as _, Styled as _};
        gpui::div()
            .px(px(2.))
            .child(Self::fold_element(fold_id, cx).child(content))
            .into_any()
    }

    pub fn fold_element(fold_id: FoldId, cx: &App) -> Stateful<gpui::Div> {
        use gpui::{InteractiveElement as _, Styled as _};
        use theme::ActiveTheme as _;
        let colors = cx.theme().colors();
        let fill = light_fill(OPEN_FILL_OPACITY, cx);
        let hover_fill = light_fill(PRESSED_FILL_OPACITY, cx);
        let hover_text = colors.text;
        gpui::div()
            .id(fold_id)
            .flex()
            .items_center()
            .h(CHIP_HEIGHT)
            .px(px(6.))
            .rounded(GLASS_RADIUS_XSMALL)
            .text_size(px(12.))
            .line_height(px(18.))
            .text_color(colors.text_muted)
            .bg(fill)
            .hover(move |style| style.bg(hover_fill).text_color(hover_text))
            .active(move |style| style.bg(hover_fill))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test() -> Self {
        Self {
            render: Arc::new(|_id, _range, _cx| gpui::Empty.into_any_element()),
            constrain_width: true,
            merge_adjacent: true,
            type_tag: None,
            collapsed_text: None,
        }
    }
}

impl fmt::Debug for FoldPlaceholder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FoldPlaceholder")
            .field("constrain_width", &self.constrain_width)
            .field("collapsed_text", &self.collapsed_text)
            .finish()
    }
}

impl Eq for FoldPlaceholder {}

impl PartialEq for FoldPlaceholder {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.render, &other.render)
            && self.constrain_width == other.constrain_width
            && self.collapsed_text == other.collapsed_text
    }
}
