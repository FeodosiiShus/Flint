use crate::Tooltip;
use crate::prelude::*;
use num_format::{Locale, ToFormattedString};

#[derive(IntoElement, RegisterComponent)]
pub struct DiffStat {
    id: ElementId,
    added: usize,
    removed: usize,
    label_size: LabelSize,
    tooltip: Option<SharedString>,
}

impl DiffStat {
    pub fn new(id: impl Into<ElementId>, added: usize, removed: usize) -> Self {
        Self {
            id: id.into(),
            added,
            removed,
            label_size: LabelSize::Small,
            tooltip: None,
        }
    }

    pub fn label_size(mut self, label_size: LabelSize) -> Self {
        self.label_size = label_size;
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

impl RenderOnce for DiffStat {
    fn render(self, _: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tooltip = self.tooltip;

        h_flex()
            .id(self.id)
            .gap(px(6.))
            .when(self.added > 0, |this| {
                this.child(
                    Label::new(added_text(self.added))
                        .color(Color::VersionControlAdded)
                        .size(self.label_size),
                )
            })
            .when(self.removed > 0, |this| {
                this.child(
                    Label::new(removed_text(self.removed))
                        .color(Color::VersionControlDeleted)
                        .size(self.label_size),
                )
            })
            .when_some(tooltip, |this, tooltip| {
                this.tooltip(Tooltip::text(tooltip))
            })
    }
}

fn added_text(count: usize) -> String {
    format!("+{}", count.to_formatted_string(&Locale::en))
}

fn removed_text(count: usize) -> String {
    format!("\u{2212}{}", count.to_formatted_string(&Locale::en))
}

impl Component for DiffStat {
    fn scope() -> ComponentScope {
        ComponentScope::VersionControl
    }

    fn description() -> &'static str {
        "A compact summary of additions and deletions for a diff, \
        displayed as colored insertion and deletion counts."
    }

    fn preview(_window: &mut Window, _cx: &mut App) -> AnyElement {
        let example = |name: &'static str, added, removed| {
            single_example(name, DiffStat::new(name, added, removed).into_any_element())
        };
        v_flex()
            .child(example_group_with_title(
                "Lines",
                vec![
                    example("Added and removed", 12, 3),
                    example("Only added", 12, 0),
                    example("Many", 1_234, 5_678),
                ],
            ))
            .child(example_group_with_title(
                "Beside a name",
                vec![single_example(
                    "A changed file",
                    h_flex()
                        .gap_1p5()
                        .child(Label::new("Cargo.toml"))
                        .child(DiffStat::new("file", 3, 3))
                        .into_any_element(),
                )],
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_have_a_sign_right_before_them() {
        assert_eq!(added_text(12), "+12");
        assert_eq!(removed_text(3), "\u{2212}3");
        assert_eq!(added_text(1_234), "+1,234");
    }
}
