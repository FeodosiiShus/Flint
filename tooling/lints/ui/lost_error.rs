// compile-flags: --force-warn lost_error
// Tests for the `lost_error` lint.

#![allow(unused)]

extern crate gpui;

use gpui::*;

fn io_result() -> Result<u8, std::io::Error> {
    todo!()
}

fn anyhow_result() -> Result<u8, anyhow::Error> {
    todo!()
}

fn serde_result() -> Result<u8, gpui::serde_json::Error> {
    todo!()
}

#[derive(Debug)]
struct WorkspaceError;

impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "workspace error")
    }
}

impl std::error::Error for WorkspaceError {}

fn workspace_result() -> Result<u8, WorkspaceError> {
    todo!()
}

fn other_result() -> Result<u8, u8> {
    todo!()
}

fn some_option() -> Option<u8> {
    todo!()
}

struct Thing;
struct Counter {
    value: i32,
}

// ==================== SHOULD FIRE ====================

fn fire_io_ok() {
    let _ignored = io_result().ok();
    io_result().ok();
}

fn fire_anyhow_ok() {
    anyhow_result().ok();
}

fn fire_serde_ok() {
    serde_result().ok();
}

fn fire_workspace_ok() {
    workspace_result().ok();
}

fn fire_io_unwrap_or() {
    let _value = io_result().unwrap_or(0);
}

fn fire_io_unwrap_or_else() {
    let _value = io_result().unwrap_or_else(|_error| 0);
}

fn fire_io_unwrap_or_default() -> u8 {
    io_result().unwrap_or_default()
}

fn fire_anyhow_unwrap_or() {
    let _value = anyhow_result().unwrap_or(0);
}

fn fire_serde_unwrap_or() {
    let _value = serde_result().unwrap_or(0);
}

fn fire_workspace_unwrap_or() {
    let _value = workspace_result().unwrap_or(0);
}

fn fire_io_if_let() {
    if let Ok(value) = io_result() {
        let _value = value;
    }
}

fn fire_anyhow_if_let() {
    if let Ok(value) = anyhow_result() {
        let _value = value;
    }
}

fn fire_io_match() {
    match io_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(_) => {}
    }
}

fn fire_anyhow_match() {
    match anyhow_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(_) => {}
    }
}

fn fire_workspace_match_named_underscore() {
    match workspace_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(_error) => {}
    }
}

fn fire_match_named_unused() {
    match io_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(error) => {}
    }
}

fn fire_tail_ok() -> Option<u8> {
    io_result().ok()
}

fn fire_match_guard_ignores_error() {
    let ready = true;
    match io_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(error) if ready => {}
        Err(_) => {}
    }
}

// `.ok()?` propagates the `None`, never the error, so it loses the error
// like any other `.ok()`.
fn fire_ok_question() -> Option<u8> {
    let value = io_result().ok()?;
    Some(value)
}

fn fire_ok_question_in_closure() -> Option<u8> {
    let values = [io_result()];
    values.iter().filter_map(|r| {
        let value = r.as_ref().ok()?;
        Some(*value)
    }).next()
}

fn fire_ok_question_anyhow() -> Option<u8> {
    let value = anyhow_result().ok()?;
    Some(value)
}

// ================== SHOULD NOT FIRE ====================

fn ok_propagate() -> Result<u8, std::io::Error> {
    let value = io_result()?;
    Ok(value)
}

fn ok_match_uses_error() {
    match io_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(error) => {
            let _text = error.to_string();
        }
    }
}

fn ok_match_named_error_is_used() {
    match io_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(error) => {
            let _text = format!("{error}");
        }
    }
}

fn ok_if_let_with_else() {
    if let Ok(value) = io_result() {
        let _value = value;
    } else {
        let _fallback = 0;
    }
}

fn ok_if_let_else_uses_error() {
    if let Ok(value) = io_result() {
        let _value = value;
    } else {
        let _fallback = 0;
    }
}

fn ok_option_unwrap_or() {
    let _value = some_option().unwrap_or(0);
}

fn ok_other_error_ok() {
    other_result().ok();
}

fn ok_other_error_unwrap_or() {
    let _value = other_result().unwrap_or(0);
}

fn ok_other_error_if_let() {
    if let Ok(value) = other_result() {
        let _value = value;
    }
}

fn ok_other_error_match() {
    match other_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(_) => {}
    }
}

struct LogResult<T>(Result<T, std::io::Error>);

impl<T> LogResult<T> {
    fn log_err(self) -> Option<T> {
        match self.0 {
            Ok(value) => Some(value),
            Err(error) => {
                eprintln!("{error}");
                None
            }
        }
    }
}

fn ok_log_err() {
    let _value = LogResult(io_result()).log_err();
}

fn ok_weak_update_ok(weak: &WeakEntity<Counter>, cx: &mut App) {
    weak.update(cx, |counter, _cx| {
        counter.value += 1;
    })
    .ok();
}

fn ok_weak_read_with_ok(weak: &WeakEntity<Counter>, cx: &App) {
    weak.read_with(cx, |counter, _app| counter.value).ok();
}

fn ok_weak_update_in_ok(weak: &WeakEntity<Counter>, cx: &mut App) {
    weak.update_in(cx, |counter, _window, _cx| {
        counter.value += 1;
    })
    .ok();
}

fn ok_unwrap_or_else_uses_error() {
    let _value = io_result().unwrap_or_else(|error| {
        let _text = error.to_string();
        0
    });
}

fn ok_match_underscore_used() {
    match io_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(_error) => {
            let _text = _error.to_string();
        }
    }
}

fn ok_match_guard_uses_error() {
    match io_result() {
        Ok(value) => {
            let _value = value;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => {}
    }
}

fn ok_weak_if_let(weak: &WeakEntity<Counter>, cx: &mut App) {
    if let Ok(value) = weak.update(cx, |counter, _cx| counter.value) {
        let _value = value;
    }
}

fn ok_weak_match(weak: &WeakEntity<Counter>, cx: &mut App) {
    match weak.update(cx, |counter, _cx| counter.value) {
        Ok(value) => {
            let _value = value;
        }
        Err(_) => {}
    }
}

// Updating a window fails only because the window is gone, like updating a
// `WeakEntity` whose entity is gone.
fn ok_window_handle_update_ok(handle: &WindowHandle<Counter>, cx: &mut App) {
    handle
        .update(cx, |counter, _window, _cx| {
            counter.value += 1;
        })
        .ok();
}

fn ok_window_handle_read_with_ok(handle: &WindowHandle<Counter>, cx: &App) {
    handle.read_with(cx, |counter, _app| counter.value).ok();
}

fn ok_any_window_handle_update_ok(handle: AnyWindowHandle, cx: &mut App) {
    handle
        .update(cx, |_root, _window, _cx| {})
        .ok();
}

fn ok_async_window_context_update_ok(cx: &mut AsyncWindowContext) {
    cx.update(|_window, _cx| {}).ok();
}

fn ok_async_window_context_update_root_ok(cx: &mut AsyncWindowContext) {
    cx.update_root(|_root, _window, _cx| {}).ok();
}

fn ok_async_app_update_window_ok(cx: &mut AsyncApp, handle: AnyWindowHandle) {
    cx.update_window(handle, |_root, _window, _cx| {}).ok();
}

fn ok_app_update_window_ok(app: &mut App, handle: AnyWindowHandle) {
    app.update_window(handle, |_root, _window, _cx| {}).ok();
}

fn ok_async_window_context_update_window_ok(
    cx: &mut AsyncWindowContext,
    handle: AnyWindowHandle,
) {
    cx.update_window(handle, |_root, _window, _cx| {}).ok();
}

fn ok_window_handle_if_let(handle: &WindowHandle<Counter>, cx: &mut App) {
    if let Ok(value) = handle.update(cx, |counter, _window, _cx| counter.value) {
        let _value = value;
    }
}

fn ok_window_handle_match(handle: &WindowHandle<Counter>, cx: &mut App) {
    match handle.update(cx, |counter, _window, _cx| counter.value) {
        Ok(value) => {
            let _value = value;
        }
        Err(_) => {}
    }
}

fn ok_app_update_window_if_let(app: &mut App, handle: AnyWindowHandle) {
    if let Ok(_) = app.update_window(handle, |_root, _window, _cx| {}) {
    }
}

fn ok_async_app_update_window_match(cx: &mut AsyncApp, handle: AnyWindowHandle) {
    match cx.update_window(handle, |_root, _window, _cx| {}) {
        Ok(_) => {}
        Err(_) => {}
    }
}

fn ok_window_handle_update_unwrap_or_ok(handle: &WindowHandle<Counter>, cx: &mut App) {
    let _value = handle
        .update(cx, |counter, _window, _cx| counter.value)
        .unwrap_or(0);
}

fn ok_window_handle_read_ok(handle: &WindowHandle<Counter>, cx: &App) {
    let _value = handle.read(cx).ok();
}

fn ok_window_handle_entity_ok(handle: &WindowHandle<Counter>, cx: &mut App) {
    handle.entity(cx).ok();
}

fn ok_window_handle_root_ok(handle: &WindowHandle<Counter>, cx: &mut App) {
    handle.root(cx).ok();
}

fn ok_any_window_handle_read_ok(handle: AnyWindowHandle, cx: &App) {
    handle
        .read::<Counter, _, _>(cx, |_root, _cx| {})
        .ok();
}

fn ok_async_window_context_read_global_ok(cx: &mut AsyncWindowContext) {
    cx.read_global(|_global, _window, _cx| {}).ok();
}

fn ok_async_window_context_update_global_ok(cx: &mut AsyncWindowContext) {
    cx.update_global(|_global, _window, _cx| {}).ok();
}

fn ok_visual_context_update_window_entity_ok(
    cx: &mut BenchWindowContext2,
    entity: &Entity<Counter>,
) {
    cx.update_window_entity(entity, |_counter, _window, _cx| {}).ok();
}

fn ok_visual_context_new_window_entity_ok(cx: &mut BenchWindowContext2) {
    cx.new_window_entity(|_window, _cx| Counter { value: 0 }).ok();
}

impl Focusable for Counter {
    fn focus_handle(&self) {}
}

fn ok_visual_context_focus_ok(cx: &mut BenchWindowContext2, entity: &Entity<Counter>) {
    cx.focus(entity).ok();
}

fn ok_visual_context_replace_root_view_ok(cx: &mut BenchWindowContext2) {
    cx.replace_root_view(|_window, _cx| gpui::Thing).ok();
}

fn ok_generic_visual_context_focus<VC>(cx: &mut VC, entity: &Entity<Counter>)
where
    VC: VisualContext<Result<()> = std::result::Result<(), anyhow::Error>>,
{
    cx.focus(entity).ok();
}

fn ok_generic_app_context_update_window<C: AppContext>(cx: &mut C, handle: AnyWindowHandle) {
    cx.update_window(handle, |_root, _window, _cx| {}).ok();
}

fn ok_generic_app_context_read_window<C: AppContext>(
    cx: &C,
    handle: &WindowHandle<gpui::Thing>,
) {
    cx.read_window(handle, |_root, _cx| {}).ok();
}

struct QueueIter(PriorityQueueReceiver<u8>);

impl Iterator for QueueIter {
    type Item = u8;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.pop().ok()
    }
}

fn main() {}
