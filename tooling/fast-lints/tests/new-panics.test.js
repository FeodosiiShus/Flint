import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { createRepo } from "./support/repo.js";

const OLD = "fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n";
const NEW = "\nfn fresh(b: Option<u8>) -> u8 {\n    b.unwrap()\n}\n";

function finding(file, line, { code = "clippy::unwrap_used", level = "warning", endLine = line, expansion = null } = {}) {
  const span = { file_name: file, line_start: line, line_end: endLine, column_start: 5, is_primary: true, expansion };
  const rendered = `${level}: found ${code}\n  --> ${file}:${line}:5\n`;
  return { reason: "compiler-message", message: { code: { code }, level, spans: [span], rendered } };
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
      const script = join(repo.root, "tooling/fast-lints/bin/new-panics.js");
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
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newPanics) => {
    const old = finding("crates/a/src/a.rs", 2);
    expect(newPanics([old])).toEqual({ status: 0, stdout: "", stderr: "" });
    repo.write("crates/a/src/a.rs", OLD + NEW);
    const { status, stderr } = newPanics([old, finding("crates/a/src/a.rs", 6)]);
    expect(status).toBe(1);
    expect(stderr).toContain("error: found clippy::unwrap_used\n  --> crates/a/src/a.rs:6:5");
    expect(stderr).not.toContain("a.rs:2:5");
  });
});

test("compares with the given commit", () => {
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newPanics) => {
    repo.write("crates/a/src/a.rs", OLD + NEW);
    repo.commit();
    const messages = [finding("crates/a/src/a.rs", 6)];
    expect(newPanics(messages, "HEAD").status).toBe(0);
    expect(newPanics(messages, "HEAD^1").status).toBe(1);
    const unknown = newPanics(messages, "no-such-commit");
    expect(unknown.status).toBe(1);
    expect(unknown.stderr).toContain("no-such-commit");
  });
});

test("names a finding once, although cargo reports it for the library and the program", () => {
  inRepo({}, (repo, newPanics) => {
    repo.write("crates/a/src/a.rs", OLD);
    const messages = [finding("crates/a/src/a.rs", 2), finding("crates/a/src/a.rs", 2)];
    expect(newPanics(messages).stderr.match(/a\.rs:2:5/g)).toHaveLength(1);
  });
});

test("finds a chain by any of its lines and a macro by the place that calls it", () => {
  inRepo({ "crates/a/src/a.rs": OLD }, (repo, newPanics) => {
    repo.write("crates/a/src/a.rs", OLD + NEW);
    expect(newPanics([finding("crates/a/src/a.rs", 4, { endLine: 6 })]).status).toBe(1);
    const call = { file_name: "crates/a/src/a.rs", line_start: 6, line_end: 6, expansion: null };
    const inMacro = finding("crates/a/src/a.rs", 2, { expansion: { span: call } });
    expect(newPanics([inMacro]).status).toBe(1);
    const outside = finding("/registry/src/other/lib.rs", 2);
    expect(newPanics([outside]).status).toBe(0);
  });
});

test("a renamed file keeps its old findings", () => {
  inRepo({ "crates/a/src/a.rs": OLD.repeat(5) }, (repo, newPanics) => {
    repo.git("mv", "crates/a/src/a.rs", "crates/a/src/b.rs");
    expect(newPanics([finding("crates/a/src/b.rs", 2)]).status).toBe(0);
    repo.write("crates/a/src/b.rs", OLD.repeat(5) + NEW);
    expect(newPanics([finding("crates/a/src/b.rs", 18)]).status).toBe(1);
  });
});

test("passes on errors and leaves other warnings out", () => {
  inRepo({}, (repo, newPanics) => {
    repo.write("crates/a/src/a.rs", OLD);
    const messages = [
      "Compiling a",
      { reason: "compiler-artifact" },
      finding("crates/a/src/a.rs", 1, { code: "E0308", level: "error" }),
      finding("crates/a/src/a.rs", 1, { code: "clippy::type_complexity" }),
    ];
    const { status, stderr } = newPanics(messages);
    expect(status).toBe(0);
    expect(stderr).toBe("Compiling a\nerror: found E0308\n  --> crates/a/src/a.rs:1:5\n");
  });
});
