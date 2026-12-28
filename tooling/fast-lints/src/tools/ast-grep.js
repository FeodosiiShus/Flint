import path from "node:path";
import { run } from "./run.js";

export async function scanAstGrep(root, files) {
  const config = path.join(root, "sgconfig.yml");
  const { status, stdout, stderr } = await run(
    "ast-grep",
    ["scan", "--config", config, "--report-style", "short", "--color", "never", ...files],
    { cwd: root },
  );
  if (status === 0) {
    return [];
  }
  const output = [stdout.trimEnd(), stderr.trimEnd()].filter((text) => text.length > 0).join("\n");
  return [output.length > 0 ? output : `ast-grep failed with status ${status}`];
}
