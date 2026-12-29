import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { readFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createRepo } from "../support/repo.js";
import { withOnlyGit } from "../support/environment.js";

const CONFIGS = [
  fileURLToPath(new URL("../../../../.claude/settings.json", import.meta.url)),
  fileURLToPath(new URL("../../../../.codex/hooks.json", import.meta.url)),
];
const ENV = { ...process.env, PATH: `${dirname(process.execPath)}:${process.env.PATH}` };

function completionCommands(file) {
  const config = JSON.parse(readFileSync(file, "utf8"));
  return Object.values(config.hooks).flatMap((groups) =>
    groups.flatMap((group) => group.hooks.map((hook) => hook.command)),
  );
}

function runHook(command, cwd, env = ENV) {
  const result = spawnSync("/bin/sh", ["-c", command], {
    cwd,
    env,
    encoding: "utf8",
    input: JSON.stringify({ hook_event_name: "Stop" }),
  });
  return { status: result.status, stdout: result.stdout ?? "", stderr: result.stderr ?? "" };
}

function withRepo(fn) {
  const repo = createRepo();
  try {
    fn(repo);
  } finally {
    repo.remove();
  }
}

function violate(repo) {
  repo.write("crates/app/src/lib.rs", "fn main() {}\n");
  repo.commit();
  repo.write("crates/app/src/lib.rs", "fn main() {\n    dbg!(1);\n}\n");
}

test("completion hooks allow clean code silently", () => {
  withRepo((repo) => {
    repo.write("crates/app/src/lib.rs", "fn main() {}\n");
    for (const file of CONFIGS) {
      for (const command of completionCommands(file)) {
        expect(runHook(command, repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
      }
    }
  });
});

test("completion hooks exit 2 with diagnostics for a violation", () => {
  withRepo((repo) => {
    violate(repo);
    for (const file of CONFIGS) {
      for (const command of completionCommands(file)) {
        const result = runHook(command, repo.root);
        expect(result.status).toBe(2);
        expect(result.stdout).toBe("");
        expect(result.stderr).not.toBe("");
      }
    }
  });
});

test("completion hooks pass silently when check.js is absent", () => {
  withRepo((repo) => {
    violate(repo);
    rmSync(join(repo.root, "tooling/fast-lints/bin/check.js"), { force: true });
    for (const file of CONFIGS) {
      for (const command of completionCommands(file)) {
        expect(runHook(command, repo.root)).toEqual({ status: 0, stdout: "", stderr: "" });
      }
    }
  });
});

test("completion hooks pass when bun is not installed", () => {
  withRepo((repo) => {
    violate(repo);
    withOnlyGit((env) => {
      for (const file of CONFIGS) {
        for (const command of completionCommands(file)) {
          expect(runHook(command, repo.root, env)).toEqual({ status: 0, stdout: "", stderr: "" });
        }
      }
    });
  });
});
