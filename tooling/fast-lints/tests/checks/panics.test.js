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
    let entry = map["key"];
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
    [5, "indexing_slicing"],
    [6, "disguised_indexing"],
    [7, "disguised_indexing"],
    [11, "unwrap_used"],
    [12, "panic"],
    [13, "unimplemented"],
  ]);
});

test("leaves alone what Clippy has to judge or what can't panic at run time", async () => {
  const source = `const FIRST: u8 = TABLE[OFFSET];
fn f(color: [f32; 4], items: &[u8], i: usize) -> Option<u8> {
    let alpha = color[3];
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
