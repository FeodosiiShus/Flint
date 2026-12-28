import { readFile } from "node:fs/promises";
import path from "node:path";
import { run } from "./run.js";

const MAX_CONCURRENT = 8;

function combinedOutput(stdout, stderr) {
  return [stdout.trimEnd(), stderr.trimEnd()].filter((text) => text.length > 0).join("\n");
}

async function checkFile(root, file) {
  const config = path.join(root, "rustfmt.toml");
  const input = await readFile(path.join(root, file));
  const { status, stdout, stderr } = await run("rustfmt", ["--check", "--config-path", config], {
    cwd: root,
    input,
  });
  const output = combinedOutput(stdout, stderr);
  if (status === 0 && output.length === 0) {
    return null;
  }
  return output.length > 0 ? `${file}:\n${output}` : `${file}: rustfmt failed with status ${status}`;
}

async function runLimited(items, limit, worker) {
  const results = new Array(items.length);
  let next = 0;
  async function lane() {
    while (next < items.length) {
      const index = next;
      next += 1;
      results[index] = await worker(items[index]);
    }
  }
  const lanes = [];
  for (let count = Math.min(limit, items.length); count > 0; count -= 1) {
    lanes.push(lane());
  }
  await Promise.all(lanes);
  return results;
}

export async function checkFormatting(root, files) {
  const results = await runLimited(files, MAX_CONCURRENT, (file) => checkFile(root, file));
  return results.filter((result) => result !== null);
}
