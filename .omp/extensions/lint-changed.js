// omp extension: runs script/lint-changed, as .claude/settings.json and .codex/hooks.json do.
// omp stops a handler after 30 seconds and then refuses the command, so each linter gets 10.

import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const SCRIPT = fileURLToPath(new URL("../../script/lint-changed", import.meta.url));
const CHECK = fileURLToPath(new URL("../../tooling/fast-lints/bin/check.js", import.meta.url));

function lint(mode, event, cwd) {
  return new Promise((resolve) => {
    const linter = spawn(SCRIPT, [mode, "10"], { cwd, stdio: "pipe" });
    let problems = "";
    let note = "";
    linter.stderr.on("data", (data) => (problems += data));
    linter.stdout.on("data", (data) => (note += data));
    linter.on("error", (error) => resolve({ note: `The linters didn't start: ${error.message}` }));
    linter.on("close", (status) => {
      if (status === 2) return resolve({ problems });
      resolve({ note: note && JSON.parse(note).hookSpecificOutput?.additionalContext });
    });
    linter.stdin.end(JSON.stringify(event));
  });
}

function fastCheck(cwd) {
  return new Promise((resolve) => {
    const child = spawn("bun", ["--no-install", CHECK], { cwd, stdio: ["ignore", "ignore", "pipe"] });
    let failure = "";
    const timer = setTimeout(() => child.kill("SIGKILL"), 20000);
    child.stderr.on("data", (data) => (failure += data));
    child.on("error", (error) => {
      clearTimeout(timer);
      resolve(`The fast linter didn't start: ${error.message}`);
    });
    child.on("close", (status, signal) => {
      clearTimeout(timer);
      if (status === 0 && !signal) return resolve("");
      resolve(failure.trim() || `The fast linter failed (${signal || status})`);
    });
  });
}

export default function (pi) {
  pi.on("tool_call", async (event, context) => {
    if (event.toolName === "yield" && context?.agent?.kind === "sub") {
      const failure = await fastCheck(context?.cwd);
      if (failure) return { block: true, reason: failure };
      return;
    }
    if (event.toolName !== "bash") return;
    const { problems, note } = await lint("push", { command: event.input.command }, context?.cwd);
    if (problems) return { block: true, reason: problems };
    if (note) return { additionalContext: note };
  });

  // The agent gets one more turn for what the linters found, not one after the other.
  pi.on("session_stop", async (_event, context) => {
    const failure = await fastCheck(context?.cwd);
    if (failure) return { decision: "block", reason: failure };
  });
}
