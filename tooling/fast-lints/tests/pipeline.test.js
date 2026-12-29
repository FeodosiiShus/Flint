import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { withOnlyGit } from "./support/environment.js";
import { createRepo } from "./support/repo.js";

const SCRIPT = fileURLToPath(new URL("../bin/check.js", import.meta.url));

function runCheck(cwd, script = join(cwd, "tooling/fast-lints/bin/check.js"), env = process.env) {
  const result = spawnSync(process.execPath, ["--no-install", script], {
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
        named: ["ast-grep is not installed", "loq is not installed", "rustfmt is not installed"],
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
