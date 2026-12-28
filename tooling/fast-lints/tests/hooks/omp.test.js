import { expect, test } from "bun:test";
import { chmodSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createRepo } from "../support/repo.js";

const EXTENSION = fileURLToPath(new URL("../../../../.omp/extensions/lint-changed.js", import.meta.url));
const FAKE_PUSH = `#!/bin/sh
payload="$(cat)"
case "$payload" in
  *forbidden*) echo "push blocked" >&2; exit 2 ;;
esac
exit 0
`;

async function withExtension(fn) {
  const repo = createRepo();
  try {
    repo.write("package.json", '{"type":"module"}');
    repo.write(".omp/extensions/lint-changed.js", readFileSync(EXTENSION, "utf8"));
    mkdirSync(join(repo.root, "script"), { recursive: true });
    writeFileSync(join(repo.root, "script/lint-changed"), FAKE_PUSH);
    chmodSync(join(repo.root, "script/lint-changed"), 0o755);
    const handlers = {};
    const extension = await import(pathToFileURL(join(repo.root, ".omp/extensions/lint-changed.js")).href);
    extension.default({ on: (event, handler) => (handlers[event] = handler) });
    await fn({
      repo,
      stop: (context = { cwd: repo.root }) => handlers.session_stop({}, context),
      toolCall: (event, context = { cwd: repo.root }) => handlers.tool_call(event, context),
    });
  } finally {
    repo.remove();
  }
}

function violate(repo) {
  repo.write("crates/app/src/lib.rs", "fn main() {}\n");
  repo.commit();
  repo.write("crates/app/src/lib.rs", "fn main() {\n    dbg!(1);\n}\n");
}

test("main stop and child yield block on a violation and ignore main yield", async () => {
  await withExtension(async ({ repo, stop, toolCall }) => {
    violate(repo);
    const stopped = await stop();
    expect(stopped.decision).toBe("block");
    expect(stopped.reason.length).toBeGreaterThan(0);
    const yielded = await toolCall({ toolName: "yield" }, { cwd: repo.root, agent: { kind: "sub" } });
    expect(yielded.block).toBe(true);
    expect(yielded.reason.length).toBeGreaterThan(0);
    expect(await toolCall({ toolName: "yield" }, { cwd: repo.root, agent: { kind: "main" } })).toBeUndefined();
  });
});

test("main stop and child yield allow clean code", async () => {
  await withExtension(async ({ repo, stop, toolCall }) => {
    repo.write("crates/app/src/lib.rs", "fn main() {}\n");
    expect(await stop()).toBeUndefined();
    expect(await toolCall({ toolName: "yield" }, { cwd: repo.root, agent: { kind: "sub" } })).toBeUndefined();
  });
});

test("bash push still blocks forbidden commands", async () => {
  await withExtension(async ({ toolCall }) => {
    const blocked = await toolCall({ toolName: "bash", input: { command: "forbidden" } });
    expect(blocked.block).toBe(true);
    expect(blocked.reason).toContain("push blocked");
    expect(await toolCall({ toolName: "bash", input: { command: "echo ok" } })).toBeUndefined();
  });
});
