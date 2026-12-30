import path from "node:path";
import { createInterface } from "node:readline";
import { changedFiles, comparisonBase, createLineFilter, repositoryRoot } from "../src/git.js";
import { PANIC_RULES } from "../src/panic-rules.js";

// Reads the JSON messages of cargo and fails if a rule against panics has a finding on a line that
// differs from the commit in the first argument. script/find-new-panics makes the compiler report
// these findings although an attribute allows them, so no attribute helps here.

function isPanic(message) {
  return message.level === "warning" && PANIC_RULES.includes(message.code?.code.replace(/^clippy::/, ""));
}

/** Where the code stands, and if a macro wrote it, also every place that calls the macro. */
function places(root, message) {
  const found = [];
  for (const primary of message.spans.filter((span) => span.is_primary)) {
    for (let span = primary; span; span = span.expansion?.span) {
      const file = path.relative(root, path.resolve(root, span.file_name));
      found.push({ file, line: span.line_start, endLine: span.line_end });
    }
  }
  return found;
}

async function readMessages(onPanic) {
  for await (const line of createInterface({ input: process.stdin })) {
    if (!line.startsWith("{")) {
      if (line !== "") process.stderr.write(`${line}\n`);
      continue;
    }
    const { reason, message } = JSON.parse(line);
    if (reason !== "compiler-message") {
      continue;
    }
    if (isPanic(message)) {
      onPanic(message);
    } else if (message.level === "error") {
      process.stderr.write(message.rendered);
    }
  }
}

async function main() {
  const root = await repositoryRoot(process.cwd());
  const base = await comparisonBase(root, process.argv[2]);
  // Cargo reports the same place once for the library and once for its tests.
  const panics = new Map();
  await readMessages((message) => panics.set(message.rendered, message));
  // Leaves out dependencies and what build scripts generate.
  const files = new Set(await changedFiles(root, base));
  const isChanged = createLineFilter(root, base);
  let count = 0;
  for (const [rendered, message] of panics) {
    const candidates = places(root, message).filter(({ file }) => files.has(file));
    const changed = await Promise.all(candidates.map((place) => isChanged(place)));
    if (changed.includes(true)) {
      count += 1;
      process.stderr.write(rendered.replace(/^warning/, "error"));
    }
  }
  if (count > 0) {
    process.stderr.write(
      `error: ${count} new or changed places can panic, which closes the app. Handle the missing case. No attribute switches this check off.\n`,
    );
    process.exitCode = 1;
  }
}

try {
  await main();
} catch (error) {
  process.stderr.write(`error: ${error instanceof Error ? error.message : String(error)}\n`);
  process.exitCode = 1;
}
