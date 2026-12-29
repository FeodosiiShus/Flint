use fuzzy_nucleo::PathMatch;
use gpui::{Context, Entity, Subscription};
use language::Buffer;
use picker::Picker;
use project::Symbol;
use search::text_finder::SearchMatch;

use crate::delegate::{FileRow, SearchEverywhereDelegate};

#[derive(Default)]
pub(crate) struct Results {
    pub(crate) files: Vec<PathMatch>,
    pub(crate) file_rows: Vec<FileRow>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) classes: Vec<fuzzy::StringMatch>,
    pub(crate) other_symbols: Vec<fuzzy::StringMatch>,
    pub(crate) actions: Vec<fuzzy_nucleo::StringMatch>,
    pub(crate) text: Vec<SearchMatch>,
    text_observers: TextBufferObservers,
}

impl Results {
    pub(crate) fn sync_text_buffer_observers(
        &mut self,
        cx: &mut Context<Picker<SearchEverywhereDelegate>>,
    ) {
        let mut buffers: Vec<Entity<Buffer>> = Vec::new();
        for search_match in &self.text {
            if !buffers.contains(&search_match.buffer) {
                buffers.push(search_match.buffer.clone());
            }
        }
        if buffers == self.text_observers.buffers {
            return;
        }
        let subscriptions = buffers
            .iter()
            .map(|buffer| cx.observe(buffer, |_, _, cx| cx.notify()))
            .collect::<Vec<Subscription>>();
        self.text_observers.buffers = buffers;
        self.text_observers.subscriptions = subscriptions;
    }
}

#[derive(Default)]
struct TextBufferObservers {
    buffers: Vec<Entity<Buffer>>,
    subscriptions: Vec<Subscription>,
}
