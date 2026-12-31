import { expect, test } from "bun:test";
import { findSourceViolations } from "../../src/checks/index.js";
import { createRepo } from "../support/repo.js";

const baseConfig = "too-many-lines-threshold = 100\nexcessive-nesting-threshold = 0\nallow-unwrap-in-tests = true\n";

async function check(files, configText) {
  const repo = createRepo();
  try {
    repo.write("clippy.toml", configText);
    for (const [file, content] of Object.entries(files)) {
      repo.write(file, content);
    }
    return await findSourceViolations(repo.root, Object.keys(files));
  } finally {
    repo.remove();
  }
}

test("reports disallowed methods by written full path with reason and replacement", async () => {
  const config = `${baseConfig}disallowed-methods = [
    "std::process::Command::output",
    { path = "serde_json::from_reader", reason = "slow", replacement = "serde_json::from_slice" },
]
`;
  const source = `fn f() {
    std::process::Command::output();
    ::serde_json::from_reader();
}
`;
  const violations = await check({ "src/lib.rs": source }, config);
  expect(violations.map((violation) => [violation.line, violation.rule, violation.message])).toEqual([
    [2, "disallowed_methods", "std::process::Command::output is disallowed; do not add allow or expect"],
    [
      3,
      "disallowed_methods",
      "serde_json::from_reader is disallowed: slow; use serde_json::from_slice; do not add allow or expect",
    ],
  ]);
});

test("honors allow and expect exemptions", async () => {
  const config = `${baseConfig}disallowed-methods = ["std::process::Command::output"]\n`;
  const source = `#[allow(clippy::disallowed_methods)]
fn allowed() {
    std::process::Command::output();
}
#[expect(clippy::disallowed_methods)]
fn expected() {
    std::process::Command::output();
}
fn reported() {
    std::process::Command::output();
}
`;
  const violations = await check({ "src/lib.rs": source }, config);
  expect(violations.filter((violation) => violation.rule === "disallowed_methods").map((violation) => violation.line)).toEqual([10]);
});

test("uses the nearest clippy.toml for disallowed methods", async () => {
  const rootConfig = `${baseConfig}disallowed-methods = ["std::process::Command::output"]\n`;
  const crateConfig = `${baseConfig}disallowed-methods = ["smol::Timer::after"]\n`;
  const source = `fn f() {
    std::process::Command::output();
    smol::Timer::after();
}
`;
  const repo = createRepo();
  try {
    repo.write("clippy.toml", rootConfig);
    repo.write("crates/git/clippy.toml", crateConfig);
    repo.write("src/lib.rs", source);
    repo.write("crates/git/src/lib.rs", source);
    const violations = await findSourceViolations(repo.root, ["src/lib.rs", "crates/git/src/lib.rs"]);
    expect(violations.map((violation) => `${violation.file}:${violation.line}:${violation.rule}`)).toEqual([
      "src/lib.rs:2:disallowed_methods",
      "crates/git/src/lib.rs:3:disallowed_methods",
    ]);
  } finally {
    repo.remove();
  }
});
