// compile-flags: --force-warn update_inside_own_update
// Tests for the `update_inside_own_update` lint: an entity updated or read
// inside its own `update` closure panics in GPUI.

#![allow(unused)]

extern crate gpui;

use gpui::*;

struct Counter {
    value: i32,
    panel: Entity<Counter>,
}

struct Holder {
    counter: Entity<Counter>,
}

// ==================== SHOULD FIRE ====================

fn fire_update_in_update(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        entity.update(cx, |nested, _cx| {
            nested.value += 1;
        });
    });
}

fn fire_read_in_update(entity: &Entity<Counter>, cx: &App) {
    entity.update(&mut App, |this, _cx| {
        let _value = entity.read(cx).value;
    });
}

fn fire_read_with_in_update(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, inner_cx| {
        entity.read_with(&App, |nested, _app| {
            let _value = nested.value;
        });
    });
}

fn fire_weak_update_in_update(weak: &WeakEntity<Counter>, cx: &mut App) {
    weak.update(cx, |this, cx| {
        weak.update(cx, |nested, _cx| {
            nested.value += 1;
        });
    });
}

fn fire_update_in_in_update(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        entity.update_in(cx, |nested, _window, _cx| {
            nested.value += 1;
        });
    });
}

fn fire_weak_read_with_in_update(weak: &WeakEntity<Counter>, cx: &mut App) {
    weak.update(cx, |this, cx| {
        weak.read_with(cx, |nested, _app| {
            let _value = nested.value;
        });
    });
}

fn fire_field_in_update(holder: &Holder, cx: &mut App) {
    holder.counter.update(cx, |this, cx| {
        holder.counter.update(cx, |nested, _cx| {
            nested.value += 1;
        });
    });
}

fn fire_self_field(self_: &Counter, cx: &mut App) {
    self_.panel.update(cx, |this, cx| {
        self_.panel.update(cx, |nested, _cx| {
            nested.value += 1;
        });
    });
}

fn fire_in_map(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        let _values: Vec<()> = [1, 2].iter().map(|_item| {
            entity.update(cx, |nested, _cx| {
                nested.value += 1;
            });
        }).collect();
    });
}

fn fire_in_for_each(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        [1, 2].iter().for_each(|_item| {
            entity.read_with(cx, |nested, _app| {
                let _value = nested.value;
            });
        });
    });
}

fn fire_in_in_map(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        let _values: Vec<()> = [1].iter().map(|_item| {
            entity.update_in(cx, |nested, _window, _cx| {
                nested.value += 1;
            });
        }).collect();
    });
}

fn fire_inside_other_update(entity: &Entity<Counter>, other: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        other.update(cx, |nested_other, cx| {
            entity.update(cx, |nested, _cx| {
                nested.value += 1;
            });
        });
    });
}

fn fire_inside_other_read_with(entity: &Entity<Counter>, other: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        other.read_with(&App, |nested_other, _app| {
            let _value = entity.read(&App).value;
        });
    });
}

fn fire_nested_other_outer(entity: &Entity<Counter>, other: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        other.update(cx, |nested_other, cx| {
            other.update(cx, |nested, _cx| {
                nested.value += 1;
            });
        });
    });
}

// ================== SHOULD NOT FIRE ==================

fn ok_other_entity(entity: &Entity<Counter>, other: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        other.update(cx, |nested, _cx| {
            nested.value += 1;
        });
        let _value = other.read_with(cx, |nested, _app| nested.value);
    });
}

fn ok_same_name_other_variable(entity: &Entity<Counter>, cx: &mut App) {
    let entity = entity.clone();
    entity.update(cx, |this, cx| {
        this.value += 1;
    });
}

fn ok_this_and_cx(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        this.value += 1;
        cx.notify();
    });
}

fn ok_spawn(entity: Entity<Counter>, cx: &mut Context<Counter>) {
    let deferred = entity.clone();
    entity.update(cx, |this, cx| {
        cx.spawn(move |_weak, _async_cx| async move {
            let _value = deferred.read_with(&App, |nested, _app| nested.value);
        });
    });
}

fn ok_defer(entity: Entity<Counter>, cx: &mut Context<Counter>) {
    let deferred = entity.clone();
    entity.update(cx, |this, cx| {
        cx.defer(move |_| {
            deferred.update(&mut App, |nested, _cx| {
                nested.value += 1;
            });
        });
    });
}

fn ok_on_next_frame(entity: &Entity<Counter>, cx: &mut Context<Counter>, window: &mut Window) {
    let deferred = entity.clone();
    entity.update(cx, |this, cx| {
        cx.on_next_frame(window, move |nested, _window, _cx| {
            deferred.update(&mut App, |nested, _cx| {
                nested.value += 1;
            });
        });
    });
}

fn ok_listener(entity: Entity<Counter>, cx: &mut Context<Counter>) {
    let deferred = entity.clone();
    entity.update(cx, |this, cx| {
        let _listener = cx.listener(move |nested, _event: &u8, _window, _cx| {
            deferred.update(&mut App, |nested, _cx| {
                nested.value += 1;
            });
        });
    });
}

fn ok_async_block(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        let _future = async move {
            entity.update(&mut App, |nested, _cx| {
                nested.value += 1;
            });
            std::future::pending::<()>().await;
        };
    });
}

fn ok_reassigned(holder: &Holder, other: Entity<Counter>, cx: &mut App) {
    holder.counter.update(cx, |this, cx| {
        let mut entity = holder.counter.clone();
        entity = other.clone();
        entity.update(cx, |nested, _cx| {
            nested.value += 1;
        });
    });
}

fn ok_op_assign(entity: &Entity<Counter>, other: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        let _value = other.read_with(cx, |nested, _app| nested.value);
        let _unused = other.clone();
    });
}

fn ok_spawn_in(entity: Entity<Counter>, cx: &mut Context<Counter>, window: &Window) {
    let deferred = entity.clone();
    entity.update(cx, |this, cx| {
        cx.spawn_in(window, move |_weak, _async_cx| async move {
            let _value = deferred.read_with(&App, |nested, _app| nested.value);
        });
    });
}

fn ok_defer_in(entity: Entity<Counter>, cx: &mut Context<Counter>, window: &Window) {
    let deferred = entity.clone();
    entity.update(cx, |this, cx| {
        cx.defer_in(window, move |nested, _window, _cx| {
            deferred.update(&mut App, |nested, _cx| {
                nested.value += 1;
            });
        });
    });
}

fn ok_window_defer(entity: Entity<Counter>, cx: &mut Context<Counter>, window: &Window) {
    let deferred = entity.clone();
    entity.update(cx, |this, cx| {
        window.defer(move |_window, _cx| {
            deferred.update(&mut App, |nested, _cx| {
                nested.value += 1;
            });
        });
    });
}

fn ok_subscribe(entity: Entity<Counter>, cx: &mut Context<Counter>) {
    let deferred = entity.clone();
    entity.update(cx, |this, cx| {
        let _subscription = cx.subscribe(move |nested| {
            deferred.update(&mut App, |nested, _cx| {
                nested.value += 1;
            });
        });
    });
}

fn ok_in_plain_closure(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        let run_now = |entity: &Entity<Counter>, cx: &mut Context<Counter>| {
            entity.update(cx, |nested, _cx| {
                nested.value += 1;
            });
        };
        run_now(entity, cx);
    });
}

fn ok_through_function(entity: &Entity<Counter>, cx: &mut App) {
    fn helper(entity: &Entity<Counter>, cx: &mut App) {
        entity.update(cx, |nested, _cx| {
            nested.value += 1;
        });
    }
    entity.update(cx, |this, cx| helper(entity, &mut App));
}

fn ok_read_entity_itself(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, _cx| {
        let _value = this.value;
    });
}

fn ok_sequential(entity: &Entity<Counter>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        this.value += 1;
    });
    entity.update(cx, |this, cx| {
        this.value += 1;
    });
}

struct Counted(&'static str);

fn ok_non_entity() {
    let counted = Counted("x");
    let _value = counted.0;
}

fn main() {}
