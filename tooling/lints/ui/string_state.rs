// compile-flags: --force-warn string_state
// Tests for the `string_state` lint.

#![allow(unused)]

fn main() {}

// ==================== SHOULD FIRE ====================

fn by_variable(status: &str) {
    if status == "running" {}
    if status != "paused" {}
    if "running" == status {}
}

struct Job {
    status: String,
    state: &'static str,
}

fn by_field(job: &Job) {
    if job.status == "running" {}
    if job.state != "disabled" {}
    if "active" == job.state {}
}

fn by_method(obj: &Obj) {
    if obj.status() == "running" {}
    if obj.kind() != "chat" {}
}

struct Obj;

impl Obj {
    fn status(&self) -> &'static str { "running" }
    fn kind(&self) -> String { String::new() }
}

fn by_match(status: &str) {
    match status {
        "running" => {}
        "paused" => {}
        _ => {}
    }
    if matches!(status, "running" | "paused") {}
}

fn by_phase(phase: &str, mode: &str, kind: &str) {
    if phase == "start" {}
    if mode != "fast" {}
    match kind {
        "a" => {}
        _ => {}
    }
}

// ================== SHOULD NOT FIRE ====================

fn enum_like(status: Status) {
    match status {
        Status::Running => {}
        Status::Paused => {}
    }
    if matches!(status, Status::Running) {}
}

enum Status {
    Running,
    Paused,
}

fn other_names(name: &str, text: &str, id: &str) {
    if name == "running" {}
    if text != "paused" {}
    match name {
        "running" => {}
        _ => {}
    }
    if matches!(id, "x") {}
}

fn status_not_literal(status: &str, other: &str) {
    if status == other {}
    if status == format!("running") {}
    if status.len() == 7 {}
}

fn enum_string_value(kind: EKind) {
    if kind == EKind::A {}
}

#[derive(PartialEq)]
enum EKind {
    A,
}

// A `kind()` on a foreign type is not reported: its strings are dictated
// from outside, like `tree_sitter::Node::kind`. The fixture below is
// simulated by checking the method's defining crate in the lint: the
// sample type is defined in this crate but its `kind()` is on
// `tree_sitter::Node` in the real codebase; here we just verify a local
// type's `kind()` with an enum-like return is still reported via `Obj`
// above, and a foreign-crate type would be exempt.

// An item from a macro is not reported: its comparison is not written here.
macro_rules! state_cmp {
    ($status:expr) => {
        $status == "running"
    };
}

fn from_macro(status: &str) -> bool {
    state_cmp!(status)
}
