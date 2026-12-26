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

// ================== SHOULD NOT FIRE ==================

// 1000 lines.
#[path = "../test_files/file_too_long/at_the_limit.rs"]
mod at_the_limit;

// 1500 lines in a file of tests.
#[path = "../test_files/file_too_long/tests.rs"]
mod tests;

// 1001 lines, but expected at the top of the file.
#[path = "../test_files/file_too_long/expected.rs"]
mod expected;

fn main() {}
