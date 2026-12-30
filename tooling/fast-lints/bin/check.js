import { checkRepository } from "../src/pipeline.js";

// The commit to compare with. CI names it. There no linter may be missing, and no agent waits for
// its message to be read.
const against = process.argv[2];

async function drainStdin() {
  if (against !== undefined || process.stdin.isTTY) {
    return;
  }
  for await (const chunk of process.stdin) {
    void chunk;
  }
}

try {
  await drainStdin();
  const { problems, errors, notes } = await checkRepository(process.cwd(), against);
  const failures = against === undefined ? [...problems, ...errors] : [...problems, ...errors, ...notes];
  const lines = new Set([...failures, ...notes]);
  if (lines.size > 0) {
    process.stderr.write(`${[...lines].join("\n")}\n`);
  }
  if (failures.length > 0) {
    process.exitCode = 2;
  }
} catch (error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stderr.write(`${message}\n`);
  process.exitCode = 2;
}
