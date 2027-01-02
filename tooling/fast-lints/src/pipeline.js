import { findSourceViolations } from "./checks/index.js";
import { findRuleLoosening } from "./checks/rule-loosening.js";
import { findNewToolFiles, withoutMovedExemptions } from "./checks/new-exemptions.js";
import { changedFiles, comparisonBase, createLineFilter, removedLines, repositoryRoot } from "./git.js";
import { scanAstGrep } from "./tools/ast-grep.js";
import { checkComplexity } from "./tools/lizard.js";
import { checkLengths } from "./tools/loq.js";
import { MissingLinter, run } from "./tools/run.js";
import { checkFormatting } from "./tools/rustfmt.js";
import { uiSourceProblems } from "./ui-source-rules.js";

// The tests of our Dylint lints: wrong code on purpose, which no part of the app contains.
const SAMPLES_OF_LINTS = /^tooling\/lints\/(ui|test_fixture)\//;

function messageOf(error) {
  return error instanceof Error ? error.message : String(error);
}

async function sourceProblems(root, base, files, isCi) {
  const violations = (await findSourceViolations(root, files)).filter(
    // In CI Clippy knows the types.
    (violation) => !(isCi && violation.dependsOnType),
  );
  const isChanged = createLineFilter(root, base);
  const added = [];
  for (const violation of violations) {
    if (await isChanged(violation)) {
      added.push(violation);
    }
  }
  return withoutMovedExemptions(added, await removedLines(root, base)).map(
    ({ file, line, rule, message }) => `${file}:${line}: ${rule}: ${message}`,
  );
}

async function gitFiles(root, args) {
  const { status, stdout, stderr } = await run("git", args, { cwd: root });
  if (status !== 0) {
    const detail = [stdout.trim(), stderr.trim()].filter((text) => text.length > 0).join("\n");
    throw new Error(`git ${args[0]} failed${detail.length > 0 ? `: ${detail}` : ` with status ${status}`}`);
  }
  return stdout.split("\0").filter((file) => file.length > 0);
}

async function toolFileProblems(root, base) {
  const diffArgs =
    base === null
      ? ["diff", "--cached", "--name-only", "--diff-filter=A", "-z"]
      : ["diff", "--name-only", "--diff-filter=A", "-z", base];
  const added = await gitFiles(root, diffArgs);
  const untrackedFiles = await gitFiles(root, ["ls-files", "--others", "--exclude-standard", "-z"]);
  return findNewToolFiles([...added, ...untrackedFiles]).map(
    ({ file, line, rule, message }) => `${file}:${line}: ${rule}: ${message}`,
  );
}

/**
 * Compares with the place where the branch left `main`. CI names the commit in `against`, and it has
 * steps of its own for the formatting and the length of files.
 */
export async function checkRepository(cwd = process.cwd(), against = undefined) {
  const root = await repositoryRoot(cwd);
  const base = await comparisonBase(root, against);
  const files = await changedFiles(root, base);
  const loosening = findRuleLoosening(root, base).catch((error) => [messageOf(error)]);
  if (files.length === 0) {
    // A change of the rules, or one that only deletes files, has no changed Rust file.
    const [toolFiles, looseningProblems] = await Promise.all([
      toolFileProblems(root, base),
      loosening,
    ]);
    return { problems: [...(await uiSourceProblems(root)), ...toolFiles, ...looseningProblems], errors: [], notes: [] };
  }
  const isCi = against !== undefined;
  const sources = files.filter((file) => !SAMPLES_OF_LINTS.test(file));
  const isChanged = createLineFilter(root, base);
  const outcomes = await Promise.allSettled([
    ...(isCi ? [] : [checkFormatting(root, sources), checkLengths(root, files)]),
    checkComplexity(root, sources, isChanged),
    scanAstGrep(root, sources),
    sourceProblems(root, base, sources, isCi),
    toolFileProblems(root, base),
    loosening,
    uiSourceProblems(root),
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
