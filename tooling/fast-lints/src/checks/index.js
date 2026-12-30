import { existsSync, readFileSync, realpathSync } from "node:fs";
import path from "node:path";
import { loadClippyConfig } from "../config/clippy.js";
import { collectRuleExemptions } from "../rust/attributes.js";
import { byteIndexMap, containsSpan, decodeRange, scanRustSyntax } from "../rust/syntax.js";
import { createModuleTestResolver } from "../rust/test-modules.js";
import { findDisallowedMethodsViolations } from "./disallowed-methods.js";
import { findExcessiveNestingViolations } from "./excessive-nesting.js";
import { findNewExemptions } from "./new-exemptions.js";
import { findPanics } from "./panics.js";
import { findTooManyLinesViolations } from "./too-many-lines.js";
import { findUnwrapUsedViolations } from "./unwrap-used.js";

// Cargo builds these folders on their own, never into the app.
const OUTSIDE_THE_APP = /(^|\/)(tests|benches|examples)\//;
const CONST_KINDS = new Set(["const_item", "static_item", "const_block"]);

function canonicalPath(value) {
  return existsSync(value) ? realpathSync(value) : value;
}

function toPosix(value) {
  return value.split(path.sep).join("/");
}

function resolveRepoFile(root, file) {
  if (typeof file !== "string" || file.length === 0) {
    throw new Error("path is missing");
  }
  const absoluteRoot = canonicalPath(path.resolve(root));
  const absolutePath = canonicalPath(path.isAbsolute(file) ? path.resolve(file) : path.resolve(absoluteRoot, file));
  const relativePath = path.relative(absoluteRoot, absolutePath);
  if (
    relativePath === "" ||
    relativePath === ".." ||
    relativePath.startsWith(`..${path.sep}`) ||
    path.isAbsolute(relativePath)
  ) {
    throw new Error(`path is outside the repository root: ${file}`);
  }
  return {
    root: absoluteRoot,
    absolutePath,
    file: toPosix(relativePath),
  };
}

function prepareFile(root, file, configCache) {
  const resolved = resolveRepoFile(root, file);
  const config = loadClippyConfig(resolved.root, resolved.absolutePath, resolved.file, configCache);
  let buffer;
  try {
    buffer = readFileSync(resolved.absolutePath);
  } catch (error) {
    throw new Error(`cannot read ${resolved.file}: ${error.message}`);
  }
  return {
    ...resolved,
    identity: realpathSync(resolved.absolutePath),
    config,
    buffer,
  };
}

function createContext({ file, absolutePath, buffer, nodes, config, moduleResolver }) {
  const source = buffer.toString("utf8");
  const byteIndex = byteIndexMap(source, buffer.length);
  const ranges = new Map();
  const indexRange = (node) => {
    let range = ranges.get(node);
    if (range === undefined) {
      range = { start: byteIndex[node.start], end: byteIndex[node.end] };
      ranges.set(node, range);
    }
    return range;
  };
  const { exemptions, testRanges } = collectRuleExemptions({ source, buffer, nodes, indexRange });
  const constRanges = nodes.filter((node) => CONST_KINDS.has(node.kind)).map((node) => indexRange(node));
  let testModule;
  const isTestModuleFile = () => {
    testModule ??= moduleResolver.isTestModuleFile(absolutePath);
    return testModule;
  };
  return {
    file,
    absolutePath,
    buffer,
    config,
    nodes,
    indexRange,
    decode: (node) => decodeRange(buffer, node.start, node.end),
    isExempt: (rule, range) => exemptions.get(rule).some((target) => containsSpan(target, range)),
    isTestCode: (range) =>
      testRanges.some((target) => containsSpan(target, range)) || OUTSIDE_THE_APP.test(file) || isTestModuleFile(),
    isInConstContext: (range) => constRanges.some((target) => containsSpan(target, range)),
  };
}

function analyzeFile(data) {
  const context = createContext(data);
  const violations = [
    ...findTooManyLinesViolations(context),
    ...findExcessiveNestingViolations(context),
    ...findUnwrapUsedViolations(context),
    ...findPanics(context),
    ...findNewExemptions(context),
    ...findDisallowedMethodsViolations(context),
  ];
  violations.sort(
    (left, right) => left.line - right.line || left.column - right.column || left.rule.localeCompare(right.rule),
  );
  return violations.map(({ column, ...violation }) => violation);
}

export async function findSourceViolations(root, files) {
  if (!Array.isArray(files)) {
    throw new Error("files must be an array");
  }
  const canonicalRoot = canonicalPath(path.resolve(root));
  if (files.length === 0) {
    return [];
  }
  const configCache = new Map();
  const prepared = files.map((file) => prepareFile(canonicalRoot, file, configCache));
  const disallowedPaths = prepared.flatMap((entry) => entry.config.disallowedMethods.map((method) => method.path));
  const absoluteFiles = [...new Set(prepared.map((entry) => entry.absolutePath))];
  const nodes = await scanRustSyntax(canonicalRoot, absoluteFiles, disallowedPaths);
  const nodesByFile = new Map();
  for (const node of nodes) {
    const identity = realpathSync(node.file);
    const existing = nodesByFile.get(identity);
    if (existing === undefined) {
      nodesByFile.set(identity, [node]);
    } else {
      existing.push(node);
    }
  }
  const moduleResolver = createModuleTestResolver(canonicalRoot);
  return prepared.flatMap((entry) =>
    analyzeFile({
      file: entry.file,
      absolutePath: entry.absolutePath,
      buffer: entry.buffer,
      nodes: nodesByFile.get(entry.identity) ?? [],
      config: entry.config,
      moduleResolver,
    }).map((violation) => ({ file: entry.file, ...violation })),
  );
}
