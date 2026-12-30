import { expect, test } from "bun:test";
import { findSourceViolations } from "../../src/checks/index.js";
import { createRepo } from "../support/repo.js";

const CONFIG = "allow-unwrap-in-tests = true\ntoo-many-lines-threshold = 100\n";

async function rulesByLine(files) {
  const repo = createRepo();
  try {
    repo.write("clippy.toml", CONFIG);
    for (const [file, content] of Object.entries(files)) {
      repo.write(file, content);
    }
    const violations = await findSourceViolations(repo.root, Object.keys(files));
    return violations.map((violation) => [violation.line, violation.rule]);
  } finally {
    repo.remove();
  }
}

test("reports code that can panic", async () => {
  const source = `fn f(text: &str, items: &[u8], map: &Map, i: usize) {
    let tail = &text[i..];
    let head = &text[..2];
    let item = items[i];
    let first = items.first().expect("not empty");
    let third = text
        .chars()
        .nth(3)
        .expect("long enough");
    let found = map.get("key").unwrap();
    panic!("no");
    unimplemented!()
}
`;
  expect(await rulesByLine({ "src/lib.rs": source })).toEqual([
    [2, "indexing_slicing"],
    [3, "indexing_slicing"],
    [4, "indexing_slicing"],
    [5, "disguised_indexing"],
    [6, "disguised_indexing"],
    [10, "unwrap_used"],
    [11, "panic"],
    [12, "unimplemented"],
  ]);
});

test("leaves alone what Clippy has to judge or what can't panic at run time", async () => {
  const source = `const FIRST: u8 = TABLE[OFFSET];
fn f(color: [f32; 4], items: &[u8], json: &Value, i: usize) -> Option<u8> {
    let alpha = color[3];
    let name = json["name"].as_str();
    let all = &items[..];
    let digits = vec![0; i];
    let name = lookup(i).expect("registered at the start");
    items.get(i).copied()
}
`;
  expect(await rulesByLine({ "src/lib.rs": source })).toEqual([]);
});

test("leaves tests alone", async () => {
  const body = '(items: &[u8], i: usize) {\n    items[i];\n    items.first().expect("one");\n    panic!("no");\n}\n';
  expect(
    await rulesByLine({
      "src/lib.rs": `#[gpui::test]\nfn t${body}#[cfg(test)]\nmod tests {\n    fn helper${body}}\n#[cfg(test)]\nmod support;\n`,
      "src/support.rs": `fn helper${body}`,
      "tests/all.rs": `fn helper${body}`,
    }),
  ).toEqual([]);
});

test("leaves code alone that isn't built into the app", async () => {
  const body = '(items: &[u8], i: usize) {\n    items[i];\n    items.first().unwrap();\n    panic!("no");\n}\n';
  const outside = [
    'any(test, feature = "test-support")',
    'any(feature = "bench-support", all(test, feature = "profiler"))',
    'all(target_os = "macos", any(test, feature = "test-support"))',
  ];
  for (const condition of outside) {
    expect(await rulesByLine({ "src/lib.rs": `#[cfg(${condition})]\nfn fake${body}` })).toEqual([]);
  }
  expect(await rulesByLine({ "benches/speed.rs": `fn f${body}`, "examples/window.rs": `fn f${body}` })).toEqual([]);

  const inside = ["not(test)", 'any(debug_assertions, feature = "test-support")', 'feature = "screen-capture"'];
  for (const condition of inside) {
    expect(await rulesByLine({ "src/lib.rs": `#[cfg(${condition})]\nfn real${body}` })).toHaveLength(3);
  }
});

test("an attribute hides nothing", async () => {
  const source = `#![expect(clippy::indexing_slicing)]
#[expect(clippy::unwrap_used, clippy::panic, reason = "Has to return an error")]
fn f(items: &[u8], i: usize) -> u8 {
    if i == 0 {
        panic!("no");
    }
    items[i] + g().unwrap()
}
`;
  const found = await rulesByLine({ "src/lib.rs": source });
  expect(found.filter(([, rule]) => rule !== "new_exemption")).toEqual([
    [5, "panic"],
    [7, "indexing_slicing"],
    [7, "unwrap_used"],
  ]);
});
