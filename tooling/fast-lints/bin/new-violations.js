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
import { CODE_RULES, ruleForCode } from "../src/code-rules.js";
import { run } from "../src/tools/run.js";
import { findItems, smallestItemContaining } from "../src/rust/items.js";
import { createModuleTestResolver } from "../src/rust/test-modules.js";
import { lineInRanges, testLineRanges } from "../src/rust/test-code.js";

// Reads the JSON messages of cargo and fails if a rule has a finding on a line, or in an item,
// that differs from the commit in the first argument. script/check-code-rules makes the compiler
// report these findings although an attribute allows them, so no attribute helps here.

function ruleFor(message) {
  if (message.level !== "warning" && message.level !== "error") {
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

/** The secondary spans that label the parts that make a finding new, expanded like `places`. */
function labeledPlaces(root, message) {
  const found = [];
  for (const label of (message.spans ?? []).filter((span) => !span.is_primary)) {
    for (let span = label; span; span = span.expansion?.span) {
      const file = path.relative(root, path.resolve(root, span.file_name));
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
    const rule = ruleFor(message);
    if (message.level === "error" && rule === null) {
      sawError = true;
      process.stderr.write(typeof message.rendered === "string" ? message.rendered : `${message.message ?? ""}\n`);
      continue;
    }
    if (rule !== null) {
      onViolation(message, rule, parsed);
    } else if (typeof onError === "function") {
      onError(message);
    }
  }
  return sawError;
}

async function main() {
  const root = await repositoryRoot(process.cwd());
  // `--all` reports every finding and no comparison with a commit: an old,
  // untouched rule break counts there, though it passes the normal runs.
  const arguments_ = process.argv.slice(2);
  const all = arguments_.includes("--all");
  const baseArgument = all ? undefined : arguments_.find((argument) => argument !== "--all");
  const base = all ? null : await comparisonBase(root, baseArgument);
  const violations = new Map();
  const sawCompilerError = await readMessages((message, rule, parsed) => {
    const key = message.rendered ?? `${rule.name}:${JSON.stringify(places(root, message))}`;
    if (!violations.has(key)) {
      violations.set(key, { message, rule, level: message.level, parsed });
    }
  });
  if (sawCompilerError) {
    process.exitCode = 1;
  }
  const files = all
    ? new Set(
        (await run("git", ["ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "*.rs"], {
          cwd: root,
        })).stdout
          .split("\0")
          .filter((file) => file.length > 0),
      )
    : new Set(await changedFiles(root, base));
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

  // The crate of a file, from the manifests Cargo reports. In `--all` the table
  // counts the crates of each rule; outside a workspace there is none and the
  // file itself stands in the table.
  const packagesByFile = new Map();
  if (all) {
    let metadata = null;
    try {
      const { status, stdout } = await run("cargo", ["metadata", "--no-deps", "--format-version", "1"], {
        cwd: root,
        timeoutMs: 120000,
      });
      if (status !== 0) {
        throw new Error("cargo metadata failed");
      }
      metadata = JSON.parse(stdout);
    } catch {
      // No workspace here (a test repo, or the crate outside the workspace):
      // the table then names the file itself instead of its crate.
      metadata = null;
    }
    const members = new Set(metadata?.workspace_members ?? []);
    const roots = (metadata?.packages ?? [])
      .filter((found) => members.has(found.id))
      .map((found) => ({
        name: found.name,
        directory: path.relative(root, path.dirname(found.manifest_path)),
      }))
      .sort((a, b) => b.directory.length - a.directory.length);
    for (const file of files) {
      const owner = roots.find(
        (candidate) => file === candidate.directory || file.startsWith(`${candidate.directory}/`),
      );
      packagesByFile.set(file, owner ? owner.name : file);
    }
  }

  const counts = new Map();
  const cratesByRule = new Map();
  let total = 0;
  for (const { message, rule, level } of violations.values()) {
    const primary = places(root, message);
    const candidates = primary.filter(({ file }) => files.has(file));
    let triggeringPlace = null;
    for (const place of candidates) {
      if (!rule.tests && (await isTestCode(place))) {
        continue;
      }
      const changed = all
        ? true
        : rule.scope === "labels"
          ? await isNewLabeledFinding(message)
          : rule.scope === "item"
            ? await isNewItemPlace(place)
            : await isChangedLine(place);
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
      // A finding Clippy reports as an error (a rule the workspace denies and
      // this change did not touch) still fails the run, as an ordinary warning
      // of --deny warnings would.
      if (level === "error") {
        const rendered = typeof message.rendered === "string" ? message.rendered : "";
        if (rendered !== "") {
          process.stderr.write(rendered.endsWith("\n") ? rendered : `${rendered}\n`);
        }
        counts.set(rule.name, (counts.get(rule.name) ?? 0) + 1);
        total += 1;
      }
      continue;
    }
    const place = triggeringPlace;
    const rendered = typeof message.rendered === "string" ? message.rendered : "";
    const excerpt = rendered.includes("\n") ? `\n${rendered.slice(rendered.indexOf("\n") + 1)}` : "";
    process.stderr.write(
      `error: ${place.file}:${place.line}: ${rule.name}: ${messageText(message)}. ${rule.fix}${excerpt.endsWith("\n") || excerpt === "" ? excerpt : `${excerpt}\n`}`,
    );
    counts.set(rule.name, (counts.get(rule.name) ?? 0) + 1);
    if (!cratesByRule.has(rule.name)) {
      cratesByRule.set(rule.name, new Set());
    }
    cratesByRule.get(rule.name).add(packagesByFile.get(place.file) ?? place.file);
    total += 1;
  }
  if (all) {
    const lines = ["| rule | places | crates |", "| --- | --- | --- |"];
    for (const rule of CODE_RULES) {
      const count = counts.get(rule.name) ?? 0;
      const crates = [...(cratesByRule.get(rule.name) ?? [])].sort().join(", ");
      lines.push(`| ${rule.name} | ${count} | ${crates} |`);
    }
    lines.push(`| total | ${total} | |`);
    process.stderr.write(`${lines.join("\n")}\n`);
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
