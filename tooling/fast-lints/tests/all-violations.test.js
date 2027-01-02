import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createRepo } from "./support/repo.js";

const WORKSPACE = '[workspace]\nresolver = "2"\nmembers = ["crates/a", "crates/b"]\n';

function manifest(name) {
  return `[package]\nname = "${name}"\nversion = "0.1.0"\nedition = "2021"\n\n[lib]\npath = "src/${name}.rs"\n`;
}

function setup(repo, sources = {}) {
  repo.write("Cargo.toml", WORKSPACE);
  for (const name of ["a", "b"]) {
    repo.write(`crates/${name}/Cargo.toml`, manifest(name));
    repo.write(`crates/${name}/src/${name}.rs`, sources[name] ?? `pub fn ${name}() {}\n`);
  }
}

function artifact(repo, name) {
  const file = join(repo.root, "crates", name, "src", `${name}.rs`);
  return {
    reason: "compiler-artifact",
    package_id: `path+file://${repo.root}/crates/${name}#0.1.0`,
    target: { name, kind: ["lib"], src_path: file },
  };
}

function finding(file, line, column, { code = "clippy::unwrap_used", level = "warning" } = {}) {
  const span = {
    file_name: file,
    line_start: line,
    line_end: line,
    column_start: column,
    column_end: column + 1,
    is_primary: true,
  };
  const message = {
    level,
    code: { code },
    message: "called `Option::unwrap()` on a `None` value",
    spans: [span],
    rendered: `warning: called unwrap\n --> ${file}:${line}:${column}\n`,
  };
  return { reason: "compiler-message", message };
}

function jsonFile(repo, name, messages) {
  repo.write(name, `${messages.map((message) => JSON.stringify(message)).join("\n")}\n`);
  return name;
}

function runAll(repo, args, input = "") {
  const result = spawnSync(
    "node",
    [join(repo.root, "tooling/fast-lints/bin/all-violations.js"), ...args],
    { cwd: repo.root, encoding: "utf8", env: { ...process.env }, input },
  );
  return { status: result.status, stdout: result.stdout ?? "", stderr: result.stderr ?? "" };
}

const SOURCE_A = "pub fn a(value: Option<u8>) -> u8 {\n    value.unwrap()\n}\n";
const SOURCE_B = "pub fn b() {}\n";

test("the same finding on two systems counts once", () => {
  const repo = createRepo();
  try {
    setup(repo, { a: SOURCE_A, b: SOURCE_B });
    const linux = jsonFile(repo, "linux.json", [
      artifact(repo, "a"),
      artifact(repo, "b"),
      finding("crates/a/src/a.rs", 2, 5),
    ]);
    const macos = jsonFile(repo, "macos.json", [
      artifact(repo, "a"),
      artifact(repo, "b"),
      finding("crates/a/src/a.rs", 2, 5),
    ]);
    const result = runAll(repo, [linux, macos, "--json", "findings.json"]);
    expect(result.status).toBe(1);
    expect(result.stdout).toMatch(/\|\s*unwrap_used\s*\|\s*1\s*\|\s*1\s*\|/);
    expect(result.stdout).toContain("total: 1 place in 1 crate");
    const written = JSON.parse(readFileSync(join(repo.root, "findings.json"), "utf8"));
    expect(written).toHaveLength(1);
    expect(written[0]).toMatchObject({
      rule: "unwrap_used",
      file: "crates/a/src/a.rs",
      line: 2,
      column: 5,
      crate: "a",
    });
  } finally {
    repo.remove();
  }
});

test("a workspace member that the compiler did not check is an error", () => {
  const repo = createRepo();
  try {
    setup(repo, { a: SOURCE_A, b: SOURCE_B });
    const input = jsonFile(repo, "linux.json", [
      artifact(repo, "a"),
      finding("crates/a/src/a.rs", 2, 5),
    ]);
    const result = runAll(repo, [input]);
    expect(result.status).toBe(1);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain("not checked");
    expect(result.stderr).toContain("b");
  } finally {
    repo.remove();
  }
});

test("no violations and no exemptions has a total of 0", () => {
  const repo = createRepo();
  try {
    setup(repo, { a: SOURCE_A, b: SOURCE_B });
    const input = jsonFile(repo, "clean.json", [artifact(repo, "a"), artifact(repo, "b")]);
    const result = runAll(repo, [input, "--json", "findings.json"]);
    expect(result.status).toBe(0);
    expect(result.stdout).toContain("total: 0 places in 0 crates");
    expect(JSON.parse(readFileSync(join(repo.root, "findings.json"), "utf8"))).toEqual([]);
  } finally {
    repo.remove();
  }
});

test("old allow and expect exemptions are one row of the table", () => {
  const repo = createRepo();
  try {
    setup(repo, {
      a: "#![expect(dead_code)]\n#[allow(clippy::unwrap_used)]\npub fn a() {}\n",
      b: SOURCE_B,
    });
    const input = jsonFile(repo, "clean.json", [artifact(repo, "a"), artifact(repo, "b")]);
    const result = runAll(repo, [input, "--json", "findings.json"]);
    expect(result.status).toBe(1);
    expect(result.stdout).toMatch(/\|\s*exemptions\s*\|\s*2\s*\|\s*1\s*\|/);
    expect(result.stdout).toContain("total: 2 places in 1 crate");
    const written = JSON.parse(readFileSync(join(repo.root, "findings.json"), "utf8"));
    expect(written.map((entry) => entry.level).sort()).toEqual(["allow", "expect"]);
  } finally {
    repo.remove();
  }
});

test("the shell entry point runs --all without a comparison base", () => {
  const repo = createRepo();
  try {
    setup(repo, { a: SOURCE_A, b: SOURCE_B });
    repo.write(
      "script/check-code-rules",
      readFileSync(new URL("../../../script/check-code-rules", import.meta.url), "utf8"),
    );
    const input = jsonFile(repo, "clean.json", [artifact(repo, "a"), artifact(repo, "b")]);
    const environment = { ...process.env, GITHUB_ACTIONS: "true" };
    delete environment.COMPARE_WITH;
    const result = spawnSync(
      "bash",
      ["script/check-code-rules", "--all", input],
      { cwd: repo.root, env: environment, encoding: "utf8" },
    );
    expect(result.status).toBe(0);
    expect(result.stdout).toContain("total: 0 places in 0 crates");
    expect(result.stderr).toBe("");
  } finally {
    repo.remove();
  }
});

test("--compare reports the change against main", () => {
  const repo = createRepo();
  try {
    setup(repo, { a: SOURCE_A, b: SOURCE_B });
    repo.write("main.json", "[]\n");
    const input = jsonFile(repo, "linux.json", [
      artifact(repo, "a"),
      artifact(repo, "b"),
      finding("crates/a/src/a.rs", 2, 5),
    ]);
    const result = runAll(repo, [input, "--compare", "main.json"]);
    expect(result.status).toBe(1);
    expect(result.stdout).toContain("total: 1 place in 1 crate (+1 against main)");
  } finally {
    repo.remove();
  }
});

test("--report is information: a total above 0 passes, and a missing crate still fails", () => {
  const repo = createRepo();
  try {
    setup(repo, { a: SOURCE_A, b: SOURCE_B });
    const whole = jsonFile(repo, "linux.json", [
      artifact(repo, "a"),
      artifact(repo, "b"),
      finding("crates/a/src/a.rs", 2, 5),
    ]);
    const counted = runAll(repo, ["--report", whole, "--compare", "none.json"]);
    expect(counted.status).toBe(0);
    expect(counted.stdout).toContain("total: 1 place in 1 crate");
    expect(counted.stdout).not.toContain("against main");
    const part = jsonFile(repo, "part.json", [artifact(repo, "a")]);
    expect(runAll(repo, ["--report", part]).status).toBe(1);
  } finally {
    repo.remove();
  }
});

test("--report says that there is no table when a linter didn't run", () => {
  const repo = createRepo();
  try {
    setup(repo, { a: SOURCE_A, b: SOURCE_B });
    const linux = jsonFile(repo, "linux.json", [artifact(repo, "a"), artifact(repo, "b")]);
    const result = runAll(repo, ["--report", linux, "macos.json", "--json", "findings.json"]);
    expect(result).toMatchObject({ status: 0, stderr: "" });
    expect(result.stdout).toBe("No table of code rule violations: this run has no macos.json.\n");
  } finally {
    repo.remove();
  }
});
