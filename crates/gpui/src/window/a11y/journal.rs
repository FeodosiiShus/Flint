//! What a frame added to the accessibility tree, in order.
//!
//! A cached view isn't prepainted again, so its nodes have to come from the frame before, like its
//! hitboxes do. [`PrepaintStateIndex`] remembers which entries belong to the view, and
//! [`A11y::replay`] adds them once more.

use super::{A11y, A11yNodeBuilder};
use crate::{
    Bounds, ElementId, FocusHandle, FocusId, GlobalElementId, Pixels, SharedString, Window,
    window::PrepaintStateIndex,
};
use accesskit::{Node, NodeId, Role};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

#[derive(Clone)]
pub(crate) enum JournalEntry {
    Open {
        id: NodeId,
        /// Decides what becomes of the text in the node.
        role: Role,
        bounds: Bounds<Pixels>,
    },
    /// Holds the finished node, with its name and children.
    Close {
        node: Node,
    },
    Leaf {
        id: NodeId,
        node: Node,
    },
    Text {
        id: NodeId,
        text: SharedString,
        bounds: accesskit::Rect,
    },
    Focusable {
        id: NodeId,
        focus_id: FocusId,
    },
    Focused {
        id: NodeId,
    },
    ActiveDescendant {
        id: NodeId,
    },
}

impl A11y {
    /// Adds what the frame before added in `range` of its journal.
    pub(crate) fn replay(&mut self, range: Range<usize>) {
        let previous = std::mem::take(&mut self.nodes.previous_journal);
        for entry in previous.get(range).unwrap_or_default() {
            match entry.clone() {
                JournalEntry::Open { id, role, bounds } => {
                    // The paint that would register these again doesn't run either.
                    if let Some(listeners) = self.previous_action_listeners.remove(&id) {
                        self.action_listeners.insert(id, listeners);
                    }
                    self.open_node(id, Node::new(role), bounds);
                    #[cfg(debug_assertions)]
                    self.nodes.keep_node_info(id);
                }
                JournalEntry::Close { node } => {
                    if let Some(open) = self.nodes.current_node_mut() {
                        *open = node;
                    }
                    self.nodes.pop();
                }
                JournalEntry::Leaf { id, node } => {
                    self.nodes.push_leaf(id, node);
                }
                JournalEntry::Text { id, text, bounds } => self.nodes.push_text(id, text, bounds),
                JournalEntry::Focusable { id, focus_id } => self.set_focusable(id, focus_id),
                JournalEntry::Focused { id } => self.set_focus(id),
                JournalEntry::ActiveDescendant { id } => self.nodes.set_active_descendant(id),
            }
        }
        self.nodes.previous_journal = previous;
    }

    /// Adds the node of an element whose children follow. Returns whether it was added.
    pub(crate) fn open_node(&mut self, id: NodeId, node: Node, bounds: Bounds<Pixels>) -> bool {
        let role = node.role();
        self.node_bounds.insert(id, bounds);
        if !self.nodes.push(id, node) {
            return false;
        }
        self.nodes
            .journal
            .push(JournalEntry::Open { id, role, bounds });
        true
    }
}

impl A11yNodeBuilder {
    fn has_focus(&self) -> bool {
        self.focus.is_some()
    }

    /// Adds text that has no node of its own. It becomes a part of the name of the control around
    /// it, or a node that a screen reader reads out.
    fn push_text(&mut self, id: NodeId, text: SharedString, bounds: accesskit::Rect) {
        self.journal.push(JournalEntry::Text {
            id,
            text: text.clone(),
            bounds,
        });
        let Some(parent) = self.nodes_stack.last() else {
            return;
        };
        if parent.role() == Role::Label {
            return;
        }
        if is_named_by_its_text(parent.role()) {
            if let Some(name) = self.names_stack.last_mut() {
                if !name.is_empty() {
                    name.push(' ');
                }
                name.push_str(text.trim());
            }
            return;
        }
        let mut node = Node::new(Role::Label);
        node.set_value(text.to_string());
        node.set_bounds(bounds);
        self.add_leaf(id, node);
    }

    /// Names the control that was just finished, unless it has a name: by the text in it, or else
    /// by its description.
    pub(super) fn name_by_content(node: &mut Node, text: String) {
        if !is_named_by_its_text(node.role())
            || node.label().is_some_and(|label| !label.trim().is_empty())
        {
            return;
        }
        if !text.is_empty() {
            node.set_label(text);
        } else if let Some(description) = node.description().map(str::to_string) {
            node.set_label(description);
        }
    }
}

/// The roles that take their name from their content in ARIA.
fn is_named_by_its_text(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::DefaultButton
            | Role::CheckBox
            | Role::Switch
            | Role::RadioButton
            | Role::Link
            | Role::Tab
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::MenuListOption
            | Role::ListBoxOption
            | Role::ListItem
            | Role::TreeItem
            | Role::DisclosureTriangle
            | Role::Heading
            | Role::Tooltip
    )
}

impl Window {
    /// Tells assistive technology about text that is drawn at `bounds` by an element without a node
    /// of its own. Does nothing while no assistive technology is connected.
    ///
    /// Text elements call this themselves. An element that shapes and paints its text on its own
    /// has to call it while it is prepainted.
    pub fn add_accessible_text(&mut self, text: &str, bounds: Bounds<Pixels>) {
        if !self.a11y.is_active() || text.trim().is_empty() {
            return;
        }
        let mut hasher = DefaultHasher::default();
        "text".hash(&mut hasher);
        <[ElementId]>::hash(&self.element_id_stack, &mut hasher);
        let place = hasher.finish();
        let number = self.a11y.nodes.texts_in_place.entry(place).or_default();
        number.hash(&mut hasher);
        *number += 1;
        let id = NodeId(hasher.finish());
        let bounds = scaled_rect(bounds, self.scale_factor);
        self.a11y
            .nodes
            .push_text(id, SharedString::from(text.to_string()), bounds);
    }

    /// Adds a node for an element that isn't a [`div`](crate::div) and draws its content on its
    /// own, such as a text editor. The nodes that `children` adds become its children. Has to be
    /// called while the element is prepainted.
    pub fn with_accessible_node(
        &mut self,
        id: impl Into<ElementId>,
        node: Node,
        bounds: Bounds<Pixels>,
        focus_handle: Option<&FocusHandle>,
        children: impl FnOnce(&mut Self),
    ) {
        // An element around this one may be the text field already.
        let is_part_of_text_field = self.a11y.nodes.current_node_mut().is_some_and(|parent| {
            matches!(
                parent.role(),
                Role::TextInput | Role::MultilineTextInput | Role::SearchInput
            )
        });
        if !self.a11y.is_active() || is_part_of_text_field {
            return;
        }
        self.with_id(id, |window| {
            let mut node = node;
            node.set_bounds(scaled_rect(bounds, window.scale_factor));
            let node_id = GlobalElementId(window.element_id_stack.iter().cloned().collect())
                .accesskit_node_id();
            if !window.a11y.open_node(node_id, node, bounds) {
                return;
            }
            if let Some(focus_handle) = focus_handle {
                window.a11y.set_focusable(node_id, focus_handle.id);
                if focus_handle.is_focused(window) && !window.a11y.nodes.has_focus() {
                    window.a11y.set_focus(node_id);
                }
            }
            children(window);
            window.a11y.nodes.pop();
        });
    }

    /// Draws the window as with a screen reader and returns what that can read.
    #[cfg(any(test, feature = "test-support"))]
    pub fn read_accessibility_tree(&mut self, cx: &mut crate::App) -> Vec<Node> {
        self.a11y
            .active_flag
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.refresh();
        self.draw(cx).clear(cx);
        self.a11y
            .debug
            .last_tree_update()
            .map(|update| update.nodes.iter().map(|(_, node)| node.clone()).collect())
            .unwrap_or_default()
    }

    pub(crate) fn replay_accessibility(&mut self, range: Range<PrepaintStateIndex>) {
        if self.a11y.is_active() {
            self.a11y
                .replay(range.start.a11y_index..range.end.a11y_index);
        }
    }
}

pub(crate) fn scaled_rect(bounds: Bounds<Pixels>, scale: f32) -> accesskit::Rect {
    let scaled = |length: Pixels| f64::from(f32::from(length) * scale);
    accesskit::Rect {
        x0: scaled(bounds.left()),
        y0: scaled(bounds.top()),
        x1: scaled(bounds.right()),
        y1: scaled(bounds.bottom()),
    }
}

#[cfg(test)]
mod tests {
    use super::{A11y, JournalEntry};
    use crate::{
        self as gpui, AnyView, AppContext as _, Bounds, Context, Entity, IntoElement,
        ParentElement as _, Render, SharedString, StyleRefinement, Styled as _, TestAppContext,
        Text, Window, div,
    };
    use accesskit::{Node, NodeId, Rect, Role, TreeUpdate};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    fn add_text(a11y: &mut A11y, id: u64, text: &str) {
        a11y.nodes
            .push_text(NodeId(id), SharedString::from(text.to_string()), Rect::ZERO);
    }

    fn node(update: &TreeUpdate, id: u64) -> Option<&Node> {
        update
            .nodes
            .iter()
            .find_map(|(node_id, node)| (*node_id == NodeId(id)).then_some(node))
    }

    /// A panel with some text and a button that shows its name and a number.
    fn draw_panel(a11y: &mut A11y) {
        a11y.open_node(NodeId(1), Node::new(Role::Complementary), Bounds::default());
        add_text(a11y, 2, "Two files changed");
        a11y.open_node(NodeId(3), Node::new(Role::Button), Bounds::default());
        add_text(a11y, 4, "Commit");
        add_text(a11y, 5, "2");
        a11y.nodes.pop();
        a11y.nodes.pop();
    }

    fn assert_shows_panel(update: &TreeUpdate) {
        let panel = node(update, 1).expect("the panel is in the tree");
        assert_eq!(panel.children(), [NodeId(2), NodeId(3)]);
        let text = node(update, 2).expect("the text has a node");
        assert_eq!(text.role(), Role::Label);
        assert_eq!(text.value(), Some("Two files changed"));
        let button = node(update, 3).expect("the button is in the tree");
        assert_eq!(button.label(), Some("Commit 2"), "its text is its name");
        assert_eq!(
            update.nodes.len(),
            4,
            "the name's text has no node of its own"
        );
    }

    fn new_a11y() -> A11y {
        A11y::new(Arc::new(AtomicBool::new(true)), false, None)
    }

    #[test]
    fn text_is_readable_and_names_the_control_around_it() {
        let mut a11y = new_a11y();
        a11y.begin_frame();
        draw_panel(&mut a11y);
        assert_shows_panel(&a11y.end_frame(Default::default()));
    }

    #[test]
    fn a_view_that_is_not_drawn_again_stays_in_the_tree() {
        let mut a11y = new_a11y();
        a11y.begin_frame();
        draw_panel(&mut a11y);
        let entries = 0..a11y.nodes.journal.len();
        a11y.end_frame(Default::default());

        for _ in 0..2 {
            a11y.begin_frame();
            a11y.replay(entries.clone());
            assert_shows_panel(&a11y.end_frame(Default::default()));
        }
    }

    #[test]
    fn a_name_that_was_given_wins_over_the_text() {
        let mut a11y = new_a11y();
        a11y.begin_frame();
        let mut given = Node::new(Role::Button);
        given.set_label("Commit and push");
        a11y.open_node(NodeId(1), given, Bounds::default());
        add_text(&mut a11y, 2, "Push");
        a11y.nodes.pop();
        let mut described = Node::new(Role::Button);
        described.set_description("Collapse All");
        a11y.open_node(NodeId(3), described, Bounds::default());
        a11y.nodes.pop();
        let update = a11y.end_frame(Default::default());
        assert_eq!(
            node(&update, 1).and_then(Node::label),
            Some("Commit and push")
        );
        assert_eq!(
            node(&update, 3).and_then(Node::label),
            Some("Collapse All"),
            "an icon button is named by its tooltip"
        );
        assert!(matches!(
            a11y.nodes.journal.first(),
            Some(JournalEntry::Open { .. })
        ));
    }

    struct Panel;

    impl Render for Panel {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child("In the panel")
                .child(Text::new_inaccessible("Only for the eye".into()))
        }
    }

    struct Root {
        title: &'static str,
        panel: Entity<Panel>,
    }

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.title).child(
                AnyView::from(self.panel.clone()).cached(StyleRefinement::default().size_full()),
            )
        }
    }

    fn shown_texts(window: &Window) -> Vec<String> {
        window
            .a11y
            .debug
            .last_tree_update()
            .into_iter()
            .flat_map(|update| &update.nodes)
            .filter_map(|(_, node)| node.value().map(str::to_string))
            .collect()
    }

    #[gpui::test]
    fn a_cached_panel_stays_readable_when_the_rest_is_drawn_again(cx: &mut TestAppContext) {
        let (root, cx) = cx.add_window_view(|_, cx| Root {
            title: "Before",
            panel: cx.new(|_| Panel),
        });
        cx.update(|window, _| {
            window.a11y.active_flag.store(true, Ordering::SeqCst);
            window.refresh();
        });
        cx.run_until_parked();
        cx.update(|window, _| assert_eq!(shown_texts(window), ["Before", "In the panel"]));

        root.update(cx, |root, cx| {
            root.title = "After";
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, _| assert_eq!(shown_texts(window), ["After", "In the panel"]));
    }

    #[gpui::test]
    fn nothing_is_collected_without_assistive_technology(cx: &mut TestAppContext) {
        let (root, cx) = cx.add_window_view(|_, cx| Root {
            title: "Before",
            panel: cx.new(|_| Panel),
        });
        root.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        cx.update(|window, _| {
            assert_eq!(window.a11y.nodes.journal.capacity(), 0);
            assert_eq!(window.a11y.nodes.texts_in_place.capacity(), 0);
            assert!(shown_texts(window).is_empty());
        });
    }
}
