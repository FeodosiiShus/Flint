// omp extension: runs script/lint-changed, as .claude/settings.json and .codex/hooks.json do.
// omp gives a handler 30 seconds, so a linter that isn't built yet is left to CI.

import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const SCRIPT = fileURLToPath(new URL("../../script/lint-changed", import.meta.url));

function problems(mode, event) {
  return new Promise((resolve) => {
    const linter = spawn(SCRIPT, [mode, "12"], { stdio: ["pipe", "ignore", "pipe"] });
    let output = "";
    linter.stderr.on("data", (data) => (output += data));
    linter.on("error", () => resolve(undefined));
    linter.on("close", (status) => resolve(status === 2 ? output : undefined));
    linter.stdin.end(JSON.stringify(event));
  });
}

export default function (pi) {
  pi.on("tool_call", async (event) => {
    if (event.toolName !== "bash") return;
    const reason = await problems("push", { command: event.input.command });
    if (reason) return { block: true, reason };
  });

  pi.on("session_stop", async () => {
    const additionalContext = await problems("turn", {});
    if (additionalContext) return { continue: true, additionalContext };
  });
}
