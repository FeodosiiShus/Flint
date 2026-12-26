// Tests for the `entity_update_while_updating` lint.

#![allow(unused)]

extern crate gpui;

use gpui::*;

struct Counter {
    value: i32,
    other: Entity<Counter>,
}

// ==================== SHOULD FIRE ====================

impl Counter {
    fn reads_itself(&mut self, cx: &mut Context<Self>) {
        cx.entity().read(cx).value;
    }

    fn updates_itself_through_a_variable(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity();
        this.update(cx, |this, _| this.value += 1);
    }
}

fn reads_in_update(counter: &Entity<Counter>, cx: &mut App) {
    counter.update(cx, |this, cx| {
        this.value = counter.read(cx).value;
    });
}

struct Panel {
    counter: Entity<Counter>,
}

impl Panel {
    fn updates_a_field_twice(&self, cx: &mut App) {
        self.counter.update(cx, |_, cx| {
            self.counter.update(cx, |this, _| this.value += 1);
        });
    }
}

// ================== SHOULD NOT FIRE ==================

impl Counter {
    fn reads_another(&mut self, cx: &mut Context<Self>) {
        self.value = self.other.read(cx).value;
    }

    fn updates_itself_later(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity();
        cx.defer(move |cx| {
            this.update(cx, |this, _| this.value += 1);
        });
    }
}

fn updates_another(first: &Entity<Counter>, second: &Entity<Counter>, cx: &mut App) {
    first.update(cx, |_, cx| {
        second.update(cx, |this, _| this.value += 1);
    });
}

fn updates_one_after_the_other(counter: &Entity<Counter>, cx: &mut App) {
    counter.update(cx, |this, _| this.value += 1);
    counter.update(cx, |this, _| this.value += 1);
}

fn updates_later(counter: Entity<Counter>, cx: &mut App) {
    counter.clone().update(cx, |_, cx| {
        cx.defer(move |cx| counter.update(cx, |this, _| this.value += 1));
    });
}

fn main() {}
