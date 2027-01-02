import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { withOnlyGit } from "./support/environment.js";
import { createRepo } from "./support/repo.js";

const SCRIPT = fileURLToPath(new URL("../bin/check.js", import.meta.url));

function runCheck(cwd, script = join(cwd, "tooling/fast-lints/bin/check.js"), env = process.env, args = []) {
  const result = spawnSync(process.execPath, ["--no-install", script, ...args], {
    cwd,
    env,
    encoding: "utf8",
    input: "",
  });
  return { status: result.status, stdout: result.stdout ?? "", stderr: result.stderr ?? "" };
}

test("clean checkout is silent", () => {
  const repo = createRepo();
  try {
    expect(runCheck(repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
  } finally {
    repo.remove();
  }
});

test("clean changed file is silent", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {\n    let value = 1;\n}\n");
    expect(runCheck(repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
  } finally {
    repo.remove();
  }
});

test("formatting diff fails", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {\n    let value = 1;\n}\n");
    repo.commit();
    repo.write("crates/lib.rs", "fn main() { let value=1; }\n");
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain("crates/lib.rs");
  } finally {
    repo.remove();
  }
});

test("dbg macro fails", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {\n    dbg!(1);\n}\n");
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain("crates/lib.rs");
  } finally {
    repo.remove();
  }
});

test("mod.rs fails", () => {
  const repo = createRepo();
  try {
    repo.write("crates/mod.rs", "fn main() {}\n");
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain("crates/mod.rs");
  } finally {
    repo.remove();
  }
});

test("new unwrap fails", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {\n    let value: Option<u8> = None;\n    value.unwrap();\n}\n");
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain("crates/lib.rs");
  } finally {
    repo.remove();
  }
});

test("unwrap on an unchanged committed line is ignored", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n");
    repo.commit();
    repo.write(
      "crates/lib.rs",
      "fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n\nfn fresh(b: Option<u8>) -> u8 {\n    b.unwrap()\n}\n",
    );
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain("crates/lib.rs:6");
    expect(result.stderr).not.toContain("crates/lib.rs:2");
  } finally {
    repo.remove();
  }
});

test("an old attribute doesn't hide a new unwrap", () => {
  const repo = createRepo();
  try {
    const attribute = '#[expect(clippy::unwrap_used, reason = "Has to return an error")]\n';
    repo.write("crates/lib.rs", `${attribute}fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n`);
    repo.commit();
    repo.write("crates/lib.rs", `${attribute}fn old(a: Option<u8>) -> u8 {\n    a.unwrap();\n    a.unwrap()\n}\n`);
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("crates/lib.rs:3");
    expect(result.stderr).not.toContain("crates/lib.rs:4");
  } finally {
    repo.remove();
  }
});

test("an attribute for a limit may move, but no new one may appear", () => {
  const attribute = '#[expect(clippy::too_many_lines, reason = "Older than the limit")]\n';
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", `${attribute}fn old() {}\n`);
    repo.commit();
    repo.write("crates/lib.rs", "mod old;\n");
    repo.write("crates/old.rs", `${attribute}fn old() {}\n`);
    expect(runCheck(repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
    repo.write("crates/old.rs", `${attribute}fn old() {}\n\n${attribute}fn fresh() {}\n`);
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("new_exemption");
  } finally {
    repo.remove();
  }
});

test("a new clippy.toml that switches off a tool fails, an old one does not", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {}\n");
    repo.write("clippy.toml", "allow-unwrap-in-tests = true\n");
    repo.commit();
    // The committed root clippy.toml is old code: no complaint.
    expect(runCheck(repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
    repo.write("crates/example/clippy.toml", "allow-panic-in-tests = true\n");
    repo.write("crates/lib.rs", "fn main() {}\n\nfn other() {}\n");
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("crates/example/clippy.toml");
    expect(result.stderr).toContain("new_exemption");
  } finally {
    repo.remove();
  }
});

test("a committed new clippy.toml fails against its base commit, as in CI", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {}\n");
    repo.commit();
    repo.write("crates/example/clippy.toml", "allow-panic-in-tests = true\n");
    repo.write("crates/lib.rs", "fn main() {}\n\nfn other() {}\n");
    repo.commit();
    const result = runCheck(repo.root, undefined, undefined, ["HEAD^1"]);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("crates/example/clippy.toml");
    expect(result.stderr).toContain("new_exemption");
  } finally {
    repo.remove();
  }
});

test("a moved exemption passes through the hook, an exchanged one is blocked", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", '#[expect(clippy::too_many_lines, reason = "Older than the limit")]\nfn old() {}\n');
    repo.commit();
    repo.write("crates/lib.rs", "mod old;\n");
    repo.write("crates/old.rs", '#[expect(clippy::too_many_lines, reason = "Older than the limit")]\nfn old() {}\n');
    expect(runCheck(repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
    repo.write("crates/old.rs", '#[allow(clippy::type_complexity)]\nfn old() {}\n');
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("new_exemption");
  } finally {
    repo.remove();
  }
});

test("compares with the given commit, and then no linter may be missing", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n");
    repo.commit();
    expect(runCheck(repo.root).status).toBe(0);
    const result = runCheck(repo.root, undefined, undefined, ["HEAD^1"]);
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("crates/lib.rs:2");
    withOnlyGit((env) => expect(runCheck(repo.root, undefined, env, ["HEAD^1"]).status).toBe(2));
    expect(runCheck(repo.root, undefined, undefined, ["no-such-commit"]).stderr).toContain("no-such-commit");
  } finally {
    repo.remove();
  }
});

test("new file with a space in its name is checked", () => {
  const repo = createRepo();
  try {
    repo.write("crates/new file.rs", "fn main() {\n    let value: Option<u8> = None;\n    value.unwrap();\n}\n");
    const result = runCheck(repo.root);
    expect(result.status).toBe(2);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain("crates/new file.rs");
  } finally {
    repo.remove();
  }
});

function filterScript(repo) {
  return join(repo.root, "tooling/fast-lints/bin/new-violations.js");
}

function compilerFinding(file, line, { code = "clippy::unwrap_used", level = "warning", message = "called `Option::unwrap()` on a `None` value" } = {}) {
  const rendered = `${level}: ${message}\n  --> ${file}:${line}:5\n`;
  return JSON.stringify({
    reason: "compiler-message",
    message: {
      code: { code },
      level,
      message,
      spans: [{ file_name: file, line_start: line, line_end: line, column_start: 5, is_primary: true, expansion: null }],
      rendered,
    },
  });
}

function runFilter(repo, lines) {
  const result = spawnSync("node", [filterScript(repo)], {
    cwd: repo.root,
    encoding: "utf8",
    input: `${lines.join("\n")}\n`,
  });
  return { status: result.status, stdout: result.stdout ?? "", stderr: result.stderr ?? "" };
}

test("a compiler error fails, and a finding names its file, line, rule, compiler text and fix", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n");
    repo.commit();
    const error = runFilter(repo, [compilerFinding("crates/lib.rs", 1, { code: "E0308", level: "error", message: "mismatched types" })]);
    expect(error.status).toBe(1);
    repo.write("crates/lib.rs", "fn old(a: Option<u8>) -> u8 {\n    a.unwrap()\n}\n\nfn fresh(b: Option<u8>) -> u8 {\n    b.unwrap()\n}\n");
    const finding = runFilter(repo, [compilerFinding("crates/lib.rs", 6)]);
    expect(finding.status).toBe(1);
    expect(finding.stderr).toContain("error: crates/lib.rs:6: unwrap_used: called `Option::unwrap()`");
    expect(finding.stderr).toContain("Handle the missing case");
    expect(finding.stderr).toContain("1 finding of unwrap_used");
  } finally {
    repo.remove();
  }
});

test("a finding in test code is left out", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn f() {}\n");
    repo.commit();
    repo.write(
      "crates/lib.rs",
      "#[cfg(test)]\nmod tests {\n    fn t(a: Option<u8>) -> u8 {\n        &a[1..]\n    }\n}\n",
    );
    expect(runFilter(repo, [compilerFinding("crates/lib.rs", 4, { code: "clippy::string_slice" })]).status).toBe(0);
    repo.write(
      "crates/lib.rs",
      "#[cfg(test)]\nimpl Foo {\n    fn a(x: Option<u8>) -> u8 {\n        &x[1..]\n    }\n    fn b(x: Option<u8>) -> u8 {\n        &x[1..]\n    }\n}\n",
    );
    expect(runFilter(repo, [compilerFinding("crates/lib.rs", 4, { code: "clippy::string_slice" })]).status).toBe(0);
    expect(runFilter(repo, [compilerFinding("crates/lib.rs", 7, { code: "clippy::string_slice" })]).status).toBe(0);
    repo.write("crates/lib.rs", "fn t(a: Option<u8>) -> u8 {\n    &a[1..]\n}\n");
    expect(runFilter(repo, [compilerFinding("crates/lib.rs", 2, { code: "clippy::string_slice" })]).status).toBe(1);
  } finally {
    repo.remove();
  }
});

test("the code that the tests of our lints compile may be wrong", () => {
  const repo = createRepo();
  try {
    const wrong = "pub fn wrong(a: Option<u8>) -> u8 {\n    dbg!(a).unwrap()\n}\n";
    repo.write("tooling/lints/ui/wrong.rs", wrong);
    repo.write("tooling/lints/test_fixture/gpui/src/lib.rs", wrong);
    expect(runCheck(repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
    repo.write("tooling/lints/src/wrong.rs", wrong);
    const { status, stderr } = runCheck(repo.root);
    expect(status).toBe(2);
    expect(stderr).toContain("tooling/lints/src/wrong.rs:2: unwrap_used");
    expect(stderr).not.toContain("tooling/lints/ui");
  } finally {
    repo.remove();
  }
});

test("deleted files are ignored", () => {
  const repo = createRepo();
  try {
    repo.write("crates/removed.rs", "fn main() {\n    dbg!(1);\n}\n");
    repo.commit();
    rmSync(join(repo.root, "crates/removed.rs"));
    expect(runCheck(repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
  } finally {
    repo.remove();
  }
});

test("linters that are not installed are named once and don't fail", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {\n    dbg!(1);\n}\n");
    withOnlyGit((env) => {
      const { status, stdout, stderr } = runCheck(repo.root, undefined, env);
      const named = stderr
        .trim()
        .split("\n")
        .map((line) => line.replace(/;.*/, ""));
      expect({ status, stdout, named: named.sort() }).toEqual({
        status: 0,
        stdout: "",
        named: [
          "ast-grep is not installed",
          "lizard is not installed",
          "loq is not installed",
          "rustfmt is not installed",
        ],
      });
    });
  } finally {
    repo.remove();
  }
});

test("outside a git repository fails", () => {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "fast lints no repo ")));
  try {
    const result = runCheck(dir, SCRIPT);
    expect(result.status).toBe(2);
    expect(result.stdout).toBe("");
    expect(result.stderr.length).toBeGreaterThan(0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});


function withFakeTools(fakes, fn) {
  const bin = realpathSync(mkdtempSync(join(tmpdir(), "fast lints bin ")));
  const home = realpathSync(mkdtempSync(join(tmpdir(), "fast lints home ")));
  const previous = {
    PATH: process.env.PATH,
    HOME: process.env.HOME,
    RUSTUP_HOME: process.env.RUSTUP_HOME,
  };
  try {
    for (const [name, body] of Object.entries(fakes)) {
      const script = join(bin, name);
      writeFileSync(script, body);
      chmodSync(script, 0o755);
    }
    process.env.PATH = `${bin}:${previous.PATH}`;
    process.env.HOME = home;
    process.env.RUSTUP_HOME = previous.RUSTUP_HOME ?? join(previous.HOME, ".rustup");
    return fn();
  } finally {
    process.env.PATH = previous.PATH;
    process.env.HOME = previous.HOME;
    if (previous.RUSTUP_HOME === undefined) {
      delete process.env.RUSTUP_HOME;
    } else {
      process.env.RUSTUP_HOME = previous.RUSTUP_HOME;
    }
    rmSync(bin, { recursive: true, force: true });
    rmSync(home, { recursive: true, force: true });
  }
}

test("a missing linter fails in CI even when the changed code has no violation", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {}\n");
    repo.commit();
    repo.write("crates/lib.rs", "fn main() {\n    let value = 1;\n}\n");
    withOnlyGit((env) => {
      const result = runCheck(repo.root, undefined, env, ["HEAD"]);
      expect(result.status).toBe(2);
      expect(result.stderr).toContain("ast-grep is not installed");
      expect(result.stderr).toContain("lizard is not installed");
    });
  } finally {
    repo.remove();
  }
});

for (const tool of ["rustfmt", "loq", "lizard", "ast-grep"]) {
  test(`a crashing ${tool} fails the check`, () => {
    const repo = createRepo();
    try {
      repo.write("crates/lib.rs", "fn main() {}\n");
      repo.commit();
      repo.write("crates/lib.rs", "fn main() {\n    let value = 1;\n}\n");
      const result = withFakeTools(
        { [tool]: `#!/usr/bin/env bash\necho 'crash ${tool}' >&2\nexit 3\n` },
        () => runCheck(repo.root, undefined, process.env),
      );
      expect(result.status).toBe(2);
      expect(result.stderr).toContain(`crash ${tool}`);
    } finally {
      repo.remove();
    }
  });
}


test("a checker killed by a signal fails the check", () => {
  const repo = createRepo();
  try {
    repo.write("crates/lib.rs", "fn main() {}\n");
    repo.commit();
    repo.write("crates/lib.rs", "fn main() {\n    let value = 1;\n}\n");
    const result = withFakeTools(
      { "ast-grep": "#!/usr/bin/env bash\nkill -9 $$\n" },
      () => runCheck(repo.root, undefined, process.env),
    );
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("ast-grep");
  } finally {
    repo.remove();
  }
});
