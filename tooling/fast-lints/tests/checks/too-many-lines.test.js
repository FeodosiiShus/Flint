import { expect, test } from "bun:test";
import { findSourceViolations } from "../../src/checks/index.js";
import { createRepo } from "../support/repo.js";

const config = "too-many-lines-threshold = 2\nexcessive-nesting-threshold = 0\n";

async function check(files, configText = config) {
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

test("counts code lines like Clippy, ignoring blank and comment-only lines", async () => {
  const source = `fn commented() {
    // one

    /* two
       three */
    let x = 1; // four
    let y = 2;
    /* five */
}
`;
  expect(await check({ "src/lib.rs": source })).toEqual([]);
  const longer = source.replace("    let y = 2;\n", "    let y = 2;\n    let z = 3;\n");
  expect(await check({ "src/lib.rs": longer })).toEqual([
    {
      file: "src/lib.rs",
      line: 1,
      endLine: 10,
      rule: "too_many_lines",
      message: "this function has too many lines (3/2); do not add allow or expect",
    },
  ]);
});

test("handles threshold zero as any nonempty function body", async () => {
  const source = "fn empty() {}\nfn nonempty() {\n    x();\n}\n";
  const violations = await check(
    { "src/lib.rs": source },
    "too-many-lines-threshold = 0\nexcessive-nesting-threshold = 0\n",
  );
  expect(violations.map((violation) => [violation.line, violation.message])).toEqual([
    [2, "this function has too many lines (1/0); do not add allow or expect"],
  ]);
});

test("skips closures as independent scopes while counting them in the parent", async () => {
  const source = `fn outer() {
    let f = || {
        a();
        b();
        c();
    };
    f();
}
`;
  const violations = await check({ "src/lib.rs": source });
  expect(violations).toHaveLength(1);
  expect(violations[0]).toMatchObject({
    file: "src/lib.rs",
    line: 1,
    rule: "too_many_lines",
    message: "this function has too many lines (6/2); do not add allow or expect",
  });
});

test("reports nested functions and keeps their body spans", async () => {
  const source = `fn outer() {
    fn inner() {
        a();
        b();
        c();
    }
}
`;
  const violations = await check({ "src/lib.rs": source });
  expect(violations.map((violation) => [violation.line, violation.endLine, violation.message])).toEqual([
    [1, 7, "this function has too many lines (5/2); do not add allow or expect"],
    [2, 6, "this function has too many lines (3/2); do not add allow or expect"],
  ]);
});

test("ignores braces and fake functions inside strings, raw strings, and macros", async () => {
  const source = `const TEXT: &str = r#"fn fake() { if x { } }"#;
macro_rules! m {
    () => {
        fn fake2() { if x { } }
    };
}
fn real() {
    m! {
        fn fake3() {
            if x { }
        }
    }
}
`;
  const violations = await check({ "src/lib.rs": source });
  expect(violations.map((violation) => [violation.line, violation.message])).toEqual([
    [7, "this function has too many lines (5/2); do not add allow or expect"],
  ]);
});

test("handles unicode identifiers and source before the function", async () => {
  const source = `const S: &str = "✓ {{";

fn café() {
    let привет = "✓ {{";
    // ✓ comment
    привет.len();
}
`;
  const violations = await check(
    { "src/lib.rs": source },
    "too-many-lines-threshold = 1\nexcessive-nesting-threshold = 0\n",
  );
  expect(violations.map((violation) => [violation.line, violation.message])).toEqual([
    [3, "this function has too many lines (2/1); do not add allow or expect"],
  ]);
});

test("honors allow, expect, and cfg_attr exemptions", async () => {
  const source = `#[allow(clippy::too_many_lines)]
fn allowed() {
    x();
}
#[expect(clippy::too_many_lines)]
fn expected() {
    x();
}
#[cfg_attr(test, allow(clippy::too_many_lines))]
fn cfg_attr_allowed() {
    x();
}
#[warn(clippy::too_many_lines)]
fn warned() {
    x();
}
fn reported() {
    x();
}
`;
  const violations = await check(
    { "src/lib.rs": source },
    "too-many-lines-threshold = 0\nexcessive-nesting-threshold = 0\n",
  );
  const tooLong = violations.filter((violation) => violation.rule === "too_many_lines");
  expect(tooLong.map((violation) => violation.line)).toEqual(expect.arrayContaining([14, 17]));
});
