//! The table of the usage details.

use super::*;

pub(super) fn usage_details_table(rows: &[(SharedString, SharedString)]) -> AnyElement {
    v_flex()
        .w(px(306.))
        .gap(px(2.))
        .children(rows.iter().map(|(label, value)| {
            if value.is_empty() {
                Label::new(label.clone())
                    .color(Color::Default)
                    .into_any_element()
            } else {
                // A limit reads "3% · resets in 2h": the reset stands alone at the right.
                let (amount, reset) = match value.split_once(" · ") {
                    Some((amount, reset)) => (SharedString::from(amount.to_string()), Some(reset)),
                    None => (value.clone(), None),
                };
                h_flex()
                    .w_full()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(92.))
                            .flex_none()
                            .child(Label::new(limit_name(label)).color(Color::Muted)),
                    )
                    .child(div().flex_1().min_w_0().child(Label::new(amount)))
                    .children(
                        reset.map(|reset| Label::new(reset.to_string()).color(Color::Placeholder)),
                    )
                    .into_any_element()
            }
        }))
        .into_any_element()
}
