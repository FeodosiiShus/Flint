import { expect, test } from "bun:test";
import { rmSync } from "node:fs";
import path from "node:path";
import { findSourceViolations } from "../../src/checks/index.js";
import { createRepo } from "../support/repo.js";

async function withRepo(files, callback) {
  const repo = createRepo();
  try {
    for (const [file, content] of Object.entries(files)) {
      repo.write(file, content);
    }
    return await callback(repo);
  } finally {
    repo.remove();
  }
}

test("uses the nearest clippy.toml with defaults for omitted keys", async () => {
  await withRepo(
    {
      "clippy.toml": "too-many-lines-threshold = 2\nexcessive-nesting-threshold = 3\n",
      "crates/git/clippy.toml": "too-many-lines-threshold = 5\nexcessive-nesting-threshold = 2\n",
      "crates/git/src/override.rs": "fn f() {\n    a();\n    b();\n    c();\n}\n",
      "crates/git/src/nested/deep.rs": "fn f() {\n    a();\n    b();\n    c();\n}\n",
      "src/root.rs": "fn f() {\n    a();\n    b();\n    c();\n}\n",
    },
    async (repo) => {
      const files = ["crates/git/src/override.rs", "crates/git/src/nested/deep.rs", "src/root.rs"];
      const violations = await findSourceViolations(repo.root, files);
      expect(violations.map((violation) => `${violation.file}:${violation.line}:${violation.rule}`)).toEqual([
        "src/root.rs:1:too_many_lines",
      ]);
    },
  );
});

test("uses Clippy defaults when clippy.toml omits threshold keys", async () => {
  const longBody = Array.from({ length: 101 }, () => "    x();").join("\n");
  await withRepo(
    {
      "clippy.toml": "allow-unwrap-in-tests = true\n",
      "src/long.rs": `fn long() {\n${longBody}\n}\n`,
      "src/nested.rs":
        "fn nested() {\n    if a {\n        if b {\n            if c {\n            }\n        }\n    }\n}\n",
    },
    async (repo) => {
      const violations = await findSourceViolations(repo.root, ["src/long.rs", "src/nested.rs"]);
      expect(
        violations.map((violation) => [violation.file, violation.rule, violation.line, violation.message]),
      ).toEqual([
        ["src/long.rs", "too_many_lines", 1, "this function has too many lines (101/100); do not add allow or expect"],
      ]);
    },
  );
});

test("fails visibly when clippy.toml is missing or malformed", async () => {
  await withRepo({ "src/lib.rs": "fn f() {}\n" }, async (repo) => {
    rmSync(path.join(repo.root, "clippy.toml"));
    await expect(findSourceViolations(repo.root, ["src/lib.rs"])).rejects.toThrow(/clippy\.toml not found/);
  });
  await withRepo({ "src/lib.rs": "fn f() {}\n" }, async (repo) => {
    repo.write("clippy.toml", "too-many-lines-threshold = [\n");
    await expect(findSourceViolations(repo.root, ["src/lib.rs"])).rejects.toThrow(/clippy\.toml/);
  });
  for (const invalid of [
    "too-many-lines-threshold = -1\n",
    'too-many-lines-threshold = "150"\n',
    "excessive-nesting-threshold = 1.5\n",
  ]) {
    await withRepo({ "clippy.toml": invalid, "src/lib.rs": "fn f() {}\n" }, async (repo) => {
      await expect(findSourceViolations(repo.root, ["src/lib.rs"])).rejects.toThrow(/expected a non-negative integer/);
    });
  }
});

test("fails visibly for missing, unreadable, and out-of-root source paths", async () => {
  await withRepo({ "src/lib.rs": "fn f() {}\n" }, async (repo) => {
    await expect(findSourceViolations(repo.root, ["src/missing.rs"])).rejects.toThrow(/cannot read/);
    await expect(findSourceViolations(repo.root, ["../outside.rs"])).rejects.toThrow(/outside the repository root/);
    await expect(findSourceViolations(repo.root, ["/tmp/other.rs"])).rejects.toThrow(/outside the repository root/);
  });
});

test("aggregates violations across files ordered by input file then line", async () => {
  await withRepo(
    {
      "clippy.toml": "too-many-lines-threshold = 1\nexcessive-nesting-threshold = 1\n",
      "src/a.rs": "fn a() {\n    x();\n    y();\n}\n",
      "src/b.rs": "fn b() {\n    if a {\n        if b {\n        }\n    }\n}\n",
    },
    async (repo) => {
      const violations = await findSourceViolations(repo.root, ["src/a.rs", "src/b.rs"]);
      expect(violations.map((violation) => `${violation.file}:${violation.line}:${violation.rule}`)).toEqual([
        "src/a.rs:1:too_many_lines",
        "src/b.rs:1:too_many_lines",
        "src/b.rs:2:excessive_nesting",
      ]);
    },
  );
});

test("treats tree-sitter ERROR nodes as parseable input rather than failures", async () => {
  await withRepo({ "src/broken.rs": "fn broken( {\n    let x = ;\n}\n" }, async (repo) => {
    const violations = await findSourceViolations(repo.root, ["src/broken.rs"]);
    expect(Array.isArray(violations)).toBe(true);
  });
});
