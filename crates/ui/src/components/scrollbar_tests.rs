use super::*;
use gpui::point;

#[test]
fn default_reveal_policy_reveals_for_content_changes() {
    assert_eq!(
        ScrollbarRevealPolicy::default(),
        ScrollbarRevealPolicy::ScrollOrContentChange
    );
    assert!(ScrollbarRevealPolicy::default().should_reveal(true, false));
}

#[test]
fn scroll_only_reveal_policy_ignores_content_changes() {
    assert!(!ScrollbarRevealPolicy::ScrollOnly.should_reveal(true, false));
    assert!(ScrollbarRevealPolicy::ScrollOnly.should_reveal(false, true));
}

#[test]
fn scrollbar_position_detects_user_scrolling() {
    let previous = ScrollbarPosition {
        offset: point(px(0.), px(-100.)),
        max_offset: point(px(0.), px(500.)),
    };
    let current = ScrollbarPosition {
        offset: point(px(0.), px(-120.)),
        max_offset: previous.max_offset,
    };

    assert!(current.changed_independently_of_content(previous, ScrollbarAxis::Vertical));
}

#[test]
fn scrollbar_position_ignores_content_growth() {
    let previous = ScrollbarPosition {
        offset: point(px(0.), px(-100.)),
        max_offset: point(px(0.), px(500.)),
    };
    let current = ScrollbarPosition {
        offset: previous.offset,
        max_offset: point(px(0.), px(520.)),
    };

    assert!(!current.changed_independently_of_content(previous, ScrollbarAxis::Vertical));
}

#[test]
fn scrollbar_position_ignores_content_growth_while_anchored_to_bottom() {
    let previous = ScrollbarPosition {
        offset: point(px(0.), px(-500.)),
        max_offset: point(px(0.), px(500.)),
    };
    let current = ScrollbarPosition {
        offset: point(px(0.), px(-520.)),
        max_offset: point(px(0.), px(520.)),
    };

    assert!(!current.changed_independently_of_content(previous, ScrollbarAxis::Vertical));
}

#[test]
fn scrollbar_position_detects_scrolling_during_content_growth() {
    let previous = ScrollbarPosition {
        offset: point(px(0.), px(-500.)),
        max_offset: point(px(0.), px(500.)),
    };
    let current = ScrollbarPosition {
        offset: point(px(0.), px(-510.)),
        max_offset: point(px(0.), px(520.)),
    };

    assert!(current.changed_independently_of_content(previous, ScrollbarAxis::Vertical));
}
