import { closeSync, openSync, writeSync } from "node:fs";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { createInterface } from "node:readline";
import {
  changedFiles,
  changedRangesFor,
  comparisonBase,
  contentAtBase,
  createLineFilter,
  renamedFiles,
  repositoryRoot,
} from "../src/git.js";
import { CODE_RULES, messageText, ruleForCode } from "../src/code-rules.js";
import { coveredRanges, forbidsRule } from "../src/lint-levels.js";
import {
  COGNITIVE_LIMIT_MESSAGE,
  cognitiveComplexityLimitLines,
} from "../src/rust/attribute-limits.js";
import { findItems, smallestItemContaining } from "../src/rust/items.js";
import { createTestCodeChecker, lineInRanges, testLineRanges } from "../src/rust/test-code.js";

// Reads the JSON messages of cargo and fails if a rule has a finding on a line, or in an item,
// that differs from the commit in the first argument. script/check-code-rules makes the compiler
// report these findings although an attribute allows them, so no attribute helps here.

function ruleFor(message) {
  if (message.level !== "warning") {
    return null;
  }
  return ruleForCode(message.code?.code);
}

// The folder that the compiler's paths start from, if it isn't the repository: a workspace of its own.
const COMPILER_ROOT = process.env.COMPILER_ROOT ?? ".";

function inRepository(root, file) {
  return path.relative(root, path.resolve(root, COMPILER_ROOT, file));
}

/** Where the code stands, and if a macro wrote it, also every place that calls the macro. */
function places(root, message) {
  const found = [];
  for (const primary of (message.spans ?? []).filter((span) => span.is_primary)) {
    for (let span = primary; span; span = span.expansion?.span) {
      const file = inRepository(root, span.file_name);
      found.push({ file, line: span.line_start, endLine: span.line_end });
    }
  }
  return found;
}

/** The secondary spans that label the parts that make a finding new, expanded like `places`. */
function labeledPlaces(root, message) {
  const found = [];
  for (const label of (message.spans ?? []).filter((span) => !span.is_primary)) {
    for (let span = label; span; span = span.expansion?.span) {
      const file = inRepository(root, span.file_name);
      if (file.startsWith("..")) {
        continue;
      }
      found.push({
        file,
        line: span.line_start,
        endLine: span.line_end,
        columnStart: span.column_start,
        columnEnd: span.column_end,
      });
    }
  }
  return found;
}

// A `fn` line counts only when it is shaped like a method: indented
// (a free function at column 0 that merely moved in a hunk is not one), and
// either carrying a `self` receiver or continuing onto the next lines, which
// a one-line `fn f() {}` never does.
function fnNameOnLine(line) {
  const match = /^[ \t]+(?:pub(?:\([^)]*\))?\s+)?(?:const\s+|async\s+|unsafe\s+|default\s+|extern\s+"[^"]*"\s+|extern\s+)*(?:const\s+)?fn\s+(?:r#)?([A-Za-z_][A-Za-z0-9_]*)\s*(<[^>(]*>)?\s*\(/.exec(line);
  if (match && (/\bself\b/.test(line) || !/\)\s*\{?\s*$/.test(line) || /\)\s*(?:->|where|;)/.test(line))) {
    return match[1];
  }
  return null;
}

function fnEntriesOnLines(lines, firstLine) {
  const entries = [];
  lines.forEach((line, index) => {
    const name = fnNameOnLine(line);
    if (name !== null) {
      entries.push({ name, line: firstLine + index });
    }
  });
  return entries;
}

function labelName(source, label) {
  const line = source.split("\n")[label.line - 1] ?? "";
  const sliced = [...line].slice(label.columnStart - 1, label.columnEnd - 1).join("").replace(/^r#/, "");
  if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(sliced)) {
    return sliced;
  }
  return fnNameOnLine(line) ?? (sliced.length > 0 ? sliced : null);
}

/** Whether an item found by `findItems` is an `impl` or a `trait` (attributes above it skipped). */
function isImplOrTraitItem(lines, item) {
  let lineNumber = item.startLine;
  while (lineNumber <= item.endLine && (lines[lineNumber - 1] ?? "").trimStart().startsWith("#[")) {
    lineNumber += 1;
  }
  return /^\s*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+|default\s+)*(?:impl|trait)\b/.test(lines[lineNumber - 1] ?? "");
}

/** The item above the smallest one containing `line` — the `impl` or `trait` a method belongs to. */
function outerItemOf(items, line) {
  const containing = items
    .filter((item) => item.startLine <= line && line <= item.endLine)
    .sort((a, b) => a.endLine - a.startLine - (b.endLine - b.startLine));
  return containing[1] ?? containing[0] ?? null;
}

function itemKey(file, item) {
  return `${file}:${item.startLine}:${item.endLine}`;
}

function mapOldToNew(ranges, oldLine) {
  let delta = 0;
  for (const range of ranges) {
    if (oldLine < range.oldStart) {
      return oldLine + delta;
    }
    if (oldLine <= range.oldEnd && range.removed > 0) {
      return range.start;
    }
    delta += range.added - range.removed;
  }
  return oldLine + delta;
}

function mapNewToOld(ranges, newLine) {
  let delta = 0;
  for (const range of ranges) {
    if (range.added > 0 && newLine >= range.start && newLine <= range.end) {
      return null;
    }
    const followingNewLine = range.added > 0 ? range.end + 1 : range.start + 1;
    if (newLine < followingNewLine) {
      return newLine - delta;
    }
    delta += range.added - range.removed;
  }
  return newLine - delta;
}

/** Whether a base `impl`/`trait` range and a current one are the same block, by their mapped lines. */
function itemsCorrespond(ranges, baseItem, newItem) {
  if (ranges === null) {
    return false;
  }
  if (baseItem.startLine === newItem.startLine && baseItem.endLine === newItem.endLine) {
    return true;
  }
  const within = (line, item) => line !== null && item.startLine <= line && line <= item.endLine;
  return (
    within(mapOldToNew(ranges, baseItem.startLine), newItem) ||
    within(mapOldToNew(ranges, baseItem.endLine), newItem) ||
    within(mapNewToOld(ranges, newItem.startLine), baseItem) ||
    within(mapNewToOld(ranges, newItem.endLine), baseItem)
  );
}

async function readMessages(onViolation, onError) {
  let sawError = false;
  const recorded = process.env.CODE_RULES_MESSAGES;
  let descriptor = null;
  if (recorded !== undefined && recorded !== "") {
    descriptor = openSync(recorded, "w");
  }
  try {
    for await (const line of createInterface({ input: process.stdin })) {
      if (descriptor !== null) {
        writeSync(descriptor, `${line}\n`);
      }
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
      const { reason, message, target } = parsed;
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
        onViolation(message, rule, target?.src_path);
      } else if (typeof onError === "function") {
        onError(message);
      }
    }
  } finally {
    if (descriptor !== null) {
      closeSync(descriptor);
    }
  }
  return sawError;
}

async function main() {
  const root = await repositoryRoot(process.cwd());
  const base = await comparisonBase(root, process.argv[2]);
  const violations = new Map();
  const sawCompilerError = await readMessages((message, rule, crateRoot) => {
    const key = message.rendered ?? `${rule.name}:${JSON.stringify(places(root, message))}`;
    if (!violations.has(key)) {
      violations.set(key, { message, rule, crateRoot });
    }
  });
  if (sawCompilerError) {
    process.exitCode = 1;
  }
  const files = new Set(await changedFiles(root, base));
  const isChangedLine = createLineFilter(root, base);
  const renamed = await renamedFiles(root, base);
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

  const isTestCode = createTestCodeChecker(root, sourceOf);

  async function newThresholdExemptions() {
    const found = [];
    for (const file of [...files].sort()) {
      const source = await sourceOf(file);
      if (source === null) {
        continue;
      }
      for (const line of cognitiveComplexityLimitLines(source)) {
        if (await isChangedLine({ file, line, endLine: line })) {
          found.push({ file, line });
        }
      }
    }
    return found;
  }

  const baseCache = new Map();

  async function baseSourceOf(file) {
    if (!baseCache.has(file)) {
      const formerName = renamed.get(file) ?? file;
      baseCache.set(file, contentAtBase(root, base, formerName));
    }
    return baseCache.get(file);
  }

  // For a rule with scope "labels" the finding stands at its primary span,
  // but it is new only when a labelled method of *this* type or trait was
  // added. The compiler already decided which methods belong to the finding,
  // so no `impl`/type name is matched: the count is compared per enclosing
  // `impl`/`trait` block, the block the compiler's labels fall in. A labelled
  // method on an added line is new unless the same block in the base had a
  // method of the same name that was removed or displaced (an edit or a
  // rename of the block's own method, or a move within it), or unless the
  // base counted no method for that block at all in a way that cannot be
  // reconciled — in every other case a removal from any other block, type,
  // trait or file in the same file does not suppress it. A change to the
  // item at the primary span alone — a new field, say — is not new by itself;
  // a new type is covered because its blocks have no base counterpart.
  async function isNewLabeledFinding(message) {
    const labels = labeledPlaces(root, message);
    const byFile = new Map();
    for (const label of labels) {
      if (!files.has(label.file)) {
        continue;
      }
      if (!byFile.has(label.file)) {
        byFile.set(label.file, []);
      }
      byFile.get(label.file).push(label);
    }
    for (const [file, fileLabels] of byFile) {
      const source = await sourceOf(file);
      if (source === null) {
        return true;
      }
      const sourceLines = source.split("\n");
      const items = findItems(source);
      const ranges = await rangesOf(file);
      const baseSource = await baseSourceOf(file);
      if (baseSource === null) {
        return true;
      }
      const baseLines = baseSource.split("\n");
      const baseItems = findItems(baseSource);
      const blocks = new Map();
      for (const label of fileLabels) {
        if (!(await isChangedLine(label))) {
          continue;
        }
        const item = outerItemOf(items, label.line);
        const key = item === null ? `${file}:top` : itemKey(file, item);
        if (!blocks.has(key)) {
          blocks.set(key, { item, added: [] });
        }
        blocks.get(key).added.push(labelName(source, label));
      }
      for (const { item: newItem, added } of blocks.values()) {
        if (newItem === null || !isImplOrTraitItem(sourceLines, newItem)) {
          return true;
        }
        const baseItem = baseItems.find(
          (candidate) =>
            isImplOrTraitItem(baseLines, candidate) && itemsCorrespond(ranges, candidate, newItem),
        );
        if (baseItem === undefined) {
          return true;
        }
        const baseFn = fnEntriesOnLines(baseLines.slice(baseItem.startLine - 1, baseItem.endLine), baseItem.startLine);
        const baseNames = new Map();
        for (const entry of baseFn) {
          if (!baseNames.has(entry.name)) {
            baseNames.set(entry.name, []);
          }
          baseNames.get(entry.name).push(entry.line);
        }
        // The `fn` lines of this block that the change removed. Each one can
        // excuse exactly one added label, whether the name was kept (an edited
        // signature or a move) or changed (a rename): a name match on a
        // removed line must take its own line out of this pool, or an
        // unrelated new method would reuse it and be excused as well.
        const removedLines = new Set(
          baseFn
            .filter((entry) =>
              (ranges ?? []).some(
                (range) => range.removed > 0 && range.oldStart <= entry.line && entry.line <= range.oldEnd,
              ),
            )
            .map((entry) => entry.line),
        );
        // Name matches first, whatever order the labels came in: an edited or
        // moved method takes its own removed line, leaving the rest of the
        // pool for renames of methods whose name is no longer found.
        let unmatched = 0;
        for (const name of added) {
          const lines = name === null ? undefined : baseNames.get(name);
          if (lines !== undefined && lines.length > 0) {
            const removedIndex = lines.findIndex((line) => removedLines.has(line));
            const [line] = lines.splice(removedIndex >= 0 ? removedIndex : 0, 1);
            if (removedIndex >= 0) {
              removedLines.delete(line);
            }
          } else {
            unmatched += 1;
          }
        }
        for (; unmatched > 0; unmatched -= 1) {
          if (removedLines.size > 0) {
            removedLines.delete(removedLines.values().next().value);
            continue;
          }
          return true;
        }
      }
    }
    return false;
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

  /** A `forbid` of the crate holds on every line: the forced warning took its error away. */
  async function isForbidden(rule, crateRoot) {
    if (rule.tool !== "clippy" || crateRoot === undefined) {
      return false;
    }
    const source = await sourceOf(path.relative(root, crateRoot));
    return source !== null && forbidsRule(source, rule.name);
  }

  /** Whether an `allow` or `expect` covered this unchanged line before, and none does now. */
  async function lostItsCover(rule, place) {
    const source = await sourceOf(place.file);
    const ranges = await rangesOf(place.file);
    const baseSource = await baseSourceOf(place.file);
    if (source === null || ranges === null || baseSource === null) {
      return false;
    }
    const oldLine = mapNewToOld(ranges, place.line);
    return (
      oldLine !== null &&
      !lineInRanges(coveredRanges(source, rule.name), place.line) &&
      lineInRanges(coveredRanges(baseSource, rule.name), oldLine)
    );
  }

  const counts = new Map();
  let total = 0;
  const newExemptions = await newThresholdExemptions();
  for (const { message, rule, crateRoot } of violations.values()) {
    const primary = places(root, message);
    const candidates = primary.filter(({ file }) => files.has(file));
    let triggeringPlace = (await isForbidden(rule, crateRoot)) ? (primary[0] ?? null) : null;
    for (const place of triggeringPlace === null ? candidates : []) {
      if (!rule.tests && (await isTestCode(place))) {
        continue;
      }
      const changed =
        rule.scope === "labels"
          ? await isNewLabeledFinding(message)
          : rule.scope === "item"
            ? await isNewItemPlace(place)
            : (await isChangedLine(place)) || (rule.denied === true && (await lostItsCover(rule, place)));
      if (changed) {
        triggeringPlace = place;
        break;
      }
    }
    if (triggeringPlace === null && rule.scope === "labels") {
      for (const place of primary) {
        if (files.has(place.file)) {
          continue;
        }
        if (!rule.tests && (await isTestCode(place))) {
          continue;
        }
        if (await isNewLabeledFinding(message)) {
          triggeringPlace = place;
          break;
        }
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
  for (const place of newExemptions) {
    process.stderr.write(
      `error: ${place.file}:${place.line}: new_exemption: ${COGNITIVE_LIMIT_MESSAGE}\n`,
    );
    counts.set("new_exemption", (counts.get("new_exemption") ?? 0) + 1);
    total += 1;
  }
  if (total > 0) {
    for (const rule of CODE_RULES) {
      const count = counts.get(rule.name) ?? 0;
      if (count > 0) {
        process.stderr.write(`error: ${count} finding${count === 1 ? "" : "s"} of ${rule.name}\n`);
      }
    }
    const exemptionCount = counts.get("new_exemption") ?? 0;
    if (exemptionCount > 0) {
      process.stderr.write(
        `error: ${exemptionCount} finding${exemptionCount === 1 ? "" : "s"} of new_exemption\n`,
      );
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
