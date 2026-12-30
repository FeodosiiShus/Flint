import { expect, test } from "bun:test";
import { findSourceViolations } from "../../src/checks/index.js";
import { createRepo } from "../support/repo.js";

async function exemptions(source) {
  const repo = createRepo();
  try {
    repo.write("src/lib.rs", source);
    const violations = await findSourceViolations(repo.root, ["src/lib.rs"]);
    return violations
      .filter((violation) => violation.rule === "new_exemption")
      .map((violation) => [violation.line, violation.exempted]);
  } finally {
    repo.remove();
  }
}

test("reports attributes that switch off a limit or a rule against panics", async () => {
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
`;
  expect(await exemptions(source)).toEqual([
    [1, ["string_slice"]],
    [2, ["unwrap_used"]],
    [4, ["indexing_slicing", "too_many_lines"]],
    [9, ["panic"]],
    [12, ["get_unwrap"]],
    [14, ["restriction"]],
    [16, ["disguised_indexing"]],
  ]);
});

test("leaves alone other rules, stricter levels and tests", async () => {
  const source = `#![forbid(clippy::unwrap_used)]
#![cfg_attr(test, allow(clippy::string_slice))]
#[allow(clippy::type_complexity)]
fn one() {}
#[allow(clippy::disallowed_methods)]
fn two() {}
/// Never write #[allow(clippy::panic)].
fn three() {}
#[cfg(test)]
mod tests {
    #[allow(clippy::string_slice)]
    fn helper() {}
}
#[expect(clippy::unwrap_used, reason = "Only tests use it")]
#[cfg(any(test, feature = "test-support"))]
fn fake() {}
`;
  expect(await exemptions(source)).toEqual([]);
});
