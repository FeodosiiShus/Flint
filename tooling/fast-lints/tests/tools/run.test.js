import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { MissingLinter, run } from "../../src/tools/run.js";

function withEnvironment(environment, fn) {
  const previous = { PATH: process.env.PATH, HOME: process.env.HOME };
  Object.assign(process.env, environment);
  return Promise.resolve(fn()).finally(() => {
    process.env.PATH = previous.PATH;
    process.env.HOME = previous.HOME;
  });
}

test("a missing linter names how to install it", async () => {
  const home = mkdtempSync(join(tmpdir(), "fast-lints-run-"));
  try {
    await withEnvironment({ HOME: home, PATH: home }, async () => {
      await expect(run("lizard", ["--version"])).rejects.toBeInstanceOf(MissingLinter);
      await expect(run("lizard", ["--version"])).rejects.toThrow(/lizard is not installed; install lizard with pipx install lizard==1\.26\.2/);
      await expect(run("no-such-checker", [])).rejects.toThrow(/no-such-checker is not installed/);
      await expect(run("no-such-checker", [])).rejects.not.toBeInstanceOf(MissingLinter);
    });
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
});

test("a checker that times out is an error", async () => {
  await expect(
    run(process.execPath, ["-e", "setTimeout(() => {}, 10000)"], { timeoutMs: 50 }),
  ).rejects.toThrow(/timed out after 50ms/);
});

test("a crashing checker keeps its exit status and output", async () => {
  const result = await run(process.execPath, [
    "-e",
    "console.log('out'); console.error('err'); process.exit(3)",
  ]);
  expect(result).toEqual({ status: 3, stdout: "out\n", stderr: "err\n" });
});

test("a checker killed by a signal counts as failed", async () => {
  const result = await run(process.execPath, ["-e", "process.kill(process.pid, 'SIGKILL')"]);
  expect(result.status).toBe(1);
});
