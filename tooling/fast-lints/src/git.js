import { realpathSync } from "node:fs";
import { lstat } from "node:fs/promises";
import path from "node:path";
import { run } from "./tools/run.js";

const HUNK_HEADER = /^@@ -\S+ \+(\d+)(?:,(\d+))? @@/gm;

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

export async function comparisonBase(root) {
  const mergeBase = await gitValue(root, ["merge-base", "HEAD", "origin/main"]);
  if (mergeBase !== null) {
    return mergeBase;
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

export async function changedRanges(root, base, file) {
  if (base === null) {
    return null;
  }
  const exists = await gitOutput(root, ["cat-file", "-e", `${base}:./${file}`]);
  if (exists === null) {
    return null;
  }
  const diff = await gitOutput(root, ["diff", "--no-color", "--no-ext-diff", "-U0", base, "--", file]);
  if (diff === null) {
    throw new Error(`failed to diff ${file}`);
  }
  return [...diff.matchAll(HUNK_HEADER)]
    .map(([, start, count]) => ({ start: Number(start), count: Number(count ?? 1) }))
    .filter((hunk) => hunk.count > 0)
    .map((hunk) => ({ start: hunk.start, end: hunk.start + hunk.count - 1 }));
}

export function createLineFilter(root, base) {
  const rangesByFile = new Map();
  return async ({ file, line, endLine }) => {
    if (!rangesByFile.has(file)) {
      rangesByFile.set(file, changedRanges(root, base, file));
    }
    const ranges = await rangesByFile.get(file);
    return ranges === null || ranges.some((range) => line <= range.end && endLine >= range.start);
  };
}
