use ui::{prelude::*, strong_text};

use super::model::NodeKind;
use crate::branch_refs::RefKind;

pub(super) fn render_row_icon(kind: &NodeKind, cx: &App) -> Option<impl IntoElement> {
    let (icon, color) = row_icon(kind, cx)?;
    Some(
        div()
            .flex_none()
            .debug_selector(move || format!("BRANCH_ICON-{icon:?}"))
            .child(Icon::new(icon).size(IconSize::Medium).color(color)),
    )
}

fn row_icon(kind: &NodeKind, cx: &App) -> Option<(IconName, Color)> {
    match kind {
        NodeKind::Ref(info) => Some(match (info.is_current, info.is_favorite) {
            (true, true) => (
                IconName::CurrentBranchFavoriteLabel,
                Color::Custom(strong_text(cx)),
            ),
            (true, false) => (IconName::CurrentBranchLabel, Color::Custom(strong_text(cx))),
            (false, true) => (IconName::NodesStar, Color::Warning),
            (false, false) if info.target.kind == RefKind::Tag => {
                (IconName::TagLabel, Color::Muted)
            }
            (false, false) => (IconName::BranchNode, Color::Muted),
        }),
        NodeKind::Group { .. } | NodeKind::RemoteGroup => {
            Some((IconName::NodesFolder, Color::Muted))
        }
        NodeKind::Head | NodeKind::TopLevel(_) => None,
    }
}
