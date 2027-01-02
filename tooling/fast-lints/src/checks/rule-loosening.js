import { mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { contentAtBase } from "../git.js";
import {
  DEFAULT_COGNITIVE_COMPLEXITY,
  DEFAULT_EXCESSIVE_NESTING,
  DEFAULT_TOO_MANY_LINES,
  normalizeDisallowedPath,
} from "../config/clippy.js";
import { run } from "../tools/run.js";

const RULE = "rule_loosening";
const AST_GREP_RULES = "tooling/fast-lints/ast-grep/rules";
const CODE_RULES_FILE = "tooling/fast-lints/src/code-rules.js";
const DYLINt_LIB = "tooling/lints/src/lib.rs";
const CARGO_CONFIGS = [".cargo/config.toml", ".github/actions/setup-rust/cargo-config.toml"];
const LEVEL_RANK = new Map([
  ["allow", 0],
  ["warn", 1],
  ["deny", 2],
  ["forbid", 3],
]);

function isPlainObject(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function problem(file, message) {
  return `${file}: ${RULE}: ${message}`;
}

async function gitText(root, args) {
  const { status, stdout } = await run("git", args, { cwd: root });
  return status === 0 ? stdout : null;
}

function parseNameStatus(output) {
  const fields = output.split("\0").filter((field) => field.length > 0);
  const entries = [];
  let index = 0;
  while (index < fields.length) {
    const status = fields[index];
    if (status.startsWith("R") || status.startsWith("C")) {
      entries.push({ status: status[0], from: fields[index + 1], to: fields[index + 2] });
      index += 3;
    } else {
      entries.push({ status: status[0], from: fields[index + 1], to: fields[index + 1] });
      index += 2;
    }
  }
  return entries;
}

async function changedEntries(root, base) {
  if (base === null) {
    return [];
  }
  const [diffOutput, untrackedOutput] = await Promise.all([
    gitText(root, ["diff", "--name-status", "-M", "-z", base]),
    gitText(root, ["ls-files", "--others", "--exclude-standard", "-z"]),
  ]);
  if (diffOutput === null) {
    throw new Error("failed to list changed files for rule_loosening");
  }
  if (untrackedOutput === null) {
    throw new Error("failed to list untracked files for rule_loosening");
  }
  const entries = parseNameStatus(diffOutput);
  for (const file of untrackedOutput.split("\0").filter((value) => value.length > 0)) {
    entries.push({ status: "A", from: file, to: file });
  }
  return entries;
}

async function currentText(root, file) {
  try {
    return await readFile(path.join(root, file), "utf8");
  } catch (error) {
    if (error.code === "ENOENT") {
      return null;
    }
    throw error;
  }
}

function parseToml(text, file, problems) {
  try {
    const parsed = Bun.TOML.parse(text);
    return isPlainObject(parsed) ? parsed : {};
  } catch (error) {
    problems.push(problem(file, `cannot be parsed: ${error.message}`));
    return null;
  }
}

function parseYaml(text, file, problems) {
  try {
    const parsed = Bun.YAML.parse(text);
    return isPlainObject(parsed) ? parsed : {};
  } catch (error) {
    problems.push(problem(file, `cannot be parsed: ${error.message}`));
    return null;
  }
}

async function bothTexts(root, base, file) {
  return [await contentAtBase(root, base, file), await currentText(root, file)];
}

function levelOf(entry) {
  if (typeof entry === "string") {
    return entry;
  }
  if (isPlainObject(entry) && typeof entry.level === "string") {
    return entry.level;
  }
  return null;
}

function priorityOf(entry) {
  return isPlainObject(entry) && typeof entry.priority === "number" ? entry.priority : 0;
}

function workspaceLints(parsed) {
  const lints = new Map();
  const groups = parsed?.workspace?.lints;
  if (!isPlainObject(groups)) {
    return lints;
  }
  for (const [group, table] of Object.entries(groups)) {
    if (!isPlainObject(table)) {
      continue;
    }
    for (const [name, entry] of Object.entries(table)) {
      lints.set(`${group}.${name}`, { entry, level: levelOf(entry), priority: priorityOf(entry) });
    }
  }
  return lints;
}

function checkWorkspaceLints(baseParsed, currentParsed, problems) {
  const file = "Cargo.toml";
  const before = workspaceLints(baseParsed);
  const now = workspaceLints(currentParsed);
  for (const [name, old] of before) {
    const current = now.get(name);
    if (current === undefined) {
      problems.push(problem(file, `workspace lint ${name} (${old.level ?? "?"}) was removed`));
      continue;
    }
    const oldRank = LEVEL_RANK.get(old.level);
    const newRank = LEVEL_RANK.get(current.level);
    if (oldRank === undefined || newRank === undefined) {
      problems.push(problem(file, `workspace lint ${name} has unreadable level ${old.level ?? "?"} -> ${current.level ?? "?"}`));
    } else if (newRank < oldRank) {
      problems.push(problem(file, `workspace lint ${name} level lowered: ${old.level} -> ${current.level}`));
    }
    // Cargo resolves a lint that a group and an individual entry both name by the higher priority, so a
    // raised priority on an entry below deny can silently override individual deny/warn entries of its group.
    if (current.priority > old.priority && (newRank ?? 99) < LEVEL_RANK.get("deny")) {
      problems.push(problem(file, `workspace lint ${name} priority raised: ${old.priority} -> ${current.priority} at level ${current.level}`));
    }
  }
  for (const [name, current] of now) {
    if (!before.has(name) && LEVEL_RANK.get(current.level) === 0) {
      problems.push(problem(file, `new workspace lint ${name} at level allow`));
    }
  }
}

function memberPaths(parsed) {
  const members = parsed?.workspace?.members;
  if (!Array.isArray(members)) {
    return [];
  }
  return members.filter((member) => typeof member === "string" && !/[?*[]/.test(member));
}

async function checkMembers(root, base, entries, problems) {
  const file = "Cargo.toml";
  const [baseRootText, currentRootText] = await bothTexts(root, base, file);
  const scratch = [];
  const baseParsed = baseRootText === null ? null : parseToml(baseRootText, file, scratch);
  const currentParsed = currentRootText === null ? null : parseToml(currentRootText, file, scratch);
  scratch.forEach((entry) => problems.push(entry));
  const members = new Set([...memberPaths(baseParsed), ...memberPaths(currentParsed)]);
  const changedCargo = entries
    .map((entry) => entry.to)
    .filter((name) => name !== "Cargo.toml" && name.endsWith("/Cargo.toml") && !name.startsWith("tooling/lints/"));
  const candidates = new Set([...members].map((member) => `${member}/Cargo.toml`));
  // A changed member manifest is checked even when the root manifest is absent (test repositories)
  // or does not list it yet; in this repository every crates/**/Cargo.toml is a member.
  for (const name of changedCargo) {
    if (baseParsed !== null || currentParsed !== null) {
      const dir = name.slice(0, -"/Cargo.toml".length);
      if (members.has(dir) || dir.startsWith("crates/") || dir.startsWith("tooling/")) {
        candidates.add(name);
      }
    } else {
      candidates.add(name);
    }
  }
  for (const candidate of [...candidates].sort()) {
    const dir = candidate.slice(0, -"/Cargo.toml".length);
    const stillMember = currentParsed !== null ? memberPaths(currentParsed).includes(dir) : false;
    const text = await currentText(root, candidate);
    if (text === null) {
      if (stillMember) {
        problems.push(problem(candidate, "lints.workspace = true is missing (file missing)"));
      }
      continue;
    }
    const parsed = parseToml(text, candidate, problems);
    if (parsed === null) {
      continue;
    }
    const lints = parsed.lints;
    if (!isPlainObject(lints) || lints.workspace !== true) {
      problems.push(problem(candidate, "lints.workspace = true is missing"));
    }
    if (isPlainObject(lints)) {
      for (const key of Object.keys(lints)) {
        if (key !== "workspace") {
          problems.push(problem(candidate, `has its own [lints] table (${key}) instead of only lints.workspace = true`));
        }
      }
    }
  }
  return { baseParsed, currentParsed };
}

function disallowedPaths(parsed, key) {
  const paths = new Set();
  const entries = parsed?.[key];
  if (!Array.isArray(entries)) {
    return paths;
  }
  for (const entry of entries) {
    if (typeof entry === "string") {
      paths.add(normalizeDisallowedPath(entry));
    } else if (isPlainObject(entry) && typeof entry.path === "string") {
      paths.add(normalizeDisallowedPath(entry.path));
    }
  }
  return paths;
}

async function checkClippyToml(root, base, file, problems) {
  const [baseText, currentTextValue] = await bothTexts(root, base, file);
  if (baseText === null && currentTextValue === null) {
    return;
  }
  if (currentTextValue === null) {
    problems.push(problem(file, "file was removed, so its thresholds and disallowed entries are gone"));
    return;
  }
  const current = parseToml(currentTextValue, file, problems);
  if (current === null) {
    return;
  }
  if (baseText === null) {
    return;
  }
  const before = parseToml(baseText, file, problems);
  if (before === null) {
    return;
  }
  // Thresholds whose defaults are in src/config/clippy.js are compared by effective value:
  // removing one falls back to the default. For excessive nesting 0 turns the check off, so it
  // counts as the largest threshold, not the smallest. Every other threshold that is present in
  // both files is compared directly.
  const effectiveThresholds = new Map([
    ["too-many-lines-threshold", DEFAULT_TOO_MANY_LINES],
    ["excessive-nesting-threshold", DEFAULT_EXCESSIVE_NESTING],
    ["cognitive-complexity-threshold", DEFAULT_COGNITIVE_COMPLEXITY],
  ]);
  for (const [key, fallback] of effectiveThresholds) {
    const oldValue = typeof before[key] === "number" ? before[key] : fallback;
    const newValue = typeof current[key] === "number" ? current[key] : fallback;
    const effective = (value) => (key === "excessive-nesting-threshold" && value === 0 ? Number.POSITIVE_INFINITY : value);
    if (effective(newValue) > effective(oldValue)) {
      problems.push(problem(file, `${key} threshold raised: ${oldValue} -> ${newValue}`));
    }
  }
  for (const [key, oldValue] of Object.entries(before)) {
    if (key.includes("threshold") && !effectiveThresholds.has(key) && typeof oldValue === "number" && typeof current[key] === "number" && current[key] > oldValue) {
      problems.push(problem(file, `${key} threshold raised: ${oldValue} -> ${current[key]}`));
    }
  }
  for (const key of Object.keys(before)) {
    if (/^allow-.*-in-tests$/.test(key) && before[key] !== true && current[key] === true) {
      problems.push(problem(file, `${key} was added (allow-*-in-tests)`));
    }
  }
  for (const key of Object.keys(current)) {
    if (/^allow-.*-in-tests$/.test(key) && current[key] === true && before[key] !== true) {
      if (!(key in before && before[key] !== true)) {
        problems.push(problem(file, `${key} was added (allow-*-in-tests)`));
      }
    }
  }
  for (const key of ["disallowed-methods", "disallowed-types"]) {
    const now = disallowedPaths(current, key);
    for (const removed of disallowedPaths(before, key)) {
      if (!now.has(removed)) {
        problems.push(problem(file, `${key} entry removed: ${removed}`));
      }
    }
  }
}

function loqRules(parsed) {
  const rules = new Map();
  if (Array.isArray(parsed?.rules)) {
    for (const rule of parsed.rules) {
      if (isPlainObject(rule) && typeof rule.path === "string" && typeof rule.max_lines === "number") {
        rules.set(rule.path, rule.max_lines);
      }
    }
  }
  return rules;
}

function isGlobPath(value) {
  return /[*?[{]/.test(value);
}

/** Lines the renamed file kept, or null when it is not a rename of `gone` (less than half kept). */
async function keptLineCount(root, base, gone, rulePath) {
  const [oldContent, newContent] = await Promise.all([contentAtBase(root, base, gone), currentText(root, rulePath)]);
  if (oldContent === null || newContent === null) {
    return null;
  }
  if (oldContent === newContent) {
    return oldContent.split("\n").length;
  }
  // `gone` is deleted in the working tree, so materialise its base content to diff against.
  // `git diff --no-index` exits 1 when the files differ, which is the normal case here.
  const dir = await mkdtemp(path.join(tmpdir(), "rule-loosening-"));
  try {
    const oldPath = path.join(dir, "old");
    const newPath = path.join(dir, "new");
    await Promise.all([writeFile(oldPath, oldContent), writeFile(newPath, newContent)]);
    const { status, stdout } = await run("git", ["diff", "--no-index", "-M", "--numstat", "--", oldPath, newPath], { cwd: root });
    const match = status === 0 || status === 1 ? /^(\d+|-)\t(\d+|-)\t/m.exec(stdout) : null;
    if (match === null || match[1] === "-") {
      return null;
    }
    const removed = Number(match[2]);
    const total = oldContent.split("\n").length;
    return total - removed >= Math.ceil(total / 2) ? total - removed : null;
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

async function checkLoq(root, base, entries, problems) {
  const file = "loq.toml";
  const [baseText, currentTextValue] = await bothTexts(root, base, file);
  if (baseText === null && currentTextValue === null) {
    return;
  }
  if (currentTextValue === null) {
    problems.push(problem(file, "file was removed"));
    return;
  }
  const current = parseToml(currentTextValue, file, problems);
  if (current === null || baseText === null) {
    return;
  }
  const before = parseToml(baseText, file, problems);
  if (before === null) {
    return;
  }
  const oldDefault = typeof before.default_max_lines === "number" ? before.default_max_lines : null;
  const newDefault = typeof current.default_max_lines === "number" ? current.default_max_lines : null;
  if (oldDefault !== null && (newDefault === null || newDefault > oldDefault)) {
    problems.push(problem(file, `default_max_lines raised: ${oldDefault} -> ${newDefault ?? "removed"}`));
  }
  const oldRules = loqRules(before);
  const newRules = loqRules(current);
  const renames = new Map(entries.filter((e) => e.status === "R").map((e) => [e.to, e.from]));
  const credited = new Set();
  const deleted = entries.filter((e) => e.status === "D").map((e) => e.from);
  for (const [rulePath, maxLines] of newRules) {
    if (oldRules.has(rulePath)) {
      if (maxLines > oldRules.get(rulePath)) {
        problems.push(problem(file, `max_lines for ${rulePath} raised: ${oldRules.get(rulePath)} -> ${maxLines}`));
      }
      continue;
    }
    const former = renames.get(rulePath);
    if (former !== undefined && oldRules.has(former)) {
      credited.add(former);
      if (maxLines > oldRules.get(former)) {
        problems.push(problem(file, `max_lines for renamed ${former} -> ${rulePath} raised: ${oldRules.get(former)} -> ${maxLines}`));
      }
      continue;
    }
    // Unstaged or edited rename: credit only a file that keeps at least half of the deleted file's
    // lines, compared with `git diff --no-index -M` --numstat, so a large edit still loses the credit.
    let taken = false;
    for (const gone of deleted) {
      if (!oldRules.has(gone) || credited.has(gone)) {
        continue;
      }
      const kept = await keptLineCount(root, base, gone, rulePath);
      if (kept !== null) {
        credited.add(gone);
        taken = true;
        if (maxLines > oldRules.get(gone)) {
          problems.push(problem(file, `max_lines for renamed ${gone} -> ${rulePath} raised: ${oldRules.get(gone)} -> ${maxLines}`));
        }
        break;
      }
    }
    if (!taken) {
      problems.push(problem(file, `rule for a path was added: ${rulePath} = ${maxLines}`));
    }
  }
  for (const [rulePath, maxLines] of oldRules) {
    if (newRules.has(rulePath) || credited.has(rulePath) || !isGlobPath(rulePath)) {
      continue;
    }
    const effective = newDefault ?? Number.POSITIVE_INFINITY;
    if (effective > maxLines) {
      problems.push(problem(file, `rule for ${rulePath} (${maxLines}) was removed`));
    }
  }
}

async function listAtBase(root, base, dir) {
  const output = await gitText(root, ["ls-tree", "-r", "--name-only", "-z", base, "--", dir]);
  if (output === null) {
    return [];
  }
  return output.split("\0").filter((value) => value.length > 0);
}

async function listCurrent(root, dir) {
  const found = [];
  async function walk(relative) {
    let items;
    try {
      items = await readdir(path.join(root, relative), { withFileTypes: true });
    } catch {
      return;
    }
    for (const item of items) {
      const child = `${relative}/${item.name}`;
      if (item.isDirectory()) {
        await walk(child);
      } else if (item.isFile()) {
        found.push(child);
      }
    }
  }
  await walk(dir);
  return found.sort();
}

function yamlId(text, file, problems) {
  const parsed = parseYaml(text, file, problems);
  if (parsed === null) {
    return null;
  }
  return typeof parsed.id === "string" ? parsed.id : null;
}

async function checkSgconfig(root, base, problems) {
  const file = "sgconfig.yml";
  const [baseText, currentTextValue] = await bothTexts(root, base, file);
  if (baseText === null && currentTextValue === null) {
    return;
  }
  if (baseText === null) {
    if (currentTextValue !== null) {
      parseYaml(currentTextValue, file, problems);
    }
    return;
  }
  if (currentTextValue === null) {
    problems.push(problem(file, "file was removed"));
    return;
  }
  const before = parseYaml(baseText, file, problems);
  const current = parseYaml(currentTextValue, file, problems);
  if (before === null || current === null) {
    return;
  }
  const nowDirs = new Set(Array.isArray(current.ruleDirs) ? current.ruleDirs : []);
  for (const dir of Array.isArray(before.ruleDirs) ? before.ruleDirs : []) {
    if (!nowDirs.has(dir)) {
      problems.push(problem(file, `rule directory removed: ${dir}`));
    }
  }
}

async function checkAstGrepRules(root, base, problems) {
  const beforeFiles = await listAtBase(root, base, AST_GREP_RULES);
  const currentFiles = await listCurrent(root, AST_GREP_RULES);
  const beforeIds = new Map();
  for (const file of beforeFiles) {
    const text = await contentAtBase(root, base, file);
    if (text === null) {
      continue;
    }
    const scratch = [];
    const id = yamlId(text, file, scratch);
    if (id !== null) {
      beforeIds.set(id, file);
    }
  }
  const nowIds = new Set();
  for (const file of currentFiles) {
    const text = await currentText(root, file);
    if (text === null) {
      continue;
    }
    const id = yamlId(text, file, problems);
    if (id !== null) {
      nowIds.add(id);
    }
  }
  // An empty current directory in a repository that never had the rules (test repos before setup)
  // is only a removal when the base had rules.
  for (const [id, file] of beforeIds) {
    if (!nowIds.has(id)) {
      problems.push(problem(file, `ast-grep rule removed: ${id}`));
    }
  }
  for (const dir of [...new Set(nowIds)].sort()) {
    void dir;
  }
}

function parseCodeRules(text) {
  const rules = new Map();
  if (text === null) {
    return rules;
  }
  const pattern = /name:\s*"([^"]+)"([\s\S]*?)(?=\n\s*\{|\n\];|\n\s*\},)/g;
  let match;
  while ((match = pattern.exec(text)) !== null) {
    const body = match[2];
    const tests = /tests:\s*(true|false)/.exec(body)?.[1];
    const scope = /scope:\s*"([^"]+)"/.exec(body)?.[1];
    rules.set(match[1], { tests: tests === "true" ? true : tests === "false" ? false : null, scope: scope ?? null });
  }
  return rules;
}

async function checkCodeRules(root, base, problems) {
  const [baseText, currentTextValue] = await bothTexts(root, base, CODE_RULES_FILE);
  if (baseText === null) {
    return;
  }
  const before = parseCodeRules(baseText);
  const now = parseCodeRules(currentTextValue);
  for (const [name, old] of before) {
    const current = now.get(name);
    if (current === undefined) {
      problems.push(problem(CODE_RULES_FILE, `rule removed: ${name}`));
      continue;
    }
    // A missing scope reads as "line" and a missing tests as false in bin/new-violations.js, so a
    // deleted field loosens just like the explicit value.
    if ((old.scope === "item" || old.scope === "labels") && current.scope !== old.scope) {
      problems.push(problem(CODE_RULES_FILE, `rule ${name} scope loosened: ${old.scope} -> ${current.scope ?? "line (missing)"}`));
    }
    if (old.tests === true && current.tests !== true) {
      problems.push(problem(CODE_RULES_FILE, `rule ${name} tests: true -> ${current.tests === false ? "false" : "false (missing)"}`));
    }
  }
}

function registeredLints(text) {
  const names = new Set();
  if (text === null) {
    return names;
  }
  const block = /register_lints\(&\[([\s\S]*?)\]\)/.exec(text)?.[1] ?? "";
  for (const match of block.matchAll(/[A-Z][A-Z0-9_]+/g)) {
    names.add(match[0]);
  }
  const ignored = /register_ignored\("([^"]+)"\)/g;
  let match;
  while ((match = ignored.exec(text)) !== null) {
    names.add(match[1]);
  }
  // A lint that is declared but whose pass is never registered never runs.
  const passes = /register_late_pass\(\|_\| Box::new\(([\w:]+)\)\)/g;
  while ((match = passes.exec(text)) !== null) {
    names.add(match[1]);
  }
  return names;
}

async function checkDylintRegistration(root, base, problems) {
  const [baseText, currentTextValue] = await bothTexts(root, base, DYLINt_LIB);
  if (baseText === null) {
    if (currentTextValue !== null) {
      // A new file that registers nothing is not a removal.
    }
    return;
  }
  const now = registeredLints(currentTextValue);
  for (const name of registeredLints(baseText)) {
    if (!now.has(name)) {
      problems.push(problem(DYLINt_LIB, `lint is no longer registered: ${name}`));
    }
  }
}

function rustflags(parsed) {
  const flags = [];
  function walk(value) {
    if (Array.isArray(value)) {
      value.forEach(walk);
    } else if (isPlainObject(value)) {
      for (const [key, child] of Object.entries(value)) {
        if ((key === "rustflags" || key === "rustc-flags") && Array.isArray(child)) {
          flags.push(...child.filter((flag) => typeof flag === "string"));
        } else {
          walk(child);
        }
      }
    }
  }
  walk(parsed);
  return flags;
}

function isForbiddenFlag(flag) {
  return (
    flag === "--cap-lints" ||
    flag.startsWith("--cap-lints=") ||
    flag === "--allow" ||
    flag.startsWith("--allow=") ||
    (flag.startsWith("-A") && !flag.startsWith("--"))
  );
}

async function checkCargoConfig(root, base, file, problems) {
  const [baseText, currentTextValue] = await bothTexts(root, base, file);
  if (baseText === null && currentTextValue === null) {
    return;
  }
  if (currentTextValue === null) {
    if (baseText !== null) {
      problems.push(problem(file, "file was removed"));
    }
    return;
  }
  const current = parseToml(currentTextValue, file, problems);
  if (current === null) {
    return;
  }
  if (baseText === null) {
    for (const flag of rustflags(current)) {
      if (isForbiddenFlag(flag)) {
        problems.push(problem(file, `forbidden rustflag added: ${flag}`));
      }
    }
    return;
  }
  const before = parseToml(baseText, file, problems);
  if (before === null) {
    return;
  }
  const counts = new Map();
  for (const flag of rustflags(before)) {
    counts.set(flag, (counts.get(flag) ?? 0) + 1);
  }
  for (const flag of rustflags(current)) {
    if (!isForbiddenFlag(flag)) {
      continue;
    }
    const available = counts.get(flag) ?? 0;
    if (available > 0) {
      counts.set(flag, available - 1);
    } else {
      problems.push(problem(file, `forbidden rustflag added: ${flag}`));
    }
  }
}

async function checkWorkspaceCargo(root, base, problems) {
  const [baseText, currentTextValue] = await bothTexts(root, base, "Cargo.toml");
  if (baseText === null && currentTextValue === null) {
    return null;
  }
  if (currentTextValue === null) {
    const before = parseToml(baseText, "Cargo.toml", problems);
    if (before !== null) {
      checkWorkspaceLints(before, {}, problems);
    }
    return null;
  }
  const current = parseToml(currentTextValue, "Cargo.toml", problems);
  if (current === null) {
    return null;
  }
  if (baseText === null) {
    // A new workspace manifest: a new allow lint still loosens, as with any added lint.
    checkWorkspaceLints({}, current, problems);
    return current;
  }
  const before = parseToml(baseText, "Cargo.toml", problems);
  if (before !== null) {
    checkWorkspaceLints(before, current, problems);
  }
  return current;
}

/**
 * Fails when a rule configuration got looser than at `base`. Names the file and the value.
 * A deliberate loosening stays possible: this check only reports it, whoever merges it decides.
 */
export async function findRuleLoosening(root, base) {
  if (base === null) {
    return [];
  }
  const entries = await changedEntries(root, base);
  if (entries.length === 0) {
    return [];
  }
  const changed = new Set(entries.flatMap((entry) => [entry.from, entry.to]));
  const problems = [];
  const rootChanged = changed.has("Cargo.toml");
  const memberChanged = [...changed].some((name) => name.endsWith("Cargo.toml") && name !== "Cargo.toml");
  if (rootChanged) {
    await checkWorkspaceCargo(root, base, problems);
  }
  if (rootChanged || memberChanged) {
    await checkMembers(root, base, entries, problems);
  }
  if (changed.has("clippy.toml")) {
    await checkClippyToml(root, base, "clippy.toml", problems);
  }
  if (changed.has("crates/git/clippy.toml")) {
    await checkClippyToml(root, base, "crates/git/clippy.toml", problems);
  }
  if (changed.has("loq.toml")) {
    await checkLoq(root, base, entries, problems);
  }
  if (changed.has("sgconfig.yml")) {
    await checkSgconfig(root, base, problems);
  }
  if ([...changed].some((name) => name.startsWith(`${AST_GREP_RULES}/`))) {
    await checkAstGrepRules(root, base, problems);
    if (!changed.has("sgconfig.yml")) {
      // Rule files alone still need their ids compared; sgconfig is separate.
    }
  }
  if (changed.has(CODE_RULES_FILE)) {
    await checkCodeRules(root, base, problems);
  }
  if (changed.has(DYLINt_LIB)) {
    await checkDylintRegistration(root, base, problems);
  }
  for (const file of CARGO_CONFIGS) {
    if (changed.has(file)) {
      await checkCargoConfig(root, base, file, problems);
    }
  }
  return [...new Set(problems)].sort();
}
