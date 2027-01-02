import { expect, test } from "bun:test";
import { findSourceViolations } from "../../src/checks/index.js";
import { withoutMovedExemptions } from "../../src/checks/new-exemptions.js";
import { createRepo } from "../support/repo.js";

async function violationsOf(source, file = "src/lib.rs") {
  const repo = createRepo();
  try {
    repo.write(file, source);
    const violations = await findSourceViolations(repo.root, [file]);
    return violations.filter((violation) => violation.rule === "new_exemption");
  } finally {
    repo.remove();
  }
}

async function exemptions(source, file) {
  return (await violationsOf(source, file)).map((violation) => [violation.line, violation.exempted]);
}

test("reports attributes that switch off any lint, group or level", async () => {
  const source = `#![allow(clippy::string_slice)]
#[expect(clippy::unwrap_used, reason = "later")]
fn one() {}
#[allow(
    clippy::indexing_slicing,
    clippy::too_many_lines
)]
fn two() {
    #[allow(clippy::panic)]
    let value = three();
}
#[cfg_attr(not(test), expect(clippy::get_unwrap))]
fn three() {}
#[allow(clippy::restriction)]
fn group() {}
#[expect(disguised_indexing)]
fn our_own_lint() {}
#[warn(clippy::type_complexity)]
fn warned() {}
#[allow(clippy::wrong_self_convention)]
fn other() {}
#![allow(dead_code)]
`;
  expect(await exemptions(source)).toEqual([
    [1, ["string_slice"]],
    [2, ["unwrap_used"]],
    [4, ["indexing_slicing", "too_many_lines"]],
    [9, ["panic"]],
    [12, ["get_unwrap"]],
    [14, ["restriction"]],
    [16, ["disguised_indexing"]],
    [18, ["type_complexity"]],
    [20, ["wrong_self_convention"]],
    [22, ["dead_code"]],
  ]);
});

test("reports exemptions in tests and inside cfg_attr and macro_rules!", async () => {
  const source = `#[cfg(test)]
mod tests {
    #[allow(clippy::string_slice)]
    fn helper() {}
}
#[cfg_attr(target_os = "windows", allow(unused))]
fn windows_only() {}
macro_rules! make {
    () => {
        #[allow(clippy::panic)]
        fn made() {}
    };
}
pub(crate) use make;
`;
  const found = await exemptions(source);
  expect(found).toEqual(
    expect.arrayContaining([
      [3, ["string_slice"]],
      [6, ["unused"]],
      [10, ["panic"]],
    ]),
  );
});

test("leaves alone stricter levels and words in strings and comments", async () => {
  const source = `#![forbid(clippy::unwrap_used)]
#![deny(clippy::type_complexity, reason = "strict")]
/// Never write #[allow(clippy::panic)] here, and never // ast-grep-ignore either.
fn three() {
    let words = "an #[allow(clippy::panic)] in a string, ast-grep-ignore too";
    let slashes = "// ast-grep-ignore";
    let _ = (words, slashes);
}
#[cfg(test)]
mod tests {
    // A kind word in a comment is not an exemption.
    fn helper() {}
}
`;
  const found = await exemptions(source);
  expect(found.filter(([, rules]) => rules.includes("panic") || rules.includes("type_complexity") || rules.includes("unwrap_used"))).toEqual([]);
  expect(found).toEqual([]);
});

test("reports cfg_attr(test, ..) too: exemptions in tests are rejected", async () => {
  const source = `#![cfg_attr(test, allow(clippy::string_slice))]
#[cfg_attr(any(test, feature = "x"), allow(clippy::panic))]
fn f() {}
`;
  expect(await exemptions(source)).toEqual(
    expect.arrayContaining([
      [1, ["string_slice"]],
      [2, ["panic"]],
    ]),
  );
});

test("reports cfg(clippy), cfg(not(clippy)) and cfg(dylint_lib = ..), also compound", async () => {
  const source = `#[cfg(clippy)]
fn under_clippy() {}
#[cfg(not(clippy))]
fn under_rustc() {}
#[cfg(all(clippy, target_os = "macos"))]
fn all_clippy() {}
#[cfg(any(not(clippy), test))]
fn any_not_clippy() {}
#![cfg_attr(dylint_lib = "lints", expect(file_too_long))]
#[cfg(all(dylint_lib = "lints", target_os = "macos"))]
fn dylint_only() {}
`;
  const found = await exemptions(source);
  expect(found).toEqual(
    expect.arrayContaining([
      [1, ["cfg(clippy)"]],
      [3, ["cfg(clippy)"]],
      [5, ["cfg(clippy)"]],
      [7, ["cfg(clippy)"]],
      [9, ["file_too_long"]],
      [9, ["cfg(dylint_lib)"]],
      [10, ["cfg(dylint_lib)"]],
    ]),
  );
  const messages = (await violationsOf(source)).map((violation) => violation.message);
  expect(messages.some((message) => message.includes("cfg(clippy)"))).toBe(true);
});

test("reports a cognitive complexity limit attribute, also inside macro_rules!, but not in strings or comments", async () => {
  const source = `#[clippy::cognitive_complexity = "100"]
fn limited() {}
#[clippy::cognitive_complexity = "9"]
fn nearly() {}
fn text() {
    let words = "#[clippy::cognitive_complexity = \\"100\\"]";
    // #[clippy::cognitive_complexity = "100"]
    let _ = words;
}
macro_rules! make {
    () => {
        #[clippy::cognitive_complexity = "100"]
        fn made() {}
    };
}
`;
  expect(await exemptions(source)).toEqual([
    [1, ["clippy::cognitive_complexity limit"]],
    [3, ["clippy::cognitive_complexity limit"]],
    [12, ["clippy::cognitive_complexity limit"]],
  ]);
});

test("reports rustfmt::skip, include! of a .rs file and #[path] outside the crate", async () => {
  const source = `#[rustfmt::skip]
fn skipped() {}
fn generated() {
    include!("generated.rs");
    include!(concat!(env!("OUT_DIR"), "/gen.rs"));
}
#[path = "../../outside.rs"]
mod outside;
`;
  expect(await exemptions(source)).toEqual([
    [1, ["rustfmt::skip"]],
    [4, ["include!"]],
    [5, ["include!"]],
    [7, ['#[path = "../../outside.rs"]']],
  ]);
});

test("a #[path] inside the crate (even outside src/), include! of a non-Rust file, and include! in a comment pass", async () => {
  const source = `#[path = "../wit/settings.rs"]
mod inside;
fn text() {
    include!("data.txt");
}
// include!("commented.rs") is only a comment
`;
  expect(await exemptions(source, "crates/demo/src/settings.rs"), ).toEqual([]);
});

test("reports comments that switch a tool off", async () => {
  const source = `fn one() {} // ast-grep-ignore: sg-no-dbg-macro
fn two() {} // lizard forgives this
fn three() {} // #lizard forgives this
/* ast-grep-ignore */
//// ast-grep-ignore
fn four() {}
`;
  const found = await exemptions(source);
  expect(found).toEqual(
    expect.arrayContaining([
      [1, ["ast-grep-ignore"]],
      [2, ["lizard forgives"]],
      [3, ["#lizard forgives"]],
      [4, ["ast-grep-ignore"]],
      [5, ["ast-grep-ignore"]],
    ]),
  );
});

test("the dead_code message says what to do instead", async () => {
  const source = `#[allow(dead_code)]
fn unused_here() {}
`;
  const [violation] = await violationsOf(source);
  expect(violation.message).toContain("cfg(target_os = ..)");
  expect(violation.message).toContain("delete the item");
});

test("moved code passes, an exchanged lint fails, and a deleted exemption passes", async () => {
  const moved = {
    line: 1,
    endLine: 1,
    column: 1,
    rule: "new_exemption",
    exempted: ["too_many_lines"],
    message: "change the code instead of switching off too_many_lines",
  };
  const removedMove = ['-#[expect(clippy::too_many_lines, reason = "Has to be split")]'];
  expect(withoutMovedExemptions([moved], removedMove)).toEqual([]);

  const removedOther = ['-#[allow(clippy::type_complexity)]'];
  expect(withoutMovedExemptions([moved], removedOther)).toEqual([moved]);

  const plain = {
    line: 1,
    endLine: 1,
    column: 1,
    rule: "new_exemption",
    exempted: ["unwrap_used"],
    message: "change the code instead of switching off unwrap_used",
  };
  expect(withoutMovedExemptions([plain], ['-#[allow(clippy::unwrap_used)]'])).toEqual([]);
  expect(withoutMovedExemptions([], ['-#[allow(clippy::unwrap_used)]'])).toEqual([]);
});

test("a moved cfg(dylint_lib) exemption passes, an exchanged one fails", async () => {
  const moved = {
    line: 1,
    endLine: 1,
    column: 1,
    rule: "new_exemption",
    exempted: ["cfg(dylint_lib)"],
    message: "change the code instead of cfg(dylint_lib = ..)",
  };
  expect(withoutMovedExemptions([moved], ['-#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]'])).toEqual([]);
  expect(withoutMovedExemptions([moved], ["-#[allow(clippy::unwrap_used)]"])).toEqual([moved]);
});

test("a cognitive complexity limit attribute gets no moved credit", async () => {
  const limited = {
    line: 1,
    endLine: 1,
    column: 1,
    rule: "new_exemption",
    exempted: ["clippy::cognitive_complexity limit"],
    message: "x",
  };
  expect(withoutMovedExemptions([limited], ['-#[clippy::cognitive_complexity = "8"]'])).toEqual([limited]);
  expect(
    withoutMovedExemptions(
      [limited],
      ["-/*", '-clippy::cognitive_complexity = "8"', "-*/"],
    ),
  ).toEqual([limited]);
});

test("a prose mention or a string does not mint moved-exemption credit", async () => {
  const plain = {
    line: 1,
    endLine: 1,
    column: 1,
    rule: "new_exemption",
    exempted: ["unwrap_used"],
    message: "change the code instead of switching off unwrap_used",
  };
  expect(withoutMovedExemptions([plain], ["-// see clippy::unwrap_used"])).toEqual([plain]);
  expect(withoutMovedExemptions([plain], ['-let s = "clippy::unwrap_used";'])).toEqual([plain]);
  const marker = { ...plain, exempted: ["ast-grep-ignore"] };
  expect(withoutMovedExemptions([marker], ["-// mentions ast-grep-ignore in prose"])).toEqual([marker]);
  // #[allow(..)] with a trailing directive is a real directive; it mints credit for the lint.
  expect(withoutMovedExemptions([plain], ["-#[allow(clippy::unwrap_used)] // ast-grep-ignore"])).toEqual([]);
  expect(withoutMovedExemptions([marker], ["-// see ast-grep-ignore for details"])).toEqual([marker]);
});

test("two moved exemptions need two removed ones", async () => {
  const one = {
    line: 1,
    endLine: 1,
    column: 1,
    rule: "new_exemption",
    exempted: ["too_many_lines"],
    message: "x",
  };
  const two = { ...one, line: 2 };
  const removed = ['-#[expect(clippy::too_many_lines)]'];
  const kept = withoutMovedExemptions([one, two], removed);
  expect(kept.length).toBe(1);
  expect(kept[0].line).toBe(2);
});
