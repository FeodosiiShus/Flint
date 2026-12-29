import { checkRepository } from "../src/pipeline.js";

async function drainStdin() {
  if (process.stdin.isTTY) {
    return;
  }
  for await (const chunk of process.stdin) {
    void chunk;
  }
}

try {
  await drainStdin();
  const { problems, errors, notes } = await checkRepository(process.cwd());
  const failures = [...problems, ...errors];
  const lines = [...failures, ...notes];
  if (lines.length > 0) {
    process.stderr.write(`${lines.join("\n")}\n`);
  }
  if (failures.length > 0) {
    process.exitCode = 2;
  }
} catch (error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stderr.write(`${message}\n`);
  process.exitCode = 2;
}
