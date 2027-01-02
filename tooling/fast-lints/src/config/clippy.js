import { existsSync, readFileSync, statSync } from "node:fs";
import path from "node:path";

export function normalizeDisallowedPath(pathText) {
  const compact = pathText.replace(/\s+/g, "");
  return compact.startsWith("::") ? compact.slice(2) : compact;
}

export const DEFAULT_TOO_MANY_LINES = 100;
export const DEFAULT_EXCESSIVE_NESTING = 0;
export const DEFAULT_COGNITIVE_COMPLEXITY = 25;
const DEFAULT_ALLOW_UNWRAP_IN_TESTS = false;
const DEFAULT_ALLOW_UNWRAP_IN_CONSTS = true;

function isPlainObject(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function hasOwn(object, key) {
  return Object.prototype.hasOwnProperty.call(object, key);
}

function readThreshold(parsed, key, fallback, label) {
  if (!hasOwn(parsed, key)) {
    return fallback;
  }
  const value = parsed[key];
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw new Error(`${label}: ${key} expected a non-negative integer`);
  }
  return value;
}

function readBoolean(parsed, key, fallback, label) {
  if (!hasOwn(parsed, key)) {
    return fallback;
  }
  const value = parsed[key];
  if (typeof value !== "boolean") {
    throw new Error(`${label}: ${key} expected a boolean`);
  }
  return value;
}

function parseMethodEntry(entry, index, label) {
  if (typeof entry === "string") {
    if (entry.length === 0) {
      throw new Error(`${label}: disallowed-methods[${index}] path must not be empty`);
    }
    return { path: normalizeDisallowedPath(entry), reason: undefined, replacement: undefined };
  }
  if (!isPlainObject(entry)) {
    throw new Error(`${label}: disallowed-methods[${index}] expected a string or table`);
  }
  if (typeof entry.path !== "string" || entry.path.length === 0) {
    throw new Error(`${label}: disallowed-methods[${index}].path expected a non-empty string`);
  }
  if (entry.reason !== undefined && typeof entry.reason !== "string") {
    throw new Error(`${label}: disallowed-methods[${index}].reason expected a string`);
  }
  if (entry.replacement !== undefined && typeof entry.replacement !== "string") {
    throw new Error(`${label}: disallowed-methods[${index}].replacement expected a string`);
  }
  if (entry["allow-invalid"] !== undefined && typeof entry["allow-invalid"] !== "boolean") {
    throw new Error(`${label}: disallowed-methods[${index}].allow-invalid expected a boolean`);
  }
  return {
    path: normalizeDisallowedPath(entry.path),
    reason: entry.reason,
    replacement: entry.replacement,
  };
}

function readDisallowedMethods(parsed, label) {
  if (!hasOwn(parsed, "disallowed-methods")) {
    return [];
  }
  const entries = parsed["disallowed-methods"];
  if (!Array.isArray(entries)) {
    throw new Error(`${label}: disallowed-methods expected an array`);
  }
  return entries.map((entry, index) => parseMethodEntry(entry, index, label));
}

function toPosix(value) {
  return value.split(path.sep).join("/");
}

function parseConfigFile(configPath, root) {
  const relativePath = toPosix(path.relative(root, configPath));
  let text;
  try {
    text = readFileSync(configPath, "utf8");
  } catch (error) {
    throw new Error(`${relativePath}: ${error.message}`);
  }
  let parsed;
  try {
    parsed = Bun.TOML.parse(text);
  } catch (error) {
    throw new Error(`${relativePath}: ${error.message}`);
  }
  if (!isPlainObject(parsed)) {
    throw new Error(`${relativePath}: expected a TOML table`);
  }
  return {
    tooManyLines: readThreshold(parsed, "too-many-lines-threshold", DEFAULT_TOO_MANY_LINES, relativePath),
    excessiveNesting: readThreshold(parsed, "excessive-nesting-threshold", DEFAULT_EXCESSIVE_NESTING, relativePath),
    allowUnwrapInTests: readBoolean(parsed, "allow-unwrap-in-tests", DEFAULT_ALLOW_UNWRAP_IN_TESTS, relativePath),
    allowUnwrapInConsts: readBoolean(parsed, "allow-unwrap-in-consts", DEFAULT_ALLOW_UNWRAP_IN_CONSTS, relativePath),
    disallowedMethods: readDisallowedMethods(parsed, relativePath),
  };
}

export function findClippyConfig(root, absolutePath, file) {
  let directory = path.dirname(absolutePath);
  while (true) {
    const configPath = path.join(directory, "clippy.toml");
    if (existsSync(configPath) && statSync(configPath).isFile()) {
      return configPath;
    }
    if (directory === root) {
      break;
    }
    const parent = path.dirname(directory);
    if (parent === directory) {
      break;
    }
    directory = parent;
  }
  throw new Error(`clippy.toml not found for ${file}`);
}

export function loadClippyConfig(root, absolutePath, file, cache = new Map()) {
  const configPath = findClippyConfig(root, absolutePath, file);
  if (cache.has(configPath)) {
    return cache.get(configPath);
  }
  const config = parseConfigFile(configPath, root);
  cache.set(configPath, config);
  return config;
}
