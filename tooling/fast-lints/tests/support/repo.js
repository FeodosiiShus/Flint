import { spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const REPOSITORY = fileURLToPath(new URL("../../../../", import.meta.url));
const COPIED = [
  "rustfmt.toml",
  "sgconfig.yml",
  "clippy.toml",
  "loq.toml",
  "tooling/fast-lints/bin",
  "tooling/fast-lints/src",
  "tooling/fast-lints/ast-grep",
];

export function createRepo() {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "fast lints ")));
  const write = (path, content) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
  };
  const git = (...args) => {
    const identity = ["-c", "user.name=test", "-c", "user.email=test@test", "-c", "commit.gpgsign=false"];
    const result = spawnSync("git", [...identity, ...args], { cwd: root, encoding: "utf8" });
    if (result.status !== 0) {
      throw new Error(`git ${args.join(" ")} failed: ${result.stderr}`);
    }
    return result.stdout;
  };
  const commit = () => {
    git("add", "-A");
    git("commit", "-q", "--allow-empty", "-m", "change");
  };
  for (const path of COPIED) {
    cpSync(join(REPOSITORY, path), join(root, path), { recursive: true });
  }
  // The rules for the sources of the app fail when they can't read this folder.
  mkdirSync(join(root, "crates"), { recursive: true });
  git("init", "-q", "-b", "main");
  commit();
  return { root, write, git, commit, remove: () => rmSync(root, { recursive: true, force: true }) };
}
