import { run } from "./run.js";

export async function checkLengths(root, files) {
  const { status, stdout, stderr } = await run("loq", ["check", "--no-cache", ...files], { cwd: root });
  if (status === 0) {
    return [];
  }
  const output = [stdout.trimEnd(), stderr.trimEnd()].filter((text) => text.length > 0).join("\n");
  return [output.length > 0 ? output : `loq failed with status ${status}`];
}
