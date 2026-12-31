use super::*;

impl Timeline {
    pub(in crate::thread_view) fn row_in_sight(&self, row: usize) -> bool {
        let list = self.shown_list();
        let viewport = list.viewport_bounds();
        let upper = viewport.top() + self.find_clearance.get();
        let visible_bottom = viewport.bottom() - self.bottom_inset.get();
        list.bounds_for_item(row)
            .is_some_and(|bounds| bounds.bottom() > upper && bounds.top() < visible_bottom)
    }

    pub(in crate::thread_view) fn reveal_text(
        &mut self,
        row: usize,
        markdown: &Entity<Markdown>,
        source_index: usize,
        cx: &mut Context<Self>,
    ) {
        if self.opened.is_none() {
            self.open_row_for_text(row, cx);
        }
        if !self.row_in_sight(row) {
            self.scroll_to_row(row, cx);
        } else {
            self.shown_list().pause_following_tail();
            cx.notify();
        }
        if self.searches_in_row(row, markdown, cx) {
            markdown.update(cx, |markdown, cx| {
                markdown.expand_code_block_at(source_index, cx);
                markdown.request_scroll_to_source_index_at_top(source_index, cx)
            });
        }
    }

    fn open_row_for_text(&mut self, row: usize, cx: &mut Context<Self>) {
        let mut remeasure = Vec::new();
        let folded = self
            .folded_run_at(row)
            .map(|(run, key)| (run.rows.clone(), key));
        if let Some((rows, run_key)) = folded
            && !self.is_expanded(&run_key, false)
        {
            self.disclosed.insert(run_key, true);
            remeasure.push(rows);
        }
        let key = self.row_key(row);
        let should_open = match self.thread.read(cx).shown_entries().get(row) {
            Some(ThreadEntry::User { .. }) => self
                .messages
                .get(row)
                .and_then(Option::as_ref)
                .is_some_and(|message| message.is_long && !message.is_open),
            Some(ThreadEntry::Tool(tool)) => {
                let key = EntryKey::Tool(tool.id.clone());
                self.card_texts.contains_key(&(key.clone(), CardPart::Plan))
                    && !self.is_expanded(&key, false)
            }
            _ => false,
        };
        if should_open && let Some(key) = key {
            self.disclosed.insert(key.clone(), true);
            if matches!(key, EntryKey::User { .. })
                && let Some(message) = self.messages.get_mut(row).and_then(Option::as_mut)
            {
                message.is_open = true;
            }
            remeasure.push(row..row + 1);
            self.sync_row(row, cx);
        }
        for rows in remeasure {
            self.list.remeasure_items(rows);
        }
    }

    pub(super) fn open_thought(&self, index: usize, text: &str, cx: &Context<Self>) -> Div {
        v_flex()
            .debug_selector(move || format!("thread-thought-body-{index}"))
            .w_full()
            .min_w_0()
            .pb(px(8.))
            .child(self.thought_content(index, text, cx))
    }

    pub(super) fn render_thought_body(
        &self,
        index: usize,
        text: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        on_rail(self.open_thought(index, text, cx), ui::separator_color(cx))
            .mt(px(8.))
            .into_any_element()
    }
}
