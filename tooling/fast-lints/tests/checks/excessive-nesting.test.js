import { expect, test } from "bun:test";
import { findSourceViolations } from "../../src/checks/index.js";
import { createRepo } from "../support/repo.js";

function configFor(nestingThreshold, linesThreshold = 100) {
  return `too-many-lines-threshold = ${linesThreshold}\nexcessive-nesting-threshold = ${nestingThreshold}\n`;
}

async function check(source, configText) {
  const repo = createRepo();
  try {
    repo.write("clippy.toml", configText);
    repo.write("src/lib.rs", source);
    return await findSourceViolations(repo.root, ["src/lib.rs"]);
  } finally {
    repo.remove();
  }
}

test("counts function bodies and nested blocks against the threshold", async () => {
  const source = `fn f() {
    if a {
        while b {
            for c in d {
            }
        }
    }
}
`;
  const limited = await check(source, configFor(3));
  expect(limited).toEqual([
    {
      file: "src/lib.rs",
      line: 4,
      endLine: 5,
      rule: "excessive_nesting",
      message: "this block is too nested (4/3); do not add allow or expect",
    },
  ]);
  expect(await check(source, configFor(4))).toEqual([]);
});

test("counts modules, impls, and traits as nesting scopes", async () => {
  const source = `mod m {
    impl X {
        fn f() {
            if a {
                foo();
            }
        }
    }
}
trait T {
    fn g() {
        if b {
            bar();
        }
    }
}
`;
  const violations = await check(source, configFor(3));
  expect(violations.map((violation) => [violation.line, violation.message])).toEqual([
    [4, "this block is too nested (4/3); do not add allow or expect"],
  ]);
});

test("does not count match braces but counts block arms and unsafe blocks", async () => {
  const source = `fn f() {
    match x {
        1 => {
            if y {
                z();
            }
        }
        2 => y,
    }
    unsafe {
        if y {
            w();
        }
    }
}
`;
  const violations = await check(source, configFor(2));
  expect(violations.map((violation) => [violation.line, violation.message])).toEqual([
    [4, "this block is too nested (3/2); do not add allow or expect"],
    [11, "this block is too nested (3/2); do not add allow or expect"],
  ]);
});

test("ignores braces in strings, raw strings, macros, and macro definitions", async () => {
  const source = `fn f() {
    let s = "if x { { } }";
    let r = r#"fn fake() { if x { if y { } } }"#;
    foo! { if x { if y { if z { } } } }
    macro_rules! m {
        () => {
            if a { }
        };
    }
    if x {
    }
}
`;
  const violations = await check(source, configFor(1));
  expect(violations.map((violation) => [violation.line, violation.message])).toEqual([
    [10, "this block is too nested (2/1); do not add allow or expect"],
  ]);
});

test("prunes reports below the first violating block", async () => {
  const source = `fn f() {
    if a {
        if b {
            if c {
            }
        }
    }
    if d {
        if e {
            if g {
            }
        }
    }
}
`;
  const violations = await check(source, configFor(2));
  expect(violations.map((violation) => [violation.line, violation.message])).toEqual([
    [3, "this block is too nested (3/2); do not add allow or expect"],
    [9, "this block is too nested (3/2); do not add allow or expect"],
  ]);
});

test("threshold zero disables excessive_nesting", async () => {
  const source = `fn f() {
    if a {
        if b {
            if c {
            }
        }
    }
}
`;
  expect(await check(source, configFor(0))).toEqual([]);
});

test("tracks root-owned nesting and nested function depth inheritance", async () => {
  const rootSource = `const F: fn() = || {
    if a {
        if b {
            if c {
            }
        }
    }
};
`;
  const rootViolations = await check(rootSource, configFor(2));
  expect(rootViolations.map((violation) => [violation.line, violation.message])).toEqual([
    [3, "this block is too nested (3/2); do not add allow or expect"],
  ]);
  const nestedSource = `fn outer() {
    fn inner() {
        if a {
            if b {
                if c {
                }
            }
        }
    }
}
`;
  const nestedViolations = await check(nestedSource, configFor(3));
  expect(nestedViolations.map((violation) => [violation.line, violation.message])).toEqual([
    [4, "this block is too nested (4/3); do not add allow or expect"],
  ]);
});

test("honors allow and expect on statements", async () => {
  const source = `fn f() {
    #[allow(clippy::excessive_nesting)]
    if a {
        if b {
            if c {
            }
        }
    }
}
`;
  const violations = await check(source, configFor(2));
  expect(violations.filter((violation) => violation.rule === "excessive_nesting")).toEqual([]);
});
