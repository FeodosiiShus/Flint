use gpui::{MouseButton, Role};
use ui::{DiffStat, keyboard_focus_ring};

use super::*;

impl Timeline {
    pub(super) fn render_step_line(
        &self,
        index: usize,
        rows: Range<usize>,
        selector: String,
        id: SharedString,
        key: Option<EntryKey>,
        is_open: bool,
        location: Option<PathWithPosition>,
        note: Option<AnyElement>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let colors = cx.theme().colors();
        let group = SharedString::from(format!("step-line-{id}"));
        let icon = if is_open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        let (label, inner) = match self.live_line(&rows, cx) {
            Some((words, elapsed)) => {
                let label = words.clone();
                let inner = h_flex()
                    .debug_selector(|| "thread-live-step".into())
                    .gap(px(6.))
                    .items_center()
                    .min_w_0()
                    .child(
                        h_flex()
                            .w(px(16.))
                            .h(px(16.))
                            .flex_none()
                            .justify_center()
                            .items_center()
                            .child(self.pulses.spinner(IconSize::Small, Color::Muted, cx)),
                    )
                    .child(
                        div()
                            .agent_text(AgentText::Message, cx)
                            .min_w_0()
                            .truncate()
                            .child(words),
                    )
                    .when(elapsed >= SHORTEST_SHOWN_THOUGHT, |this| {
                        this.child(
                            Label::new(format_duration(elapsed))
                                .size(LabelSize::Default)
                                .color(Color::Placeholder)
                                .flex_none(),
                        )
                    })
                    .child(super::chevron::step_chevron(
                        group.clone(),
                        icon,
                        colors.text_muted,
                        colors.text,
                    ))
                    .into_any_element();
                (label, inner)
            }
            None => {
                let thread = self.thread.read(cx);
                let line =
                    steps::line_text(thread.shown_entries(), rows, thread.working_directory());
                let label = line.text.clone();
                let words = self.render_step_words(index, &line, location.as_ref(), cx);
                let inner = h_flex()
                    .gap(px(6.))
                    .items_center()
                    .min_w_0()
                    .child(words)
                    .children(line.counts.map(|(added, removed)| {
                        div().flex_none().child(
                            DiffStat::new(("step-diff-counts", index), added, removed)
                                .label_size(LabelSize::Default),
                        )
                    }))
                    .children(note)
                    .child(super::chevron::step_chevron(
                        group.clone(),
                        icon,
                        colors.text_muted,
                        colors.text,
                    ))
                    .into_any_element();
                (label, inner)
            }
        };
        h_flex()
            .id(id)
            .group(group)
            .debug_selector(move || selector)
            .tab_index(0)
            .role(Role::DisclosureTriangle)
            .aria_label(label)
            .aria_expanded(is_open)
            .focus_visible(|style| style.shadow(vec![keyboard_focus_ring(colors.border_focused)]))
            .w_full()
            .min_w_0()
            .gap(px(6.))
            .items_center()
            .cursor_pointer()
            .text_color(colors.text_muted)
            .hover(|style| style.text_color(colors.text))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when_some(key, |this, key| {
                this.on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, is_open, cx)))
            })
            .child(inner)
    }

    fn live_line(&self, rows: &Range<usize>, cx: &App) -> Option<(SharedString, Duration)> {
        let thread = self.thread.read(cx);
        if !matches!(
            thread.status,
            ThreadStatus::Working { .. } | ThreadStatus::NeedsApproval
        ) {
            return None;
        }
        let entries = thread.shown_entries();
        // A step that ends before an earlier one does not finish the line.
        let last = entries
            .get(rows.clone())?
            .iter()
            .rev()
            .find(|entry| steps::is_running(entry))?;
        // What an earlier turn left open does not run any more.
        if entries
            .get(rows.end..)?
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::User { .. }))
        {
            return None;
        }
        let words = steps::live_words(last)?;
        let now = cx.background_executor().now();
        let elapsed = match last {
            ThreadEntry::Tool(tool) => self
                .clocks
                .running_for(&EntryKey::Tool(tool.id.clone()), now),
            ThreadEntry::Thought { started, .. } => now.saturating_duration_since(*started),
            _ => return None,
        };
        Some((words, elapsed))
    }
}
