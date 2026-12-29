use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{AnyElement, App, Context, FocusHandle, Styled, Window};
use menu::{Cancel, Confirm, SelectChild, SelectNext, SelectParent, SelectPrevious};
use theme::ActiveTheme as _;
use ui::GLASS_RADIUS_SMALL;

use super::super::suggestions::stepped_selection;
use super::*;

type PanelAction = Rc<dyn Fn(&mut ComposerArea, &mut Window, &mut Context<ComposerArea>)>;

struct PanelEntry {
    action: PanelAction,
    active: Rc<Cell<bool>>,
    scroll_index: Option<usize>,
}

pub(super) struct PanelState {
    focus: FocusHandle,
    focus_pending: bool,
    selected: Option<usize>,
    entries: RefCell<Vec<PanelEntry>>,
    cursor: Cell<usize>,
    scroll_base: Cell<usize>,
}

impl PanelState {
    pub(super) fn new(cx: &mut Context<ComposerArea>) -> Self {
        Self {
            focus: cx.focus_handle(),
            focus_pending: false,
            selected: None,
            entries: RefCell::new(Vec::new()),
            cursor: Cell::new(0),
            scroll_base: Cell::new(0),
        }
    }
}

impl ComposerArea {
    pub(super) fn is_harness_panel_loading(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        match self.harness_panel {
            Some(HarnessPanel::Kiro(KiroTab::Knowledge)) => {
                thread.kiro().is_some_and(|kiro| kiro.knowledge.is_none())
            }
            Some(HarnessPanel::Kiro(_)) | None => false,
            Some(HarnessPanel::Omp(tab)) => {
                (thread.omp.loading && thread.omp.config.is_none())
                    || (tab == OmpTab::Tree && thread.omp.extension.tree_loading)
            }
        }
    }

    pub(super) fn panel_render_start(&self) {
        self.panel.entries.borrow_mut().clear();
        self.panel.cursor.set(0);
        self.panel.scroll_base.set(0);
    }

    pub(super) fn panel_render_end(&mut self) {
        let count = self.panel.entries.borrow().len();
        if self
            .panel
            .selected
            .is_some_and(|selected| selected >= count)
        {
            self.panel.selected = None;
        }
    }

    pub(crate) fn panel_scroll_base(&self, base: usize) {
        self.panel.scroll_base.set(base);
    }

    pub(super) fn panel_focus_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panel.focus_pending || (self.kiro_tab.is_none() && self.omp_tab.is_none()) {
            return;
        }
        self.panel.focus_pending = false;
        if self.model_hub.is_some()
            || self.effort_menu.is_deployed()
            || self.model_menu.is_deployed()
            || self.history_menu.is_deployed()
            || !self.composer.focus_handle(cx).is_focused(window)
        {
            return;
        }
        window.focus(&self.panel.focus, cx);
    }

    pub(crate) fn panel_opening(&mut self) {
        if self.kiro_tab.is_none() && self.omp_tab.is_none() {
            self.panel.focus_pending = true;
        }
        self.panel.selected = None;
    }

    pub(crate) fn panel_action(
        &self,
        action: impl Fn(&mut ComposerArea, &mut Window, &mut Context<ComposerArea>) + 'static,
    ) -> bool {
        self.panel_push(None, Rc::new(Cell::new(true)), action)
    }

    pub(crate) fn panel_action_at(
        &self,
        row: usize,
        action: impl Fn(&mut ComposerArea, &mut Window, &mut Context<ComposerArea>) + 'static,
    ) -> bool {
        let scroll_index = Some(row + self.panel.scroll_base.get());
        self.panel_push(scroll_index, Rc::new(Cell::new(true)), action)
    }

    pub(crate) fn panel_action_shared_at(
        &self,
        row: usize,
        active: Rc<Cell<bool>>,
        action: impl Fn(&mut ComposerArea, &mut Window, &mut Context<ComposerArea>) + 'static,
    ) -> bool {
        let scroll_index = Some(row + self.panel.scroll_base.get());
        self.panel_push(scroll_index, active, action)
    }

    fn panel_push(
        &self,
        scroll_index: Option<usize>,
        active: Rc<Cell<bool>>,
        action: impl Fn(&mut ComposerArea, &mut Window, &mut Context<ComposerArea>) + 'static,
    ) -> bool {
        let index = self.panel.cursor.get();
        self.panel.cursor.set(index + 1);
        let action: PanelAction = Rc::new(action);
        self.panel.entries.borrow_mut().push(PanelEntry {
            action,
            active,
            scroll_index,
        });
        self.panel.selected == Some(index)
    }

    pub(crate) fn panel_selected_row<E: Styled>(&self, row: E, cx: &App) -> E {
        let colors = cx.theme().colors();
        row.bg(colors.text_accent.opacity(0.14))
            .shadow(vec![ui::keyboard_focus_ring(colors.border_focused)])
    }

    /// Marks which control of a row Enter would use, where a row has several.
    pub(crate) fn panel_control(
        &self,
        control: impl IntoElement,
        selected: bool,
        cx: &App,
    ) -> AnyElement {
        if !selected {
            return control.into_any_element();
        }
        let ring = ui::keyboard_focus_ring(cx.theme().colors().border_focused);
        div()
            .debug_selector(|| "panel-selected-control".into())
            .min_w_0()
            .rounded(GLASS_RADIUS_SMALL)
            .shadow(vec![ring])
            .child(control)
            .into_any_element()
    }

    pub(crate) fn panel_keys(&self, panel: impl IntoElement, cx: &Context<Self>) -> AnyElement {
        v_flex()
            .w_full()
            .min_h_0()
            .track_focus(&self.panel.focus)
            .key_context("menu")
            .on_action(cx.listener(Self::panel_cancel))
            .on_action(cx.listener(Self::panel_confirm))
            .on_action(cx.listener(Self::panel_select_next))
            .on_action(cx.listener(Self::panel_select_previous))
            .on_action(cx.listener(Self::panel_select_child))
            .on_action(cx.listener(Self::panel_select_parent))
            .child(panel)
            .into_any_element()
    }

    pub(crate) fn close_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.kiro_tab = None;
        self.omp_tab = None;
        self.panel.focus_pending = false;
        self.panel.selected = None;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    fn panel_cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.close_panel(window, cx);
    }

    fn panel_confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.panel.entries.borrow();
        let Some(selected) = self.panel.selected else {
            return;
        };
        let Some(entry) = entries.get(selected) else {
            return;
        };
        if !entry.active.get() {
            return;
        }
        let action = entry.action.clone();
        let active = entry.active.clone();
        drop(entries);
        action(self, window, cx);
        if !active.get() {
            self.panel.selected = None;
        }
    }

    fn panel_step(&mut self, step: isize, cx: &mut Context<Self>) {
        let entries = self.panel.entries.borrow();
        let count = entries.len();
        if count == 0 {
            drop(entries);
            self.panel_scroll(step, cx);
            return;
        }
        let next = match self.panel.selected {
            Some(current) => {
                let current = current.min(count - 1);
                (1..=count)
                    .map(|offset| stepped_selection(current, step * offset as isize, count))
                    .find(|index| entries[*index].active.get())
            }
            None => (0..count)
                .map(|offset| if step > 0 { offset } else { count - 1 - offset })
                .find(|index| entries[*index].active.get()),
        };
        let scroll = next.and_then(|index| entries[index].scroll_index);
        drop(entries);
        if let Some(index) = next {
            self.panel.selected = Some(index);
            if let Some(row) = scroll {
                self.harness_panel_scroll.scroll_to_item(row);
            }
            cx.notify();
        } else {
            self.panel_scroll(step, cx);
        }
    }

    fn panel_scroll(&mut self, step: isize, cx: &mut Context<Self>) {
        let max = self.harness_panel_scroll.max_offset().y;
        if max <= px(0.) {
            return;
        }
        let mut offset = self.harness_panel_scroll.offset();
        offset.y = (offset.y - px(40.) * step as f32).max(-max).min(px(0.));
        self.harness_panel_scroll.set_offset(offset);
        cx.notify();
    }

    fn panel_select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.panel_step(1, cx);
    }

    fn panel_select_previous(
        &mut self,
        _: &SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.panel_step(-1, cx);
    }

    fn panel_select_child(&mut self, _: &SelectChild, _: &mut Window, cx: &mut Context<Self>) {
        self.panel_step_tab(1, cx);
    }

    fn panel_select_parent(&mut self, _: &SelectParent, _: &mut Window, cx: &mut Context<Self>) {
        self.panel_step_tab(-1, cx);
    }

    fn panel_step_tab(&mut self, step: isize, cx: &mut Context<Self>) {
        if let Some(tab) = self.kiro_tab {
            let all = KiroTab::ALL;
            let current = all.iter().position(|each| *each == tab).unwrap_or(0);
            let index = stepped_selection(current, step, all.len());
            self.open_kiro_tab(all[index], cx);
        } else if let Some(tab) = self.omp_tab {
            let next = match (tab, step) {
                (OmpTab::Roles, -1) => OmpTab::Extensions,
                (OmpTab::Roles, _) => OmpTab::Agents,
                (OmpTab::Agents, -1) => OmpTab::Roles,
                (OmpTab::Agents, _) => OmpTab::Tree,
                (OmpTab::Tree, -1) => OmpTab::Agents,
                (OmpTab::Tree, _) => OmpTab::Extensions,
                (OmpTab::Extensions, -1) => OmpTab::Tree,
                (OmpTab::Extensions, _) => OmpTab::Roles,
            };
            self.open_omp_tab(next, cx);
        }
    }
}
