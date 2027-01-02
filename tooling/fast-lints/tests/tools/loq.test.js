import { expect, test } from "bun:test";
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkLengths } from "../../src/tools/loq.js";
import { createRepo } from "../support/repo.js";

function fakeLoq(repo, content) {
  const directory = join(repo.root, "bin");
  mkdirSync(directory, { recursive: true });
  const script = join(directory, "loq");
  writeFileSync(script, content);
  chmodSync(script, 0o755);
  return directory;
}

test.skipIf(!Bun.which("loq"))("a file over the limit is reported", async () => {
  const repo = createRepo();
  try {
    repo.write("loq.toml", 'default_max_lines = 1000\n\n[[rules]]\npath = "**/*.rs"\nmax_lines = 2\n');
    repo.write("too_long.rs", "fn a() {\n    x();\n    y();\n}\n");
    repo.write("short.rs", "fn a() {}\n");
    const problems = await checkLengths(repo.root, ["too_long.rs", "short.rs"]);
    expect(problems.length).toBeGreaterThan(0);
    expect(problems.join("\n")).toContain("too_long.rs");
  } finally {
    repo.remove();
  }
});

test("a crashing loq fails with its output", async () => {
  const repo = createRepo();
  const home = realpathSync(mkdtempSync(join(tmpdir(), "fast lints home ")));
  const previous = { PATH: process.env.PATH, HOME: process.env.HOME };
  try {
    const directory = fakeLoq(repo, "#!/usr/bin/env bash\necho 'loq crashed' >&2\nexit 3\n");
    process.env.HOME = home;
    process.env.PATH = `${directory}:${previous.PATH}`;
    expect(await checkLengths(repo.root, ["short.rs"])).toContain("loq crashed");
  } finally {
    process.env.PATH = previous.PATH;
    process.env.HOME = previous.HOME;
    rmSync(home, { recursive: true, force: true });
    repo.remove();
  }
});

test("a missing loq is named", async () => {
  const repo = createRepo();
  const home = realpathSync(mkdtempSync(join(tmpdir(), "fast lints home ")));
  const previous = { PATH: process.env.PATH, HOME: process.env.HOME };
  try {
    process.env.HOME = home;
    process.env.PATH = home;
    let message = "";
    try {
      await checkLengths(repo.root, ["short.rs"]);
    } catch (error) {
      message = error.message;
    }
    expect(message).toContain("loq is not installed");
  } finally {
    process.env.PATH = previous.PATH;
    process.env.HOME = previous.HOME;
    rmSync(home, { recursive: true, force: true });
    repo.remove();
  }
});
