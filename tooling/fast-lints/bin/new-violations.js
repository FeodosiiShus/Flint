import { readFile } from "node:fs/promises";
import path from "node:path";
import { createInterface } from "node:readline";
import {
  changedFiles,
  changedRangesFor,
  comparisonBase,
  createLineFilter,
  renamedFiles,
  repositoryRoot,
} from "../src/git.js";
import { CODE_RULES, ruleForCode } from "../src/code-rules.js";
import { findItems, smallestItemContaining } from "../src/rust/items.js";
import { createModuleTestResolver } from "../src/rust/test-modules.js";
import { lineInRanges, testLineRanges } from "../src/rust/test-code.js";

// Reads the JSON messages of cargo and fails if a rule has a finding on a line, or in an item,
// that differs from the commit in the first argument. script/check-code-rules makes the compiler
// report these findings although an attribute allows them, so no attribute helps here.

function ruleFor(message) {
  if (message.level !== "warning") {
    return null;
  }
  return ruleForCode(message.code?.code);
}

/** Where the code stands, and if a macro wrote it, also every place that calls the macro. */
function places(root, message) {
  const found = [];
  for (const primary of (message.spans ?? []).filter((span) => span.is_primary)) {
    for (let span = primary; span; span = span.expansion?.span) {
      const file = path.relative(root, path.resolve(root, span.file_name));
      found.push({ file, line: span.line_start, endLine: span.line_end });
    }
  }
  return found;
}

function renderedFirstLine(rendered) {
  const first = (rendered ?? "").split("\n")[0] ?? "";
  return first.replace(/^warning/, "error").trim();
}

function messageText(message) {
  const rendered = typeof message.rendered === "string" ? message.rendered : "";
  const first = renderedFirstLine(rendered);
  if (first.length > 0) {
    const prefix = /^(.: )?((?:\S+ )?)(warning|error)(:|$)/.exec(first);
    if (prefix !== null) {
      return first.slice(prefix[0].length).trim();
    }
    return first;
  }
  return typeof message.message === "string" ? message.message.trim() : "";
}

function isInTestFolder(file) {
  const parts = file.split(path.sep);
  return parts.some((part) => ["tests", "benches", "examples"].includes(part));
}

async function readMessages(onViolation, onError) {
  let sawError = false;
  for await (const line of createInterface({ input: process.stdin })) {
    if (!line.startsWith("{")) {
      if (line !== "") process.stderr.write(`${line}\n`);
      continue;
    }
    let parsed;
    try {
      parsed = JSON.parse(line);
    } catch (error) {
      sawError = true;
      process.stderr.write(`error: unreadable JSON from the compiler: ${error.message}\n`);
      continue;
    }
    const { reason, message } = parsed;
    if (reason !== "compiler-message" || message === undefined) {
      continue;
    }
    if (message.level === "error") {
      sawError = true;
      process.stderr.write(typeof message.rendered === "string" ? message.rendered : `${message.message ?? ""}\n`);
      continue;
    }
    const rule = ruleFor(message);
    if (rule !== null) {
      onViolation(message, rule);
    } else if (typeof onError === "function") {
      onError(message);
    }
  }
  return sawError;
}

async function main() {
  const root = await repositoryRoot(process.cwd());
  const base = await comparisonBase(root, process.argv[2]);
  const violations = new Map();
  const sawCompilerError = await readMessages((message, rule) => {
    const key = message.rendered ?? `${rule.name}:${JSON.stringify(places(root, message))}`;
    if (!violations.has(key)) {
      violations.set(key, { message, rule });
    }
  });
  if (sawCompilerError) {
    process.exitCode = 1;
  }
  const files = new Set(await changedFiles(root, base));
  const isChangedLine = createLineFilter(root, base);
  const renamed = await renamedFiles(root, base);
  const testResolver = createModuleTestResolver(root);
  const sourceCache = new Map();
  const rangesCache = new Map();

  async function sourceOf(file) {
    if (!sourceCache.has(file)) {
      const absolute = path.join(root, file);
      let source = null;
      try {
        source = await readFile(absolute, "utf8");
      } catch {
        source = null;
      }
      sourceCache.set(file, source);
    }
    return sourceCache.get(file);
  }

  async function rangesOf(file) {
    if (!rangesCache.has(file)) {
      const formerName = renamed.get(file) ?? file;
      rangesCache.set(file, changedRangesFor(root, base, file, formerName));
    }
    return rangesCache.get(file);
  }

  async function isTestCode(place) {
    if (isInTestFolder(place.file)) {
      return true;
    }
    const absolute = path.join(root, place.file);
    if (testResolver.isTestModuleFile(absolute)) {
      return true;
    }
    const source = await sourceOf(place.file);
    if (source === null) {
      return false;
    }
    return lineInRanges(testLineRanges(source), place.line);
  }

  async function isNewItemPlace(place) {
    const source = await sourceOf(place.file);
    if (source === null) {
      return true;
    }
    const item = smallestItemContaining(findItems(source), place.line);
    if (item === null) {
      return isChangedLine(place);
    }
    const ranges = await rangesOf(place.file);
    if (ranges === null) {
      return true;
    }
    // Old line numbers have to move by the added-minus-removed delta of every hunk before them
    // before they can be compared with the item in the working tree.
    let delta = 0;
    return ranges.some((range) => {
      const before = delta;
      delta += range.added - range.removed;
      if (range.added > 0 && range.start <= item.endLine && range.end >= item.startLine) {
        return true;
      }
      if (range.removed === 0) {
        return false;
      }
      // Compare in old coordinates: map the item back through this hunk, so a deletion
      // above it (however many lines) ends before its first old line, while a deletion
      // inside it overlaps its old range.
      const after = before + range.added - range.removed;
      const followingNewLine = range.added > 0 ? range.end + 1 : range.start + 1;
      const toOldLine = (line) => (line < followingNewLine ? line - before : line - after);
      const deletedEnd = range.oldStart + range.removed - 1;
      return range.oldStart <= toOldLine(item.endLine) && deletedEnd >= toOldLine(item.startLine);
    });
  }

  const counts = new Map();
  let total = 0;
  for (const { message, rule } of violations.values()) {
    const candidates = places(root, message).filter(({ file }) => files.has(file));
    let triggeringPlace = null;
    for (const place of candidates) {
      if (!rule.tests && (await isTestCode(place))) {
        continue;
      }
      const changed =
        rule.scope === "item" ? await isNewItemPlace(place) : await isChangedLine(place);
      if (changed) {
        triggeringPlace = place;
        break;
      }
    }
    if (triggeringPlace === null) {
      continue;
    }
    const place = triggeringPlace;
    const rendered = typeof message.rendered === "string" ? message.rendered : "";
    const excerpt = rendered.includes("\n") ? `\n${rendered.slice(rendered.indexOf("\n") + 1)}` : "";
    process.stderr.write(
      `error: ${place.file}:${place.line}: ${rule.name}: ${messageText(message)}. ${rule.fix}${excerpt.endsWith("\n") || excerpt === "" ? excerpt : `${excerpt}\n`}`,
    );
    counts.set(rule.name, (counts.get(rule.name) ?? 0) + 1);
    total += 1;
  }
  if (total > 0) {
    for (const rule of CODE_RULES) {
      const count = counts.get(rule.name) ?? 0;
      if (count > 0) {
        process.stderr.write(`error: ${count} finding${count === 1 ? "" : "s"} of ${rule.name}\n`);
      }
    }
    process.exitCode = 1;
  } else if (!sawCompilerError) {
    // A run with compiler errors already failed above; an empty run passes.
  }
}

try {
  await main();
} catch (error) {
  process.stderr.write(`error: ${error instanceof Error ? error.message : String(error)}\n`);
  process.exitCode = 1;
}
