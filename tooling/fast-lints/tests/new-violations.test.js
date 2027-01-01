import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRepo } from "./support/repo.js";

const OLD = "fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n";
const NEW = "\nfn fresh(b: Option<u8>) -> u8 {\n    b.unwrap()\n}\n";

function finding(file, line, { code = "clippy::unwrap_used", level = "warning", endLine = line, expansion = null, message = "called `Option::unwrap()` on a `None` value" } = {}) {
  const span = { file_name: file, line_start: line, line_end: endLine, column_start: 5, is_primary: true, expansion };
  const rendered = `${level}: ${message}\n  --> ${file}:${line}:5\n`;
  return { reason: "compiler-message", message: { code: { code }, level, message, spans: [span], rendered } };
}

function inRepo(files, fn) {
  const repo = createRepo();
  try {
    for (const [file, content] of Object.entries(files)) {
      repo.write(file, content);
    }
    repo.commit();
    fn(repo, (messages, ...args) => {
      const input = messages.map((message) => (typeof message === "string" ? message : JSON.stringify(message)));
      const script = join(repo.root, "tooling/fast-lints/bin/new-violations.js");
      const { status, stdout, stderr } = spawnSync("node", [script, ...args], {
        cwd: repo.root,
        encoding: "utf8",
        input: `${input.join("\n")}\n`,
      });
      return { status, stdout, stderr };
    });
  } finally {
    repo.remove();
  }
}

test("fails for a finding on a changed line and ignores the old ones", () => {
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newViolations) => {
    const old = finding("crates/a/src/a.rs", 2);
    expect(newViolations([old])).toEqual({ status: 0, stdout: "", stderr: "" });
    repo.write("crates/a/src/a.rs", OLD + NEW);
    const { status, stderr } = newViolations([old, finding("crates/a/src/a.rs", 6)]);
    expect(status).toBe(1);
    expect(stderr).toContain("error: crates/a/src/a.rs:6: unwrap_used: called `Option::unwrap()`");
    expect(stderr).toContain("Handle the missing case");
    expect(stderr).not.toContain("a.rs:2:5");
    expect(stderr).toContain("1 finding of unwrap_used");
  });
});

test("compares with the given commit", () => {
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", OLD + NEW);
    repo.commit();
    const messages = [finding("crates/a/src/a.rs", 6)];
    expect(newViolations(messages, "HEAD").status).toBe(0);
    expect(newViolations(messages, "HEAD^1").status).toBe(1);
    const unknown = newViolations(messages, "no-such-commit");
    expect(unknown.status).toBe(1);
    expect(unknown.stderr).toContain("no-such-commit");
  });
});

test("names a finding once, although cargo reports it for the library and the program", () => {
  inRepo({}, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", OLD);
    const messages = [finding("crates/a/src/a.rs", 2), finding("crates/a/src/a.rs", 2)];
    expect(newViolations(messages).stderr.match(/a\.rs:2:5/g) ?? []).toHaveLength(1);
  });
});

test("finds a chain by any of its lines and a macro by the place that calls it", () => {
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", OLD + NEW);
    expect(newViolations([finding("crates/a/src/a.rs", 4, { endLine: 6 })]).status).toBe(1);
    const call = { file_name: "crates/a/src/a.rs", line_start: 6, line_end: 6, expansion: null };
    const inMacro = finding("crates/a/src/a.rs", 2, { expansion: { span: call } });
    expect(newViolations([inMacro]).status).toBe(1);
    const outside = finding("/registry/src/other/lib.rs", 2);
    expect(newViolations([outside]).status).toBe(0);
  });
});

test("a renamed file keeps its old findings", () => {
  inRepo({ "crates/a/src/a.rs": OLD.repeat(5) }, (repo, newViolations) => {
    repo.git("mv", "crates/a/src/a.rs", "crates/a/src/b.rs");
    expect(newViolations([finding("crates/a/src/b.rs", 2)]).status).toBe(0);
    repo.write("crates/a/src/b.rs", OLD.repeat(5) + NEW);
    expect(newViolations([finding("crates/a/src/b.rs", 18)]).status).toBe(1);
  });
});

test("passes on warnings that are not findings", () => {
  inRepo({}, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", OLD);
    const messages = [
      "Compiling a",
      { reason: "compiler-artifact" },
      finding("crates/a/src/a.rs", 1, { code: "clippy::type_complexity" }),
    ];
    const result = newViolations(messages);
    expect(result.status).toBe(0);
    expect(result.stderr).toBe("Compiling a\n");
  });
});

test("fails for a compiler error of level error", () => {
  inRepo({}, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", OLD);
    const error = finding("crates/a/src/a.rs", 1, { code: "E0308", level: "error", message: "mismatched types" });
    const result = newViolations([error]);
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("mismatched types");
  });
});

test("fails for broken JSON", () => {
  inRepo({}, (repo, newViolations) => {
    const result = newViolations(["{\"reason\": \"compiler-message\", \"message\": {"]);
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("unreadable JSON");
  });
});

function addItemRule(repo) {
  const path = join(repo.root, "tooling/fast-lints/src/code-rules.js");
  const text = readFileSync(path, "utf8");
  const entry =
    '  {\n    name: "cognitive_complexity",\n    tool: "clippy",\n    tests: true,\n    scope: "item",\n    fix: "Split the function.",\n  },\n';
  const marker = '  {\n    name: "disguised_indexing",';
  if (!text.includes(marker)) {
    throw new Error("code-rules.js marker not found");
  }
  writeFileSync(path, text.replace(marker, `${entry}${marker}`));
}

test("an item rule counts a changed body and a deleted line, a line rule does not", () => {
  const base = "fn f(a: Option<u8>) -> u8 {\n    let x = 1;\n    a.unwrap()\n}\n";
  inRepo({ "crates/a/src/a.rs": base }, (repo, newViolations) => {
    addItemRule(repo);
    const bodyChanged = "fn f(a: Option<u8>) -> u8 {\n    let x = 2;\n    a.unwrap()\n}\n";
    repo.write("crates/a/src/a.rs", bodyChanged);
    // cognitive_complexity names the function's first line, which did not change.
    expect(newViolations([finding("crates/a/src/a.rs", 1, { code: "clippy::cognitive_complexity" })]).status).toBe(1);
    expect(newViolations([finding("crates/a/src/a.rs", 3)]).status).toBe(0);
    expect(newViolations([finding("crates/a/src/a.rs", 2)]).status).toBe(1);
    const deletedLine = "fn f(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n";
    repo.write("crates/a/src/a.rs", deletedLine);
    expect(newViolations([finding("crates/a/src/a.rs", 1, { code: "clippy::cognitive_complexity" })]).status).toBe(1);
    expect(newViolations([finding("crates/a/src/a.rs", 2)]).status).toBe(0);
  });
});

test("an item rule sees a pub(crate) function in an impl, and a deletion after added lines", () => {
  const base =
    "impl A {\n    pub(crate) fn f(&self, a: Option<u8>) -> u8 {\n        let x = 1;\n        a.unwrap()\n    }\n    fn g(&self) {}\n}\n";
  inRepo({ "crates/a/src/a.rs": base }, (repo, newViolations) => {
    addItemRule(repo);
    const bodyChanged =
      "impl A {\n    pub(crate) fn f(&self, a: Option<u8>) -> u8 {\n        let x = 2;\n        a.unwrap()\n    }\n    fn g(&self) {}\n}\n";
    repo.write("crates/a/src/a.rs", bodyChanged);
    expect(newViolations([finding("crates/a/src/a.rs", 2, { code: "clippy::cognitive_complexity" })]).status).toBe(1);
    const addedAbove =
      "fn h() {\n    let a = 1;\n    let b = 2;\n}\n" +
      "impl A {\n    pub(crate) fn f(&self, a: Option<u8>) -> u8 {\n        a.unwrap()\n    }\n    fn g(&self) {}\n}\n";
    repo.write("crates/a/src/a.rs", addedAbove);
    expect(newViolations([finding("crates/a/src/a.rs", 6, { code: "clippy::cognitive_complexity" })]).status).toBe(1);
    repo.write("crates/a/src/a.rs", "fn h() {}\n" + base);
    expect(newViolations([finding("crates/a/src/a.rs", 3, { code: "clippy::cognitive_complexity" })]).status).toBe(0);
  });
});

test("deleting the blank line above an untouched item does not count as a change in it", () => {
  const base = "fn h() {}\n\n// note\nfn f(a: Option<u8>) -> u8 {\n    let x = 1;\n    a.unwrap()\n}\n";
  inRepo({ "crates/a/src/a.rs": base }, (repo, newViolations) => {
    addItemRule(repo);
    repo.write("crates/a/src/a.rs", "fn h() {}\n// note\nfn f(a: Option<u8>) -> u8 {\n    let x = 1;\n    a.unwrap()\n}\n");
    expect(newViolations([finding("crates/a/src/a.rs", 3, { code: "clippy::cognitive_complexity" })]).status).toBe(0);
    // Deleting a line inside the item still counts.
    repo.write("crates/a/src/a.rs", "fn h() {}\n\n// note\nfn f(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n");
    expect(newViolations([finding("crates/a/src/a.rs", 4, { code: "clippy::cognitive_complexity" })]).status).toBe(1);
    // Deleting both lines above the item (the blank line and // note, from the committed base) does not count.
    repo.write("crates/a/src/a.rs", "fn h() {}\nfn f(a: Option<u8>) -> u8 {\n    let x = 1;\n    a.unwrap()\n}\n");
    expect(newViolations([finding("crates/a/src/a.rs", 2, { code: "clippy::cognitive_complexity" })]).status).toBe(0);
    // Deleting two lines inside the item does.
    repo.write("crates/a/src/a.rs", "fn h() {}\n\n// note\nfn f(a: Option<u8>) -> u8 {\n}\n");
    expect(newViolations([finding("crates/a/src/a.rs", 4, { code: "clippy::cognitive_complexity" })]).status).toBe(1);
  });
});

test("the printed place is the macro call that is new", () => {
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", OLD + NEW);
    const call = { file_name: "crates/a/src/a.rs", line_start: 6, line_end: 6, expansion: null };
    const inMacro = finding("crates/a/src/a.rs", 2, { expansion: { span: call } });
    const { status, stderr } = newViolations([inMacro]);
    expect(status).toBe(1);
    expect(stderr).toContain("error: crates/a/src/a.rs:6: unwrap_used:");
  });
});

test("an item rule ignores an untouched item", () => {
  const base = "fn f(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\nfn g() {}\n";
  inRepo({ "crates/a/src/a.rs": base }, (repo, newViolations) => {
    addItemRule(repo);
    repo.write("crates/a/src/a.rs", base.replace("fn g() {}", "fn g() {\n    let y = 1;\n}"));
    expect(
      newViolations([finding("crates/a/src/a.rs", 1, { code: "clippy::cognitive_complexity" })]).status,
    ).toBe(0);
  });
});

test("the same finding under allow and expect is still reported", () => {
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newViolations) => {
    repo.write(
      "crates/a/src/a.rs",
      "#[allow(clippy::unwrap_used)]\n" + OLD + "#[expect(clippy::unwrap_used)]\n" + NEW.replace("\nfn fresh", "fn fresh"),
    );
    expect(newViolations([finding("crates/a/src/a.rs", 3)]).status).toBe(0);
    expect(newViolations([finding("crates/a/src/a.rs", 8)]).status).toBe(1);
  });
});

test("an untouched old item passes", () => {
  inRepo({ "crates/a/src/a.rs": OLD + NEW }, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", OLD + NEW + "\nfn other() {}\n");
    expect(newViolations([finding("crates/a/src/a.rs", 2)]).status).toBe(0);
    expect(newViolations([finding("crates/a/src/a.rs", 6)]).status).toBe(0);
  });
});

test("a finding in test code is skipped for a rule with tests false", () => {
  const source =
    "#[cfg(test)]\nmod tests {\n    fn t(a: Option<u8>) -> u8 {\n        a.unwrap()\n    }\n}\n";
  inRepo({ "crates/a/src/a.rs": "fn f() {}\n" }, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", source);
    expect(newViolations([finding("crates/a/src/a.rs", 4)]).status).toBe(0);
    repo.write("crates/a/tests/it.rs", "fn t(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n");
    expect(newViolations([finding("crates/a/tests/it.rs", 2)]).status).toBe(0);
    repo.write(
      "crates/a/src/lib.rs",
      "#[cfg(test)]\nmod t;\n",
    );
    repo.write("crates/a/src/t.rs", "pub fn t(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n");
    expect(newViolations([finding("crates/a/src/t.rs", 2)]).status).toBe(0);
    // The same line outside test code still fails.
    repo.write("crates/a/src/a.rs", "fn t(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n");
    expect(newViolations([finding("crates/a/src/a.rs", 2)]).status).toBe(1);
    // With tests: true in the list, the finding in test code fails there too.
    repo.write("crates/a/src/a.rs", source);
    const rulesPath = join(repo.root, "tooling/fast-lints/src/code-rules.js");
    writeFileSync(
      rulesPath,
      readFileSync(rulesPath, "utf8").replace('name: "unwrap_used",\n    tool: "clippy",\n    tests: false', 'name: "unwrap_used",\n    tool: "clippy",\n    tests: true'),
    );
    expect(newViolations([finding("crates/a/src/a.rs", 4)]).status).toBe(1);
  });
});

test("a new type over the limit in test code is an error", () => {
  const source =
    "#[cfg(test)]\nmod tests {\n    struct Many {\n        a: u8,\n        b: u8,\n        c: u8,\n        d: u8,\n        e: u8,\n        f: u8,\n        g: u8,\n        h: u8,\n        i: u8,\n        j: u8,\n        k: u8,\n    }\n}\n";
  inRepo({ "crates/a/src/a.rs": "fn f() {}\n" }, (repo, newViolations) => {
    repo.write("crates/a/src/a.rs", source);
    const fields = finding("crates/a/src/a.rs", 3, {
      code: "too_many_fields",
      message: "struct tests::Many has 11 fields, limit 10: group what belongs together into types of their own",
    });
    expect(newViolations([fields]).status).toBe(1);
    expect(newViolations([fields]).stderr).toContain("too_many_fields: struct tests::Many has 11 fields");

    const parameters = finding("crates/a/src/a.rs", 3, {
      code: "too_many_parameters",
      message: "function `f` has 4 parameters, limit 3: put values that belong together in a type of their own",
    });
    expect(newViolations([parameters]).status).toBe(1);
    expect(newViolations([parameters]).stderr).toContain("too_many_parameters: function `f` has 4 parameters");

    const methods = finding("crates/a/src/a.rs", 3, {
      code: "too_many_methods",
      message: "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
    });
    expect(newViolations([methods]).status).toBe(1);
    expect(newViolations([methods]).stderr).toContain("too_many_methods: type `Many` has 21 methods");
  });
});

test("a type that gains its 21st method in another file is an error", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  const baseDecl = "pub struct Many;\n";
  const implFile = (count) => `impl Many {\n${methods(count)}}\n`;
  inRepo(
    { "crates/a/src/decl.rs": baseDecl, "crates/a/src/impls.rs": implFile(20) },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/decl.rs", 1, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      // Untouched, the finding is old news.
      expect(newViolations([finding_]).status).toBe(0);
      // Adding the 21st method in the other file makes it new.
      repo.write("crates/a/src/impls.rs", implFile(21));
      const added = newViolations([finding_]);
      expect(added.status).toBe(1);
      expect(added.stderr).toContain("too_many_methods: type `Many` has 21 methods");
      // A change to a different type's impl in that file does not.
      repo.write("crates/a/src/impls.rs", implFile(20) + "\nstruct Other;\nimpl Other {\n    fn x(&self) {}\n}\n");
      expect(newViolations([finding_]).status).toBe(0);
    },
  );
});

test("the 21st method in a qualified impl in another file is an error", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  const implFile = (count) => `impl super::super::Many {\n${methods(count)}}\n`;
  inRepo(
    {
      "crates/a/src/lib.rs": "pub mod sub;\npub struct Many;\n",
      "crates/a/src/sub/mod.rs": "pub mod impls;\n",
      "crates/a/src/sub/impls.rs": implFile(20),
    },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/lib.rs", 2, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      expect(newViolations([finding_]).status).toBe(0);
      repo.write("crates/a/src/sub/impls.rs", implFile(21));
      expect(newViolations([finding_]).status).toBe(1);
    },
  );
});

test("a method added to a different module's same-named type is not this type's", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  const implFile = (path, count) => `impl ${path} {\n${methods(count)}}\n`;
  inRepo(
    {
      "crates/a/src/lib.rs": "pub mod x;\npub mod y;\n",
      "crates/a/src/x.rs": "pub struct Many;\n" + implFile("Many", 21),
      "crates/a/src/y.rs": "pub struct Many;\n" + implFile("Many", 20),
    },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/x.rs", 1, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      // Untouched, the finding is old news.
      expect(newViolations([finding_]).status).toBe(0);
      // The 21st method of y::Many does not make x::Many new.
      repo.write("crates/a/src/y.rs", "pub struct Many;\n" + implFile("Many", 21));
      expect(newViolations([finding_]).status).toBe(0);
      // The 22nd method of x::Many does.
      repo.write("crates/a/src/x.rs", "pub struct Many;\n" + implFile("Many", 22));
      expect(newViolations([finding_]).status).toBe(1);
    },
  );
});

test("a bare impl in a submodule whose same-named type is distinct does not count", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  const implFile = (count) => `impl Many {\n${methods(count)}}\n`;
  inRepo(
    {
      "crates/a/src/lib.rs": "pub mod sub;\npub struct Many;\n",
      "crates/a/src/sub/mod.rs": "pub mod impls;\npub struct Many;\n",
      "crates/a/src/sub/impls.rs": implFile(20),
    },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/sub/mod.rs", 2, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      // An impl in the impls submodule, with no Many of its own, stands for
      // nothing yet: the type at the crate root is not new.
      expect(newViolations([finding_]).status).toBe(0);
      // impls gets its own Many and a bare impl for it: that is still not
      // sub::Many, the type this finding names.
      repo.write("crates/a/src/sub/impls.rs", "pub struct Many;\n" + implFile(21));
      expect(newViolations([finding_]).status).toBe(0);
      // A bare impl in sub/mod.rs itself, for sub::Many, does count.
      repo.write(
        "crates/a/src/sub/mod.rs",
        "pub mod impls;\npub struct Many;\nimpl Many {\n" + methods(21) + "}\n",
      );
      expect(newViolations([finding_]).status).toBe(1);
    },
  );
});

test("a method added through an import counts for the imported type only", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  const implFile = (count) => `use crate::x::Many;\nimpl Many {\n${methods(count)}}\n`;
  inRepo(
    {
      "crates/a/src/lib.rs": "pub mod x;\npub mod y;\n",
      "crates/a/src/x.rs": "pub struct Many;\nimpl Many {\n" + methods(20) + "}\n",
      "crates/a/src/y.rs": implFile(20),
    },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/x.rs", 1, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      expect(newViolations([finding_]).status).toBe(0);
      // Writing the impl through the import still adds to x::Many, so it counts.
      repo.write("crates/a/src/y.rs", implFile(21));
      expect(newViolations([finding_]).status).toBe(1);
    },
  );
});

test("a same-named type in another crate does not make this one new", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  const implFile = (count) => `impl Many {\n${methods(count)}}\n`;
  inRepo(
    {
      "crates/a/src/decl.rs": "pub struct Many;\n",
      "crates/a/src/impls.rs": implFile(21),
      "crates/b/src/impls.rs": implFile(20),
    },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/decl.rs", 1, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      repo.write("crates/b/src/impls.rs", implFile(21));
      expect(newViolations([finding_]).status).toBe(0);
    },
  );
});

test("a crate with a lib path resolves impls by module, not by name", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  const implFile = (path, count) => `impl ${path} {\n${methods(count)}}\n`;
  inRepo(
    {
      "crates/a/Cargo.toml":
        '[package]\nname = "a"\n\n[lib]\npath = "src/a.rs"\n',
      "crates/a/src/a.rs": "pub mod x;\npub mod y;\n",
      "crates/a/src/x.rs": "pub struct Many;\n",
      "crates/a/src/y.rs": "pub struct Many;\nimpl Many {\n" + methods(20) + "}\n",
    },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/x.rs", 1, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      expect(newViolations([finding_]).status).toBe(0);
      // The 21st method of y::Many does not make x::Many new.
      repo.write("crates/a/src/y.rs", "pub struct Many;\nimpl Many {\n" + methods(21) + "}\n");
      expect(newViolations([finding_]).status).toBe(0);
      // A qualified impl for x::Many in y.rs does.
      repo.write("crates/a/src/y.rs", "pub struct Many;\n" + implFile("crate::x::Many", 21));
      expect(newViolations([finding_]).status).toBe(1);
      // And a bare impl for x::Many's own sibling file does too.
      repo.write("crates/a/src/x.rs", "pub struct Many;\n" + implFile("Many", 21));
      expect(newViolations([finding_]).status).toBe(1);
    },
  );
});

test("an import in one module does not count a bare impl in a sibling module", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  inRepo(
    {
      "crates/a/src/lib.rs": "pub mod x;\npub mod y;\n",
      "crates/a/src/x.rs": "pub struct Many;\n",
      "crates/a/src/y.rs":
        "use crate::x::Many;\npub struct Other;\nmod inner {\n    pub struct Many;\n    impl Many {\n" +
        methods(20) +
        "    }\n}\n",
    },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/x.rs", 1, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      expect(newViolations([finding_]).status).toBe(0);
      repo.write(
        "crates/a/src/y.rs",
        "use crate::x::Many;\npub struct Other;\nmod inner {\n    pub struct Many;\n    impl Many {\n" +
          methods(21) +
          "    }\n}\n",
      );
      expect(newViolations([finding_]).status).toBe(0);
    },
  );
});

test("a bin-only module of a lib and bin crate resolves through the bin root", () => {
  const methods = (count) =>
    Array.from({ length: count }, (_, index) => `    fn m${String(index + 1).padStart(2, "0")}(&self) {}\n`).join("");
  const implFile = (count) => `impl Many {\n${methods(count)}}\n`;
  inRepo(
    {
      "crates/a/Cargo.toml":
        '[package]\nname = "a"\n\n[lib]\npath = "src/a.rs"\n\n[[bin]]\nname = "a-bin"\npath = "src/main.rs"\n',
      "crates/a/src/a.rs": "pub struct Many;\n",
      "crates/a/src/main.rs": "mod completions;\n",
      "crates/a/src/completions.rs": "pub struct Many;\n" + implFile(20),
    },
    (repo, newViolations) => {
      const finding_ = finding("crates/a/src/completions.rs", 1, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      expect(newViolations([finding_]).status).toBe(0);
      // The 21st method of the bin root's own Many counts, even though a
      // second Many stands in the lib root: module resolution, not the name,
      // decides, so the unique-name fallback must not be what finds it.
      repo.write("crates/a/src/completions.rs", "pub struct Many;\n" + implFile(21));
      expect(newViolations([finding_]).status).toBe(1);
      // And the lib root's Many is untouched by it.
      const libFinding = finding("crates/a/src/a.rs", 1, {
        code: "too_many_methods",
        message:
          "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns",
      });
      expect(newViolations([libFinding]).status).toBe(0);
    },
  );
});

test("rule-arguments prints the force-warn arguments of the list", () => {
  inRepo({}, (repo) => {
    const clippy = spawnSync("node", [join(repo.root, "tooling/fast-lints/bin/rule-arguments.js"), "clippy"], {
      cwd: repo.root,
      encoding: "utf8",
    });
    expect(clippy.status).toBe(0);
    expect(clippy.stdout).toContain("--force-warn=clippy::unwrap_used");
    expect(clippy.stdout).not.toContain("disguised_indexing");
    const dylint = spawnSync("node", [join(repo.root, "tooling/fast-lints/bin/rule-arguments.js"), "dylint"], {
      cwd: repo.root,
      encoding: "utf8",
    });
    expect(dylint.stdout).toContain("--force-warn disguised_indexing");
    const bad = spawnSync("node", [join(repo.root, "tooling/fast-lints/bin/rule-arguments.js"), "nope"], {
      cwd: repo.root,
      encoding: "utf8",
    });
    expect(bad.status).not.toBe(0);
  });
});
