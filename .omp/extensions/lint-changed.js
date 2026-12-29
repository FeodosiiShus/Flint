// omp extension: checks the changed Rust files when the agent or a subagent ends its work, as
// .claude/settings.json and .codex/hooks.json do. omp stops a handler after 30 seconds.

import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const CHECK = fileURLToPath(new URL("../../tooling/fast-lints/bin/check.js", import.meta.url));

function fastCheck(cwd) {
  return new Promise((resolve) => {
    const child = spawn("bun", ["--no-install", CHECK], { cwd, stdio: ["ignore", "ignore", "pipe"] });
    let failure = "";
    const timer = setTimeout(() => child.kill("SIGKILL"), 20000);
    child.stderr.on("data", (data) => (failure += data));
    child.on("error", (error) => {
      clearTimeout(timer);
      // Without bun the checks of the pull request find the same problems.
      resolve(error.code === "ENOENT" ? "" : `The fast linter didn't start: ${error.message}`);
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
    if (event.toolName !== "yield" || context?.agent?.kind !== "sub") return;
    const failure = await fastCheck(context?.cwd);
    if (failure) return { block: true, reason: failure };
  });

  pi.on("session_stop", async (_event, context) => {
    const failure = await fastCheck(context?.cwd);
    if (failure) return { decision: "block", reason: failure };
  });
}
