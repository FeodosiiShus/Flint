// Tests for the `file_too_long` lint.

#![allow(unused)]

// ==================== SHOULD FIRE ====================

// 1001 lines.
#[path = "../test_files/file_too_long/one_line_too_many.rs"]
mod one_line_too_many;

// 1501 lines in a file of tests.
#[path = "../test_files/file_too_long/long_tests.rs"]
mod long_tests;

// 1001 lines. Reported once, not again for the module inside.
#[path = "../test_files/file_too_long/long_with_inline_module.rs"]
mod long_with_inline_module;

// One line more than the attribute allows.
#[path = "../test_files/file_too_long/grown.rs"]
mod grown;

// The number is 101 above the length.
#[path = "../test_files/file_too_long/shortened.rs"]
mod shortened;

// The attribute of a file doesn't count for the files of its modules.
#[path = "../test_files/file_too_long/with_long_child.rs"]
mod with_long_child;

// Reported once, without asking for a reason.
#[path = "../test_files/file_too_long/long_and_forbidden.rs"]
mod long_and_forbidden;

// 1000 lines, so the attribute isn't needed.
#[path = "../test_files/file_too_long/short_enough.rs"]
mod short_enough;

#[path = "../test_files/file_too_long/without_a_number.rs"]
mod without_a_number;

#[path = "../test_files/file_too_long/without_a_reason.rs"]
mod without_a_reason;

// ================== SHOULD NOT FIRE ==================

// 1000 lines.
#[path = "../test_files/file_too_long/at_the_limit.rs"]
mod at_the_limit;

// 1500 lines in a file of tests.
#[path = "../test_files/file_too_long/tests.rs"]
mod tests;

// 1001 lines, as many as the attribute at the top of the file allows.
#[path = "../test_files/file_too_long/expected.rs"]
mod expected;

// A short file may forbid the lint.
#[path = "../test_files/file_too_long/forbidden.rs"]
mod forbidden;

// The number is 100 above the length.
#[path = "../test_files/file_too_long/expected_with_room.rs"]
mod expected_with_room;

fn main() {}
