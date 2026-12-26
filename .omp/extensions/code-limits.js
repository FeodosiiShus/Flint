// omp extension: runs script/check-code-limits after an edit and before a push, as the hooks in
// .claude/settings.json and .codex/hooks.json do.

import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = join(dirname(fileURLToPath(import.meta.url)), "../../script/check-code-limits");
const EDIT_TOOLS = ["edit", "write", "apply_patch"];

function problems(event, cwd) {
  const input = JSON.stringify({ tool_name: event.toolName, tool_input: event.input, cwd });
  const result = spawnSync("python3", [SCRIPT, "--hook"], { input, encoding: "utf8", timeout: 30_000 });
  return result.status === 2 ? result.stderr : undefined;
}

export default function (pi) {
  pi.on("tool_call", async (event, context) => {
    if (event.toolName !== "bash") return;
    const reason = problems(event, context?.cwd);
    if (reason) return { block: true, reason };
  });

  pi.on("tool_result", async (event, context) => {
    if (event.isError || !EDIT_TOOLS.includes(event.toolName)) return;
    const text = problems(event, context?.cwd);
    if (text) return { content: [...event.content, { type: "text", text }], isError: true };
  });
}
