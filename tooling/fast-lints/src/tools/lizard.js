import { run } from "./run.js";

export const LIMIT = 8;

function fields(row) {
  const values = [];
  let value = "";
  let quoted = false;
  for (const character of row) {
    if (quoted) {
      if (character === '"') {
        quoted = false;
      } else {
        value += character;
      }
    } else if (character === '"') {
      quoted = true;
    } else if (character === ",") {
      values.push(value);
      value = "";
    } else {
      value += character;
    }
  }
  values.push(value);
  return values;
}

/** The functions of a lizard CSV report whose complexity is above the limit. */
export function parseComplexityReport(text) {
  const functions = [];
  for (const row of text.split(/\r?\n/)) {
    if (row.length === 0) {
      continue;
    }
    const values = fields(row);
    const complexity = Number(values[1]);
    const start = Number(values[9]);
    const end = Number(values[10]);
    if (Number.isInteger(complexity) && Number.isInteger(start) && Number.isInteger(end)) {
      functions.push({ name: values[7] ?? "", complexity, start, end });
    }
  }
  return functions;
}

export async function checkComplexity(root, files, isChanged) {
  if (files.length === 0) {
    return [];
  }
  const { status, stdout, stderr } = await run(
    "lizard",
    ["--csv", "-C", String(LIMIT), "-L", "1000000", "-a", "1000", "-l", "rust", ...files],
    { cwd: root, timeoutMs: 60000 },
  );
  if (status !== 0) {
    const output = [stdout.trim(), stderr.trim()].filter((text) => text.length > 0).join("\n");
    throw new Error(output.length > 0 ? output : `lizard failed with status ${status}`);
  }
  const problems = [];
  for (const row of stdout.split(/\r?\n/)) {
    if (row.length === 0) {
      continue;
    }
    const values = fields(row);
    const complexity = Number(values[1]);
    const file = values[6];
    const start = Number(values[9]);
    const end = Number(values[10]);
    if (!Number.isInteger(complexity) || complexity <= LIMIT || file === undefined) {
      continue;
    }
    if (!(await isChanged({ file, line: start, endLine: end }))) {
      continue;
    }
    problems.push(
      `${file}:${start}: cyclomatic_complexity: ${values[7] ?? "this function"} has a cyclomatic complexity of ${complexity}/${LIMIT}; split it so each part is easier to follow`,
    );
  }
  problems.sort();
  return problems;
}
