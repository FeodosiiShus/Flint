import { realpathSync } from "node:fs";
import { lstat } from "node:fs/promises";
import path from "node:path";
import { run } from "./tools/run.js";

const HUNK_HEADER = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm;

async function gitOutput(root, args) {
  const { status, stdout } = await run("git", args, { cwd: root });
  return status === 0 ? stdout : null;
}

async function gitValue(root, args) {
  const output = await gitOutput(root, args);
  const value = output === null ? "" : output.trim();
  return value.length > 0 ? value : null;
}

function splitNul(output) {
  return output.split("\0").filter((file) => file.length > 0);
}

async function isRegularFile(root, file) {
  try {
    const stats = await lstat(path.join(root, file));
    return stats.isFile() && !stats.isSymbolicLink();
  } catch (error) {
    if (error.code === "ENOENT" || error.code === "ENOTDIR") {
      return false;
    }
    throw error;
  }
}

export async function repositoryRoot(cwd) {
  const root = await gitValue(cwd, ["rev-parse", "--show-toplevel"]);
  if (root === null) {
    throw new Error(`not a git repository: ${cwd}`);
  }
  return realpathSync(root);
}

/** The commit where HEAD left `against`. Without an argument that is `origin/main`, if there is one. */
export async function comparisonBase(root, against) {
  const mergeBase = await gitValue(root, ["merge-base", "HEAD", against ?? "origin/main"]);
  if (mergeBase !== null) {
    return mergeBase;
  }
  if (against !== undefined) {
    throw new Error(`HEAD has no commit in common with ${against}`);
  }
  return gitValue(root, ["rev-parse", "--verify", "HEAD"]);
}

export async function changedFiles(root, base) {
  const diffArgs =
    base === null
      ? ["diff", "--cached", "--name-only", "--diff-filter=ACMR", "-z", "--", "*.rs"]
      : ["diff", "--name-only", "--diff-filter=ACMR", "-z", base, "--", "*.rs"];
  const [tracked, untracked] = await Promise.all([
    gitOutput(root, diffArgs),
    gitOutput(root, ["ls-files", "--others", "--exclude-standard", "-z", "--", "*.rs"]),
  ]);
  if (tracked === null) {
    throw new Error("failed to list changed files");
  }
  if (untracked === null) {
    throw new Error("failed to list untracked files");
  }
  const files = [...new Set([...splitNul(tracked), ...splitNul(untracked)])];
  const present = await Promise.all(files.map(async (file) => ((await isRegularFile(root, file)) ? file : null)));
  return present.filter((file) => file !== null);
}

/** The former name of each renamed file, by its new name. */
export async function renamedFiles(root, base) {
  if (base === null) {
    return new Map();
  }
  const output = await gitOutput(root, ["diff", "--name-status", "-M", "--diff-filter=R", "-z", base, "--", "*.rs"]);
  if (output === null) {
    throw new Error("failed to list renamed files");
  }
  const fields = splitNul(output);
  const renamed = new Map();
  for (let index = 0; index + 2 < fields.length; index += 3) {
    renamed.set(fields[index + 2], fields[index + 1]);
  }
  return renamed;
}

export async function changedRangesFor(root, base, file, formerName) {
  if (base === null) {
    return null;
  }
  const exists = await gitOutput(root, ["cat-file", "-e", `${base}:./${formerName}`]);
  if (exists === null) {
    return null;
  }
  const diffArgs = ["diff", "--no-color", "--no-ext-diff", "-M", "-U0", base, "--", formerName, file];
  const diff = await gitOutput(root, diffArgs);
  if (diff === null) {
    throw new Error(`failed to diff ${file}`);
  }
  return [...diff.matchAll(HUNK_HEADER)]
    .map(([, oldStart, oldCountRaw, start, countRaw]) => ({
      start: Number(start),
      end: Number(start) + Number(countRaw ?? 1) - 1,
      oldStart: Number(oldStart),
      oldEnd: Number(oldStart) + Number(oldCountRaw ?? 1) - 1,
      added: Number(countRaw ?? 1),
      removed: Number(oldCountRaw ?? 1),
    }))
    .filter((hunk) => hunk.added > 0 || hunk.removed > 0);
}

/** The text of every line of Rust that was removed since `base`. */
export async function removedLines(root, base) {
  if (base === null) {
    return [];
  }
  const diff = await gitOutput(root, ["diff", "--no-color", "--no-ext-diff", "-U0", base, "--", "*.rs"]);
  if (diff === null) {
    throw new Error("failed to list removed lines");
  }
  return diff.split("\n").filter((line) => line.startsWith("-") && !line.startsWith("--- "));
}

/** The text of `file` at `base`, or null when the file did not exist there. */
export async function contentAtBase(root, base, file) {
  if (base === null) {
    return null;
  }
  return gitOutput(root, ["show", `${base}:./${file}`]);
}

export function createLineFilter(root, base) {
  const rangesByFile = new Map();
  let renamed;
  return async ({ file, line, endLine }) => {
    if (!rangesByFile.has(file)) {
      renamed ??= renamedFiles(root, base);
      const formerName = (await renamed).get(file) ?? file;
      rangesByFile.set(file, changedRangesFor(root, base, file, formerName));
    }
    const ranges = await rangesByFile.get(file);
    return (
      ranges === null ||
      ranges.some((range) => range.added > 0 && line <= range.end && endLine >= range.start)
    );
  };
}
