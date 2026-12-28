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
  const { problems, errors } = await checkRepository(process.cwd());
  const lines = [...problems, ...errors];
  if (lines.length > 0) {
    process.stderr.write(`${lines.join("\n")}\n`);
    process.exitCode = 2;
  }
} catch (error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stderr.write(`${message}\n`);
  process.exitCode = 2;
}
