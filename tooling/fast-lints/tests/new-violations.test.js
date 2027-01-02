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
        env: { ...process.env },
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

test("an item rule counts a changed body and a deleted line, a line rule does not", () => {
  const base = "fn f(a: Option<u8>) -> u8 {\n    let x = 1;\n    a.unwrap()\n}\n";
  inRepo({ "crates/a/src/a.rs": base }, (repo, newViolations) => {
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

test("raising an existing cognitive complexity limit attribute fails", () => {
  inRepo(
    { "crates/a/src/a.rs": '#[clippy::cognitive_complexity = "8"]\npub fn fresh() {}\n' },
    (repo, newViolations) => {
      repo.write(
        "crates/a/src/a.rs",
        '#[clippy::cognitive_complexity = "100"]\npub fn fresh() {}\n',
      );
      const result = newViolations([]);
      expect(result.status).toBe(1);
      expect(result.stderr).toContain("error: crates/a/src/a.rs:1: new_exemption:");
      expect(result.stderr).toContain("cognitive_complexity");
    },
  );
});

test("a new cognitive complexity limit attribute fails, and a comment or string does not", () => {
  inRepo({ "crates/a/src/a.rs": "pub fn old() {}\n" }, (repo, newViolations) => {
    repo.write(
      "crates/a/src/a.rs",
      '#[clippy::cognitive_complexity = "100"]\npub fn fresh() {}\n',
    );
    const result = newViolations([]);
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("error: crates/a/src/a.rs:1: new_exemption:");
    expect(result.stderr).toContain("cognitive_complexity");
    repo.write(
      "crates/a/src/a.rs",
      'pub fn old() {}\n// #[clippy::cognitive_complexity = "100"]\npub fn fresh() {}\n',
    );
    expect(newViolations([]).status).toBe(0);
    repo.write(
      "crates/a/src/a.rs",
      'let words = "#[clippy::cognitive_complexity = \\"100\\"]";\npub fn fresh() {}\n',
    );
    expect(newViolations([]).status).toBe(0);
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
    "#[cfg(test)]\nmod tests {\n    fn t(a: Option<u8>) -> u8 {\n        &a[1..]\n    }\n}\n";
  inRepo({ "crates/a/src/a.rs": "fn f() {}\n" }, (repo, newViolations) => {
    const slice = (file, line) => finding(file, line, { code: "clippy::string_slice", message: "indexing into a string" });
    repo.write("crates/a/src/a.rs", source);
    expect(newViolations([slice("crates/a/src/a.rs", 4)]).status).toBe(0);
    repo.write("crates/a/tests/it.rs", "fn t(a: Option<u8>) -> u8 {\n    &a[1..]\n}\n");
    expect(newViolations([slice("crates/a/tests/it.rs", 2)]).status).toBe(0);
    repo.write(
      "crates/a/src/lib.rs",
      "#[cfg(test)]\nmod t;\n",
    );
    repo.write("crates/a/src/t.rs", "pub fn t(a: Option<u8>) -> u8 {\n    &a[1..]\n}\n");
    expect(newViolations([slice("crates/a/src/t.rs", 2)]).status).toBe(0);
    // The same line outside test code still fails.
    repo.write("crates/a/src/a.rs", "fn t(a: Option<u8>) -> u8 {\n    &a[1..]\n}\n");
    expect(newViolations([slice("crates/a/src/a.rs", 2)]).status).toBe(1);
    // With tests: true in the list, the finding in test code fails there too.
    repo.write("crates/a/src/a.rs", source);
    const rulesPath = join(repo.root, "tooling/fast-lints/src/code-rules.js");
    writeFileSync(
      rulesPath,
      readFileSync(rulesPath, "utf8").replace('name: "string_slice",\n    tool: "clippy",\n    tests: false', 'name: "string_slice",\n    tool: "clippy",\n    tests: true'),
    );
    expect(newViolations([slice("crates/a/src/a.rs", 4)]).status).toBe(1);
  });
});

test("what the workspace denies fails in test code too, because a forced warning denies nothing", () => {
  inRepo({ "crates/a/src/a.rs": "fn f() {}\n" }, (repo, newViolations) => {
    for (const code of ["clippy::unwrap_used", "clippy::todo"]) {
      repo.write("crates/a/tests/it.rs", "fn helper() {\n    todo!()\n}\n");
      expect(newViolations([finding("crates/a/tests/it.rs", 2, { code })]).status).toBe(1);
    }
  });
});

test("reads the paths of a workspace of its own from its folder", () => {
  inRepo({ "tooling/own/src/a.rs": OLD }, (repo, newViolations) => {
    repo.write("tooling/own/src/a.rs", OLD + NEW);
    const inside = [finding("src/a.rs", 6)];
    expect(newViolations(inside).status).toBe(0);
    process.env.COMPILER_ROOT = "tooling/own";
    try {
      expect(newViolations(inside).stderr).toContain("error: tooling/own/src/a.rs:6: unwrap_used");
    } finally {
      delete process.env.COMPILER_ROOT;
    }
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

    const methods = methodsFinding("crates/a/src/a.rs", 3, [
      label("crates/a/src/a.rs", 3, 12, 16),
    ]);
    expect(newViolations([methods]).status).toBe(1);
    expect(newViolations([methods]).stderr).toContain("too_many_methods: type `Many` has 21 methods");
  });
});

test("a lost_error finding fails on a new line outside tests and is skipped in test code", () => {
  const lost = (file, line) =>
    finding(file, line, {
      code: "lost_error",
      message: "this error is thrown away by `.ok()`: propagate it with `?` or log it with `.log_err()`",
    });
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newViolations) => {
    expect(newViolations([lost("crates/a/src/a.rs", 2)]).status).toBe(0);
    repo.write("crates/a/src/a.rs", OLD + "fn fresh(r: Result<u8, std::io::Error>) {\n    r.ok();\n}\n");
    const fresh = newViolations([lost("crates/a/src/a.rs", 5)]);
    expect(fresh.status).toBe(1);
    expect(fresh.stderr).toContain("error: crates/a/src/a.rs:5: lost_error:");
    expect(fresh.stderr).toContain("Propagate the error with");
    const source =
      "#[cfg(test)]\nmod tests {\n    fn t(r: Result<u8, std::io::Error>) {\n        r.ok();\n    }\n}\n";
    repo.write("crates/a/src/a.rs", source);
    expect(newViolations([lost("crates/a/src/a.rs", 4)]).status).toBe(0);
    repo.write("crates/a/tests/it.rs", "fn t(r: Result<u8, std::io::Error>) {\n    r.ok();\n}\n");
    expect(newViolations([lost("crates/a/tests/it.rs", 2)]).status).toBe(0);
  });
});

test("a fixed_wait_in_test finding fails on a new line, also in test code", () => {
  const fixedWait = (file, line) =>
    finding(file, line, {
      code: "fixed_wait_in_test",
      message: "a test waits for a fixed time instead of for the end of the work",
    });
  const oldTest = "#[test]\nfn old() {\n    std::thread::sleep(std::time::Duration::from_millis(1));\n}\n";
  const freshTest =
    "#[test]\nfn fresh() {\n    std::thread::sleep(std::time::Duration::from_millis(1));\n}\n";
  inRepo({ "crates/a/src/a.rs": oldTest }, (repo, newViolations) => {
    expect(newViolations([fixedWait("crates/a/src/a.rs", 3)]).status).toBe(0);
    repo.write("crates/a/src/a.rs", oldTest + freshTest);
    const fresh = newViolations([fixedWait("crates/a/src/a.rs", 7)]);
    expect(fresh.status).toBe(1);
    expect(fresh.stderr).toContain("error: crates/a/src/a.rs:7: fixed_wait_in_test:");
    expect(fresh.stderr).toContain("Wait for the end itself");
  });
});

test("an update_inside_own_update finding fails on a new line, also in test code", () => {
  const own = (file, line) =>
    finding(file, line, {
      code: "update_inside_own_update",
      message: "`update` on the same entity inside its own `update` closure panics: use the `this` and inner `cx` the closure is given instead",
    });
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newViolations) => {
    expect(newViolations([own("crates/a/src/a.rs", 2)]).status).toBe(0);
    repo.write("crates/a/src/a.rs", OLD + NEW);
    const fresh = newViolations([own("crates/a/src/a.rs", 6)]);
    expect(fresh.status).toBe(1);
    expect(fresh.stderr).toContain("error: crates/a/src/a.rs:6: update_inside_own_update:");
    expect(fresh.stderr).toContain("inner `cx`");
    const source =
      "#[cfg(test)]\nmod tests {\n    fn t() {\n        entity.update(cx, |_, cx| entity.update(cx, |_, _| {}));\n    }\n}\n";
    repo.write("crates/a/src/a.rs", source);
    expect(newViolations([own("crates/a/src/a.rs", 4)]).status).toBe(1);
  });
});

function methodName(index) {
  return `m${String(index + 1).padStart(2, "0")}`;
}

function methodLine(index) {
  return `    fn ${methodName(index)}(&self) {}\n`;
}

function methodsText(count) {
  return Array.from({ length: count }, (_, index) => methodLine(index)).join("");
}

function label(file, line, columnStart, columnEnd) {
  return {
    file_name: file,
    line_start: line,
    line_end: line,
    column_start: columnStart,
    column_end: columnEnd,
    is_primary: false,
    label: "method",
    expansion: null,
  };
}

function methodsFinding(declFile, declLine, labels) {
  const message =
    "type `Many` has 21 methods, limit 20: move state and its methods into a type of its own that `self` owns";
  const primary = {
    file_name: declFile,
    line_start: declLine,
    line_end: declLine,
    column_start: 8,
    column_end: 12,
    is_primary: true,
    label: null,
    expansion: null,
  };
  const spans = [primary, ...labels];
  return {
    reason: "compiler-message",
    message: {
      code: { code: "too_many_methods" },
      level: "warning",
      message,
      spans,
      rendered: `warning: ${message}\n  --> ${declFile}:${declLine}:8\n`,
    },
  };
}

test("a type that gains its 21st method in another file is an error, by its labelled spans", () => {
  const declFile = "crates/a/src/decl.rs";
  const implsFile = "crates/a/src/impls.rs";
  const implText = (count) => `impl Many {\n${methodsText(count)}}\n`;
  inRepo({ [declFile]: "pub struct Many;\n", [implsFile]: implText(20) }, (repo, newViolations) => {
    // m01..m20 stand at lines 2..21 of impls.rs, m21 at line 22 once added.
    const labels = Array.from({ length: 20 }, (_, index) => label(implsFile, index + 2, 8, 11));
    const before = methodsFinding(declFile, 1, labels);
    expect(newViolations([before]).status).toBe(0);

    repo.write(implsFile, implText(21));
    const addedLabels = [...labels, label(implsFile, 22, 8, 11)];
    const added = newViolations([methodsFinding(declFile, 1, addedLabels)]);
    expect(added.status).toBe(1);
    expect(added.stderr).toContain("too_many_methods: type `Many` has 21 methods");

  });
});

test("editing the body or signature of an existing method does not make too_many_methods new", () => {
  const file = "crates/a/src/a.rs";
  const base = "pub struct Many;\nimpl Many {\n" + methodsText(21) + "}\n";
  inRepo({ [file]: base }, (repo, newViolations) => {
    const labels = Array.from({ length: 21 }, (_, index) => label(file, index + 3, 8, 11));
    const finding_ = methodsFinding(file, 1, labels);
    expect(newViolations([finding_]).status).toBe(0);
    // Body of m01 changed: its `fn` line is untouched, so nothing is new.
    repo.write(file, base.replace("fn m01(&self) {}", "fn m01(&self) { let _x = 1; }"));
    expect(newViolations([finding_]).status).toBe(0);
    // Signature of m02 changed: the line changes and a removed line names m02.
    repo.write(file, base.replace("fn m02(&self) {}", "fn m02(&self, _extra: u8) {}"));
    expect(newViolations([finding_]).status).toBe(0);
  });
});

test("moving a method within its file does not make too_many_methods new", () => {
  const file = "crates/a/src/a.rs";
  const lines = Array.from({ length: 21 }, (_, index) => methodLine(index));
  const base = "pub struct Many;\nimpl Many {\n" + lines.join("") + "}\n";
  inRepo({ [file]: base }, (repo, newViolations) => {
    // m21 moves from the last line to the first: its line is new, but a removed line names it.
    const moved = [lines[20], ...lines.slice(0, 20)];
    repo.write(file, "pub struct Many;\nimpl Many {\n" + moved.join("") + "}\n");
    const labels = Array.from({ length: 21 }, (_, index) => label(file, index + 3, 8, 11));
    expect(newViolations([methodsFinding(file, 1, labels)]).status).toBe(0);
  });
});

test("a new field does not make too_many_methods new, and a new type with 21 methods is", () => {
  const file = "crates/a/src/a.rs";
  const base = "pub struct Many;\nimpl Many {\n" + methodsText(21) + "}\n";
  inRepo({ [file]: base }, (repo, newViolations) => {
    const labels = Array.from({ length: 21 }, (_, index) => label(file, index + 3, 8, 11));
    const finding_ = methodsFinding(file, 1, labels);
    // Only the type gains a field: the declaration item changes, but no method was added.
    repo.write(file, base.replace("pub struct Many;", "pub struct Many {\n    x: u8,\n}"));
    expect(newViolations([methodsFinding(file, 1, labels.map((span) => ({ ...span, line_start: span.line_start + 2, line_end: span.line_end + 2 })))]).status).toBe(0);
    void finding_;
  });
  inRepo({ [file]: "fn f() {}\n" }, (repo, newViolations) => {
    repo.write(file, "pub struct Many;\nimpl Many {\n" + methodsText(21) + "}\n");
    const labels = Array.from({ length: 21 }, (_, index) => label(file, index + 3, 8, 11));
    expect(newViolations([methodsFinding(file, 1, labels)]).status).toBe(1);
  });
});

test("a removed fn of the same name in another type or file does not hide a new method", () => {
  const file = "crates/a/src/a.rs";
  const otherFile = "crates/a/src/other.rs";
  const base = "pub struct Many;\nimpl Many {\n" + methodsText(20) + "}\n";
  const otherBase = "pub struct Other;\nimpl Other {\n    fn m21(&self) {}\n}\n";
  inRepo({ [file]: base, [otherFile]: otherBase }, (repo, newViolations) => {
    // m21 is added to Many while Other loses its own fn m21 in the same change.
    repo.write(file, "pub struct Many;\nimpl Many {\n" + methodsText(21) + "}\n");
    repo.write(otherFile, "pub struct Other;\nimpl Other {\n}\n");
    const labels = Array.from({ length: 21 }, (_, index) => label(file, index + 3, 8, 11));
    expect(newViolations([methodsFinding(file, 1, labels)]).status).toBe(1);
  });
});

test("removing a method of another type in the same file does not hide a new method", () => {
  const file = "crates/a/src/a.rs";
  const base =
    "pub struct Many;\nimpl Many {\n" + methodsText(20) + "}\npub struct Other;\nimpl Other {\n    fn m21(&self) {}\n}\n";
  inRepo({ [file]: base }, (repo, newViolations) => {
    // m21 is added to Many while Other loses its own fn m21 (different name: added1) in the same change.
    repo.write(
      file,
      "pub struct Many;\nimpl Many {\n" + methodsText(21) + "}\npub struct Other;\nimpl Other {\n}\n",
    );
    const labels = Array.from({ length: 21 }, (_, index) => label(file, index + 3, 8, 11));
    expect(newViolations([methodsFinding(file, 1, labels)]).status).toBe(1);
  });
});

test("adding a method to a second impl of the same type while removing one from the first is new", () => {
  const file = "crates/a/src/a.rs";
  const first = Array.from({ length: 11 }, (_, index) => methodLine(index)).join("");
  const secondBase = Array.from({ length: 9 }, (_, index) => methodLine(index + 11)).join("");
  const secondNew = Array.from({ length: 10 }, (_, index) => methodLine(index + 11)).join("");
  const base = "pub struct Many;\nimpl Many {\n" + first + "}\nimpl Many {\n" + secondBase + "}\n";
  inRepo({ [file]: base }, (repo, newViolations) => {
    // Remove m01 from the first block, add m21 to the second: the labels of the second block are new.
    const firstNew = Array.from({ length: 10 }, (_, index) => methodLine(index + 1)).join("");
    repo.write(file, "pub struct Many;\nimpl Many {\n" + firstNew + "}\nimpl Many {\n" + secondNew + "}\n");
    const labels = [
      ...Array.from({ length: 10 }, (_, index) => label(file, index + 3, 8, 11)),
      ...Array.from({ length: 10 }, (_, index) => label(file, index + 15, 8, 11)),
    ];
    expect(newViolations([methodsFinding(file, 1, labels)]).status).toBe(1);
  });
});

test("editing a signature and adding a method in the same block makes too_many_methods new", () => {
  const file = "crates/a/src/a.rs";
  const base = "pub struct Many;\nimpl Many {\n" + methodsText(20) + "}\n";
  inRepo({ [file]: base }, (repo, newViolations) => {
    // m01's signature is edited (its removed line is m01's own) and m21 is added:
    // the edited method must not excuse the genuinely new one.
    const edited = base.replace("fn m01(&self) {}", "fn m01(&self, _extra: u8) {}");
    repo.write(file, edited.replace("fn m20(&self) {}\n", "fn m20(&self) {}\n    fn m21(&self) {}\n"));
    const labels = Array.from({ length: 21 }, (_, index) => label(file, index + 3, 8, 11));
    expect(newViolations([methodsFinding(file, 1, labels)]).status).toBe(1);
    // The edited signature alone, without m21, is still not new.
    repo.write(file, edited);
    const without = Array.from({ length: 20 }, (_, index) => label(file, index + 3, 8, 11));
    expect(newViolations([methodsFinding(file, 1, without)]).status).toBe(0);
  });
});

test("moving a method and adding one in the same block makes too_many_methods new", () => {
  const file = "crates/a/src/a.rs";
  const lines = Array.from({ length: 20 }, (_, index) => methodLine(index));
  const base = "pub struct Many;\nimpl Many {\n" + lines.join("") + "}\n";
  inRepo({ [file]: base }, (repo, newViolations) => {
    // m01 moves to the end and m21 is added after it: the move's removed line
    // must not excuse m21.
    const moved = [...lines.slice(1), lines[0], "    fn m21(&self) {}\n"];
    repo.write(file, "pub struct Many;\nimpl Many {\n" + moved.join("") + "}\n");
    const labels = Array.from({ length: 21 }, (_, index) => label(file, index + 3, 8, 11));
    expect(newViolations([methodsFinding(file, 1, labels)]).status).toBe(1);
    // The move alone, without m21, is still not new.
    repo.write(file, "pub struct Many;\nimpl Many {\n" + [...lines.slice(1), lines[0]].join("") + "}\n");
    const without = Array.from({ length: 20 }, (_, index) => label(file, index + 3, 8, 11));
    expect(newViolations([methodsFinding(file, 1, without)]).status).toBe(0);
  });
});

test("renaming a method of an over-limit type does not make too_many_methods new", () => {
  const file = "crates/a/src/a.rs";
  const base = "pub struct Many;\nimpl Many {\n" + methodsText(21) + "}\n";
  inRepo({ [file]: base }, (repo, newViolations) => {
    // m21 renamed to renamed: the new name's line is added, the removed line names m21.
    repo.write(file, base.replace("fn m21(&self) {}", "fn renamed(&self) {}"));
    const labels = Array.from({ length: 20 }, (_, index) => label(file, index + 3, 8, 11));
    labels.push(label(file, 23, 8, 16));
    expect(newViolations([methodsFinding(file, 1, labels)]).status).toBe(0);
  });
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
