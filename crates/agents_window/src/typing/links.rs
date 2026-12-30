//! The links of a prompt field: web and mail addresses and the files of the session's folder in
//! the colour links have in a sent message, Cmd+click to follow one, and an address pasted over
//! words. Only colours are painted: the text stays as it was typed.

mod find;

use std::{collections::HashSet, ops::Range, path::PathBuf, time::Duration};

use editor::{Addon, Editor, EditorEvent, HighlightKey, MultiBufferOffset};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EntityInputHandler as _, HighlightStyle,
    MouseButton, MouseDownEvent, Subscription, Task, Window,
};
use util::ResultExt as _;
use workspace::AppState;

use crate::thread_view::links::{self, LinkMenu, LinkTarget};
use find::{Candidate, Link};

/// The fields' key for the colour of links, past those of the keywords and below those of code.
const KEY: HighlightKey = HighlightKey::ConsoleAnsiHighlight(1 << 19);
/// Files are looked for once typing pauses this long.
const SEARCH_DELAY: Duration = Duration::from_millis(200);

struct FieldLinks {
    /// The folder whose files are links.
    root: Option<PathBuf>,
    /// The words that were found to name a file there.
    files: HashSet<String>,
    shown: Vec<Link>,
    search: Task<()>,
    menu: Option<LinkMenu>,
    _subscription: Subscription,
}

struct LinksAddon(Entity<FieldLinks>);

impl Addon for LinksAddon {
    fn to_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn links_of(editor: &Entity<Editor>, cx: &App) -> Option<Entity<FieldLinks>> {
    Some(editor.read(cx).addon::<LinksAddon>()?.0.clone())
}

/// Makes `editor` a field that shows links, those to files within `root` too.
pub(super) fn attach(
    editor: &Entity<Editor>,
    root: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(links) = links_of(editor, cx) {
        if links.read(cx).root != root {
            let editor = editor.clone();
            links.update(cx, |links, cx| {
                links.root = root;
                links.files.clear();
                links.look(&editor, cx);
            });
        }
        return;
    }
    let links = cx.new(|cx| FieldLinks {
        root,
        files: HashSet::new(),
        shown: Vec::new(),
        search: Task::ready(()),
        menu: None,
        _subscription: cx.subscribe(editor, |this: &mut FieldLinks, editor, event, cx| {
            if matches!(event, EditorEvent::BufferEdited) {
                this.look(&editor, cx);
            }
        }),
    });
    editor.update(cx, |editor, _| {
        editor.register_addon(LinksAddon(links.clone()))
    });
    links.update(cx, |links, cx| links.look(editor, cx));
    window.refresh();
}

impl FieldLinks {
    /// Colours what is known to be a link, and has the other words looked up after a pause.
    fn look(&mut self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let text = editor.read(cx).text(cx);
        let (mut shown, candidates) = find::links(&text);
        let mut unknown = Vec::new();
        for candidate in candidates {
            if self.files.contains(&candidate.written) {
                shown.push(candidate.into_link());
            } else {
                unknown.push(candidate);
            }
        }
        shown.sort_by_key(|link| link.range.start);
        self.paint(editor, shown, cx);
        self.search = match self.root.clone() {
            Some(root) if !unknown.is_empty() => Self::search(editor, root, unknown, cx),
            Some(_) | None => Task::ready(()),
        };
    }

    fn search(
        editor: &Entity<Editor>,
        root: PathBuf,
        candidates: Vec<Candidate>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let Some(fs) = AppState::try_global(cx).map(|state| state.fs.clone()) else {
            return Task::ready(());
        };
        let editor = editor.downgrade();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let found = cx
                .background_spawn(async move {
                    let mut found = Vec::new();
                    for candidate in candidates {
                        let Some(path) = candidate.path_within(&root) else {
                            continue;
                        };
                        // What cannot be read is no link, like what is not there.
                        if let Ok(Some(metadata)) = fs.metadata(&path).await
                            && (candidate.is_mention || !metadata.is_dir)
                        {
                            found.push(candidate.written);
                        }
                    }
                    found
                })
                .await;
            if found.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                this.files.extend(found);
                if let Some(editor) = editor.upgrade() {
                    this.look(&editor, cx);
                }
            })
            .log_err();
        })
    }

    fn paint(&mut self, editor: &Entity<Editor>, shown: Vec<Link>, cx: &mut Context<Self>) {
        if shown.is_empty() && self.shown.is_empty() {
            return;
        }
        let style = HighlightStyle {
            color: Some(ui::link_color(cx)),
            ..HighlightStyle::default()
        };
        editor.update(cx, |editor, cx| {
            let snapshot = editor.buffer().read(cx).snapshot(cx);
            let ranges = shown
                .iter()
                .map(|link| {
                    snapshot.anchor_after(MultiBufferOffset(link.range.start))
                        ..snapshot.anchor_before(MultiBufferOffset(link.range.end))
                })
                .collect();
            editor.highlight_text(KEY, ranges, style, cx);
            cx.notify();
        });
        self.shown = shown;
    }

    fn follow(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        match links::link_target(target, &root) {
            Some(LinkTarget::Web(url)) if links::is_web_page(&url) => {
                self.menu = Some(LinkMenu::new(
                    url,
                    None,
                    |links| links.menu = None,
                    window,
                    cx,
                ));
                cx.notify();
            }
            Some(_) | None => links::open(target, &root, window, cx),
        }
    }
}

/// The byte offset of the `utf16` offset in `text`.
fn byte_offset(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (offset, character) in text.char_indices() {
        if units >= utf16 {
            return offset;
        }
        units += character.len_utf16();
    }
    text.len()
}

/// Follows the link under a Cmd+click, which then neither moves the cursor nor selects.
pub(super) fn click(
    editor: &Entity<Editor>,
    event: &MouseDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let modifiers = event.modifiers;
    if event.button != MouseButton::Left
        || !modifiers.secondary()
        || modifiers.shift
        || modifiers.alt
    {
        return;
    }
    let Some(links) = links_of(editor, cx) else {
        return;
    };
    let index = editor.update(cx, |editor, cx| {
        let utf16 = editor.character_index_for_point(event.position, window, cx)?;
        Some(byte_offset(&editor.text(cx), utf16))
    });
    let Some(target) = index.and_then(|index| {
        let shown = &links.read(cx).shown;
        let link = shown.iter().find(|link| link.range.contains(&index))?;
        Some(link.target.clone())
    }) else {
        return;
    };
    cx.stop_propagation();
    links.update(cx, |links, cx| links.follow(&target, window, cx));
}

/// The open menu of a clicked link.
pub(super) fn menu(editor: &Entity<Editor>, cx: &App) -> Option<AnyElement> {
    Some(links_of(editor, cx)?.read(cx).menu.as_ref()?.render())
}

/// Makes the selected words a link to the pasted address; false when that is not what the
/// selection and the clipboard hold.
pub(super) fn paste(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) -> bool {
    let Some(address) = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .and_then(|text| find::whole_address(&text))
    else {
        return false;
    };
    editor.update(cx, |editor, cx| {
        let snapshot = editor.display_snapshot(cx);
        if editor.selections.count() != 1 {
            return false;
        }
        let selection = editor.selections.newest::<MultiBufferOffset>(&snapshot);
        let range: Range<usize> = selection.start.0..selection.end.0;
        let text = editor.text(cx);
        let Some(words) = text.get(range).filter(|words| find::can_name_a_link(words)) else {
            return false;
        };
        editor.insert(&format!("[{words}]({address})"), window, cx);
        true
    })
}

/// The links of `editor` that have the colour.
#[cfg(test)]
pub(crate) fn colored(editor: &Entity<Editor>, cx: &App) -> Vec<String> {
    let text = editor.read(cx).text(cx);
    let buffer = editor.read(cx).buffer().read(cx).snapshot(cx);
    editor
        .read(cx)
        .text_highlights(KEY, cx)
        .filter(|(style, _)| style.color == Some(ui::link_color(cx)))
        .into_iter()
        .flat_map(|(_, ranges)| ranges)
        .filter_map(|range| {
            let start: MultiBufferOffset = editor::ToOffset::to_offset(&range.start, &buffer);
            let end: MultiBufferOffset = editor::ToOffset::to_offset(&range.end, &buffer);
            text.get(start.0..end.0).map(str::to_string)
        })
        .collect()
}
