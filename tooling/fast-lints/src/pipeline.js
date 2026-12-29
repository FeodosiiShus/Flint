import { findSourceViolations } from "./checks/index.js";
import { changedFiles, comparisonBase, createLineFilter, repositoryRoot } from "./git.js";
import { scanAstGrep } from "./tools/ast-grep.js";
import { checkLengths } from "./tools/loq.js";
import { MissingLinter } from "./tools/run.js";
import { checkFormatting } from "./tools/rustfmt.js";

function messageOf(error) {
  return error instanceof Error ? error.message : String(error);
}

async function sourceProblems(root, base, files) {
  const violations = await findSourceViolations(root, files);
  const isChanged = createLineFilter(root, base);
  const problems = [];
  for (const violation of violations) {
    if (await isChanged(violation)) {
      problems.push(`${violation.file}:${violation.line}: ${violation.rule}: ${violation.message}`);
    }
  }
  return problems;
}

export async function checkRepository(cwd = process.cwd()) {
  const root = await repositoryRoot(cwd);
  const base = await comparisonBase(root);
  const files = await changedFiles(root, base);
  if (files.length === 0) {
    return { problems: [], errors: [], notes: [] };
  }
  const outcomes = await Promise.allSettled([
    checkFormatting(root, files),
    scanAstGrep(root, files),
    checkLengths(root, files),
    sourceProblems(root, base, files),
  ]);
  const problems = [];
  const errors = [];
  // Two checks need ast-grep, and one note about it is enough.
  const notes = new Set();
  for (const outcome of outcomes) {
    if (outcome.status === "fulfilled") {
      problems.push(...outcome.value);
    } else if (outcome.reason instanceof MissingLinter) {
      notes.add(outcome.reason.message);
    } else {
      errors.push(messageOf(outcome.reason));
    }
  }
  return { problems, errors, notes: [...notes] };
}
