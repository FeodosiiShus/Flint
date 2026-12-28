import { expect, test } from "bun:test";
import { findSourceViolations } from "../../src/checks/index.js";
import { createRepo } from "../support/repo.js";

const baseConfig = "too-many-lines-threshold = 100\nexcessive-nesting-threshold = 0\n";

function config(overrides = "") {
  return `${baseConfig}${overrides}`;
}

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

test("reports unwrap and unwrap_err with actionable messages", async () => {
  const source = `fn f(a: Option<u8>) {
    a.unwrap();
    a.unwrap_err();
}
`;
  const violations = await check({ "src/lib.rs": source }, config("allow-unwrap-in-tests = true\n"));
  expect(violations.map((violation) => [violation.line, violation.rule, violation.message])).toEqual([
    [2, "unwrap_used", 'use ? or .expect("why") instead of .unwrap(); do not add allow or expect'],
    [3, "unwrap_used", 'use ? or .expect("why") instead of .unwrap_err(); do not add allow or expect'],
  ]);
});

test("allows unwrap in test attributes, tests/ paths, and cfg(test) module files", async () => {
  const lib = `#[test]
fn t(a: Option<u8>) -> u8 {
    a.unwrap()
}
#[cfg(test)]
mod tests {
    fn helper(a: Option<u8>) -> u8 {
        a.unwrap()
    }
}
`;
  expect(await check({ "src/lib.rs": lib }, config("allow-unwrap-in-tests = true\n"))).toEqual([]);
  const helper = "fn helper(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n";
  expect(await check({ "tests/helper.rs": helper }, config("allow-unwrap-in-tests = true\n"))).toEqual([]);
  expect(
    await check(
      {
        "src/lib.rs": "#[cfg(test)]\nmod helper;\n",
        "src/helper.rs": helper,
      },
      config("allow-unwrap-in-tests = true\n"),
    ),
  ).toEqual([]);
  const places = (violations) => violations.map((violation) => `${violation.file}:${violation.line}:${violation.rule}`);
  const productionModule = await check(
    { "src/lib.rs": "mod other;\n", "src/other.rs": helper },
    config("allow-unwrap-in-tests = true\n"),
  );
  expect(places(productionModule)).toEqual(["src/other.rs:2:unwrap_used"]);
  const forbiddenInTests = await check({ "tests/helper.rs": helper }, baseConfig);
  expect(places(forbiddenInTests)).toEqual(["tests/helper.rs:2:unwrap_used"]);
});

test("allows unwrap in const contexts unless configured otherwise", async () => {
  const source = `const X: u8 = Some(1).unwrap();
static Y: u8 = Some(2).unwrap();
fn f(a: Option<u8>) {
    const Z: u8 = Some(3).unwrap();
    let b = const { Some(4).unwrap() };
    a.unwrap();
}
`;
  const allowed = await check({ "src/lib.rs": source }, baseConfig);
  expect(allowed.map((violation) => [violation.line, violation.rule])).toEqual([[6, "unwrap_used"]]);
  const disallowed = await check({ "src/lib.rs": source }, config("allow-unwrap-in-consts = false\n"));
  expect(disallowed.map((violation) => violation.line)).toEqual([1, 2, 4, 5, 6]);
});

test("honors allow, expect, cfg_attr, and statement exemptions", async () => {
  const source = `#[allow(clippy::unwrap_used)]
fn allowed(a: Option<u8>) -> u8 {
    a.unwrap()
}
#[expect(clippy::unwrap_used)]
fn expected(a: Option<u8>) -> u8 {
    a.unwrap()
}
#[cfg_attr(test, allow(clippy::unwrap_used))]
fn cfg_attr_allowed(a: Option<u8>) -> u8 {
    a.unwrap()
}
fn statement(a: Option<u8>) -> u8 {
    #[allow(clippy::unwrap_used)]
    let b = a.unwrap();
    a.unwrap()
}
`;
  const violations = await check({ "src/lib.rs": source }, baseConfig);
  expect(violations.map((violation) => [violation.line, violation.rule])).toEqual([[16, "unwrap_used"]]);
});
