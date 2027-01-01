use super::*;

#[test]
fn commit_count_tooltip_names_only_the_directions_that_have_commits() {
    for (incoming, outgoing, tooltip) in [
        (3, 2, "3 incoming and 2 outgoing commits"),
        (1, 1, "1 incoming and 1 outgoing commits"),
        (1, 0, "1 incoming commit"),
        (4, 0, "4 incoming commits"),
        (0, 1, "1 outgoing commit"),
        (0, 7, "7 outgoing commits"),
        (0, 0, "0 outgoing commits"),
    ] {
        assert_eq!(
            delegate::commit_counts_tooltip(incoming, outgoing),
            tooltip,
            "{incoming} in, {outgoing} out"
        );
    }
}

#[test]
fn commit_counts_are_capped_at_ninety_nine_plus() {
    for (count, label) in [
        (0, "0"),
        (1, "1"),
        (98, "98"),
        (99, "99"),
        (100, "99+"),
        (u32::MAX, "99+"),
    ] {
        assert_eq!(delegate::commit_count_label(count), label, "{count}");
    }
}

#[test]
fn ref_icons_follow_the_intellij_priority() {
    assert_eq!(
        delegate::ref_icon(true, true, false),
        IconName::CurrentBranchFavoriteLabel
    );
    assert_eq!(
        delegate::ref_icon(true, false, false),
        IconName::CurrentBranchLabel
    );
    assert_eq!(delegate::ref_icon(false, true, false), IconName::StarFilled);
    assert_eq!(delegate::ref_icon(false, false, true), IconName::TagLabel);
    assert_eq!(
        delegate::ref_icon(false, false, false),
        IconName::BranchNode
    );
}
