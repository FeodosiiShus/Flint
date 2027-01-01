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

fn ok_ok_propagate() -> Option<u8> {
    let value = io_result().ok()?;
    Some(value)
}

fn ok_ok_propagate_then_chain() -> Option<u8> {
    let values = [io_result()];
    values.iter().filter_map(|r| {
        let value = r.as_ref().ok()?;
        Some(*value)
    }).next()
}

fn ok_ok_try_in_closure() -> Option<u8> {
    let value = io_result().ok()?;
    Some(value)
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

fn main() {}
