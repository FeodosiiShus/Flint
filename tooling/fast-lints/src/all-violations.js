import { appendFile, readFile, readdir, writeFile } from "node:fs/promises";
import { existsSync, realpathSync } from "node:fs";
import path from "node:path";
import { CODE_RULES, messageText, ruleForCode } from "./code-rules.js";
import { repositoryRoot } from "./git.js";
import { scanRuleAttributes } from "./rust/attributes.js";
import { maskRust } from "./rust/masking.js";
import { createTestCodeChecker } from "./rust/test-code.js";
import { run } from "./tools/run.js";

export const EXEMPTIONS_RULE = "exemptions";

function toPosix(value) {
  return value.split(path.sep).join("/");
}

function canonicalPath(value) {
  const absolute = path.resolve(value);
  try {
    return realpathSync(absolute);
  } catch {
    const parent = path.dirname(absolute);
    if (parent === absolute) {
      return absolute;
    }
    try {
      return path.join(realpathSync(parent), path.basename(absolute));
    } catch {
      return absolute;
    }
  }
}

function relativePath(root, value) {
  const relative = toPosix(path.relative(root, canonicalPath(value)));
  if (relative === "" || relative === ".." || relative.startsWith("../") || path.isAbsolute(relative)) {
    return relative === "" ? "." : relative;
  }
  return relative;
}

async function workspaceRoot(cwd) {
  try {
    return await repositoryRoot(cwd);
  } catch {
    return canonicalPath(cwd);
  }
}

function parseMetadata(text, source) {
  let metadata;
  try {
    metadata = JSON.parse(text);
  } catch (error) {
    throw new Error(`unreadable cargo metadata from ${source}: ${error.message}`);
  }
  if (metadata === null || typeof metadata !== "object" || !Array.isArray(metadata.packages)) {
    throw new Error(`cargo metadata from ${source} has no packages`);
  }
  return metadata;
}

async function readMetadata(root) {
  const cargo = process.env.CARGO ?? "cargo";
  const { status, stdout, stderr } = await run(
    cargo,
    ["metadata", "--no-deps", "--format-version", "1"],
    { cwd: root, timeoutMs: 120000 },
  );
  if (status !== 0) {
    const detail = stderr.trim() || `status ${status}`;
    throw new Error(`${cargo} metadata failed: ${detail}`);
  }
  return parseMetadata(stdout, `${cargo} metadata`);
}

function memberPackages(root, metadata) {
  const memberIds = new Set(Array.isArray(metadata.workspace_members) ? metadata.workspace_members : []);
  const selected = metadata.packages.filter(
    (entry) => memberIds.size === 0 || memberIds.has(entry.id),
  );
  return selected.map((entry) => {
    const manifest = canonicalPath(entry.manifest_path);
    const directory = path.dirname(manifest);
    return {
      name: entry.name,
      id: entry.id,
      manifest,
      absDir: directory,
      dir: relativePath(root, directory),
      targets: (entry.targets ?? []).map((target) => ({
        name: target.name,
        src: target.src_path === undefined ? null : relativePath(root, target.src_path),
      })),
    };
  });
}

function packageForFile(packages, file) {
  let best = null;
  let bestLength = -1;
  for (const entry of packages) {
    const matches =
      entry.dir === "."
        ? true
        : file === entry.dir || file.startsWith(`${entry.dir}/`);
    if (!matches) {
      continue;
    }
    const length = entry.dir === "." ? 0 : entry.dir.length;
    if (length > bestLength) {
      best = entry;
      bestLength = length;
    }
  }
  return best;
}

function inRoot(relative) {
  return relative !== ".." && !relative.startsWith("../") && !path.isAbsolute(relative);
}

function fileForMessage(root, packages, file, line) {
  if (typeof file !== "string" || file.length === 0) {
    return null;
  }
  const resolved = path.isAbsolute(file)
    ? file
    : path.resolve(root, process.env.COMPILER_ROOT ?? ".", file);
  const relative = relativePath(root, resolved);
  if (!inRoot(relative)) {
    return null;
  }
  if (typeof line !== "number" || !Number.isFinite(line)) {
    return null;
  }
  const crate = packageForFile(packages, relative);
  return crate === null ? null : { file: relative, crate: crate.name, package: crate };
}

function primaryPlace(root, packages, message) {
  const primarySpans = (message.spans ?? []).filter((span) => span.is_primary);
  for (const primary of primarySpans) {
    for (let span = primary; span; span = span.expansion?.span) {
      const place = fileForMessage(root, packages, span.file_name, span.line_start);
      if (place !== null) {
        return {
          file: place.file,
          line: span.line_start,
          column: typeof span.column_start === "number" ? span.column_start : 1,
          crate: place.crate,
        };
      }
    }
  }
  return null;
}

function ruleFor(message) {
  if (message === null || typeof message !== "object" || message.level !== "warning") {
    return null;
  }
  return ruleForCode(message.code?.code);
}

function packageById(packages, id) {
  if (typeof id !== "string") {
    return null;
  }
  const exact = packages.find((entry) => entry.id === id);
  if (exact !== undefined) {
    return exact;
  }
  const url = /file:\/\/([^#\s)]+)/.exec(id);
  if (url !== null) {
    let target = url[1];
    try {
      target = decodeURIComponent(target);
    } catch {
      // Keep the raw path when it is not percent-encoded.
    }
    const absolute = canonicalPath(target);
    const found = packages.find((entry) => entry.absDir === absolute);
    if (found !== undefined) {
      return found;
    }
  }
  return (
    packages.find((entry) => id === entry.name) ??
    packages.find((entry) => id.startsWith(`${entry.name} `)) ??
    null
  );
}

function markChecked(root, source, packages, checked) {
  if (source === null || typeof source !== "object") {
    return;
  }
  const byId = packageById(packages, source.package_id);
  if (byId !== null) {
    checked.add(byId.name);
  }
  const target = source.target;
  if (target !== null && typeof target === "object") {
    if (typeof target.src_path === "string") {
      const absolute = path.isAbsolute(target.src_path)
        ? target.src_path
        : path.resolve(root, process.env.COMPILER_ROOT ?? ".", target.src_path);
      const relative = relativePath(root, absolute);
      const entry = inRoot(relative) ? packageForFile(packages, relative) : null;
      if (entry !== null) {
        checked.add(entry.name);
      }
    }
    if (typeof target.name === "string") {
      for (const entry of packages) {
        if (
          entry.name === target.name ||
          entry.targets.some((candidate) => candidate.name === target.name)
        ) {
          checked.add(entry.name);
        }
      }
    }
  }
}

function markMessagePackages(root, packages, message, checked) {
  for (const span of message.spans ?? []) {
    if (typeof span.file_name !== "string") {
      continue;
    }
    const resolved = path.isAbsolute(span.file_name)
      ? span.file_name
      : path.resolve(root, process.env.COMPILER_ROOT ?? ".", span.file_name);
    const relative = relativePath(root, resolved);
    const entry = inRoot(relative) ? packageForFile(packages, relative) : null;
    if (entry !== null) {
      checked.add(entry.name);
    }
  }
}

function readTextInputs(inputs, stdin) {
  return (async () => {
    const texts = [];
    if (inputs.length === 0) {
      let text = "";
      stdin.setEncoding("utf8");
      for await (const chunk of stdin) {
        text += chunk;
      }
      texts.push(text);
    } else {
      for (const input of inputs) {
        if (input === "-") {
          let text = "";
          stdin.setEncoding("utf8");
          for await (const chunk of stdin) {
            text += chunk;
          }
          texts.push(text);
          continue;
        }
        try {
          texts.push(await readFile(input, "utf8"));
        } catch (error) {
          throw new Error(`cannot read ${input}: ${error.message}`);
        }
      }
    }
    return texts.join("\n").split(/\r?\n/);
  })();
}

function parseLine(line) {
  if (line.trim() === "") {
    return null;
  }
  if (!line.startsWith("{")) {
    process.stderr.write(`${line}\n`);
    return null;
  }
  try {
    return JSON.parse(line);
  } catch (error) {
    throw new Error(`unreadable JSON from the compiler: ${error.message}`);
  }
}

function createSourceCache(root) {
  const cache = new Map();
  return async function sourceOf(file) {
    if (!cache.has(file)) {
      let source = null;
      try {
        source = await readFile(path.join(root, file), "utf8");
      } catch {
        source = null;
      }
      cache.set(file, source);
    }
    return cache.get(file);
  };
}

async function collectFindings(root, packages, inputs, stdin) {
  const findings = new Map();
  const checked = new Set();
  const sourceOf = createSourceCache(root);
  const isTestCode = createTestCodeChecker(root, sourceOf);
  let sawCompilerError = false;
  const lines = await readTextInputs(inputs, stdin);
  for (const line of lines) {
    const parsed = parseLine(line);
    if (parsed === null) {
      continue;
    }
    markChecked(root, parsed, packages, checked);
    if (parsed.reason !== "compiler-message" || parsed.message === undefined || parsed.message === null) {
      continue;
    }
    const message = parsed.message;
    markMessagePackages(root, packages, message, checked);
    if (message.level === "error") {
      sawCompilerError = true;
      process.stderr.write(
        typeof message.rendered === "string"
          ? message.rendered
          : `${message.message ?? ""}\n`,
      );
      continue;
    }
    const rule = ruleFor(message);
    if (rule === null) {
      continue;
    }
    const place = primaryPlace(root, packages, message);
    if (place === null) {
      continue;
    }
    checked.add(place.crate);
    if (!rule.tests && (await isTestCode(place))) {
      continue;
    }
    const key = `${rule.name}\0${place.file}\0${place.line}\0${place.column}`;
    if (findings.has(key)) {
      continue;
    }
    findings.set(key, {
      rule: rule.name,
      tool: rule.tool,
      file: place.file,
      line: place.line,
      column: place.column,
      crate: place.crate,
      message: messageText(message),
    });
  }
  if (sawCompilerError) {
    throw new Error("the compiler reported an error");
  }
  return { findings: [...findings.values()], checked };
}

async function rustFilesOf(packages) {
  const files = new Set();
  const packageDirectories = new Set(packages.map((entry) => entry.absDir));
  async function walk(directory, ownDirectory) {
    let entries;
    try {
      entries = await readdir(directory, { withFileTypes: true });
    } catch {
      return;
    }
    entries.sort((left, right) => left.name.localeCompare(right.name));
    for (const entry of entries) {
      const absolute = path.join(directory, entry.name);
      if (entry.isDirectory()) {
        if (["target", ".git", "node_modules"].includes(entry.name)) {
          continue;
        }
        if (absolute !== ownDirectory && packageDirectories.has(absolute)) {
          continue;
        }
        await walk(absolute, ownDirectory);
      } else if (entry.isFile() && entry.name.endsWith(".rs")) {
        files.add(absolute);
      }
    }
  }
  for (const entry of packages) {
    await walk(entry.absDir, entry.absDir);
  }
  return [...files].sort();
}

function lineAndColumn(source, index) {
  const prefix = source.slice(0, Math.max(0, Math.min(index, source.length)));
  const lastNewline = prefix.lastIndexOf("\n");
  return { line: prefix.split("\n").length, column: prefix.length - lastNewline };
}

function attributeRanges(masked) {
  const ranges = [];
  const pattern = /(?<![\w])#!?\s*\[/g;
  let match;
  while ((match = pattern.exec(masked)) !== null) {
    const open = masked.indexOf("[", match.index);
    if (open === -1) {
      break;
    }
    let depth = 0;
    let index = open;
    for (; index < masked.length; index += 1) {
      const character = masked[index];
      if (character === "[") {
        depth += 1;
      } else if (character === "]") {
        depth -= 1;
        if (depth === 0) {
          break;
        }
      }
    }
    if (index < masked.length) {
      ranges.push({ start: match.index, end: index });
      pattern.lastIndex = index + 1;
    }
  }
  return ranges;
}

async function collectExemptions(root, packages) {
  const exemptions = [];
  for (const absolute of await rustFilesOf(packages)) {
    const file = relativePath(root, absolute);
    if (file === ".." || file.startsWith("../")) {
      continue;
    }
    const crate = packageForFile(packages, file);
    if (crate === null) {
      continue;
    }
    let source;
    try {
      source = await readFile(absolute, "utf8");
    } catch {
      continue;
    }
    if (!source.includes("allow") && !source.includes("expect")) {
      continue;
    }
    const masked = maskRust(source, true);
    for (const range of attributeRanges(masked)) {
      const attribute = masked.slice(range.start, range.end + 1);
      for (const directive of scanRuleAttributes(attribute)) {
        if (directive.level !== "allow" && directive.level !== "expect") {
          continue;
        }
        const at = range.start + (typeof directive.at === "number" ? directive.at : 0);
        const position = lineAndColumn(source, at);
        exemptions.push({
          rule: EXEMPTIONS_RULE,
          level: directive.level,
          file,
          line: position.line,
          column: position.column,
          crate: crate.name,
        });
      }
    }
  }
  return exemptions;
}

function missingCrates(packages, checked) {
  return packages.map((entry) => entry.name).filter((name) => !checked.has(name)).sort();
}

function ruleOrder(ruleName) {
  const index = CODE_RULES.findIndex((rule) => rule.name === ruleName);
  return index === -1 ? CODE_RULES.length : index;
}

function sortedFindings(findings) {
  return findings.sort(
    (left, right) =>
      ruleOrder(left.rule) - ruleOrder(right.rule) ||
      left.file.localeCompare(right.file) ||
      left.line - right.line ||
      left.column - right.column,
  );
}

function sortedExemptions(exemptions) {
  return exemptions.sort(
    (left, right) =>
      left.file.localeCompare(right.file) ||
      left.line - right.line ||
      left.column - right.column,
  );
}

function summarize(findings, exemptions) {
  const rows = CODE_RULES.map((rule) => {
    const matching = findings.filter((finding) => finding.rule === rule.name);
    return {
      rule: rule.name,
      places: matching.length,
      crates: new Set(matching.map((finding) => finding.crate)).size,
    };
  });
  rows.push({
    rule: EXEMPTIONS_RULE,
    places: exemptions.length,
    crates: new Set(exemptions.map((entry) => entry.crate)).size,
  });
  const places = rows.reduce((sum, row) => sum + row.places, 0);
  const crates = new Set([
    ...findings.map((finding) => finding.crate),
    ...exemptions.map((entry) => entry.crate),
  ]).size;
  return { rows, places, crates };
}

function renderReport(summary, delta) {
  const lines = ["| rule | places | crates |", "| --- | ---: | ---: |"];
  for (const row of summary.rows) {
    lines.push(`| ${row.rule} | ${row.places} | ${row.crates} |`);
  }
  const places = summary.places === 1 ? "place" : "places";
  const crates = summary.crates === 1 ? "crate" : "crates";
  const change = delta === null ? "" : ` (${delta >= 0 ? "+" : ""}${delta} against main)`;
  lines.push(`total: ${summary.places} ${places} in ${summary.crates} ${crates}${change}`);
  return `${lines.join("\n")}\n`;
}

async function publish(text) {
  process.stdout.write(text);
  if (process.env.GITHUB_STEP_SUMMARY !== undefined && process.env.GITHUB_STEP_SUMMARY !== "") {
    await appendFile(process.env.GITHUB_STEP_SUMMARY, text);
  }
}

// For `--report`: CI skips a linter whose inputs didn't change, and `main` may have no count yet.
function reportOptions(options) {
  const missing = options.inputs.filter((input) => !existsSync(input)).map((input) => path.basename(input));
  const baseline = options.baselinePath;
  return {
    ...options,
    missing,
    baselinePath: baseline !== null && existsSync(baseline) ? baseline : null,
  };
}

async function baselineTotal(baselinePath) {
  let text;
  try {
    text = await readFile(baselinePath, "utf8");
  } catch (error) {
    throw new Error(`cannot read baseline ${baselinePath}: ${error.message}`);
  }
  let parsed;
  try {
    parsed = JSON.parse(text);
  } catch (error) {
    throw new Error(`unreadable baseline ${baselinePath}: ${error.message}`);
  }
  if (!Array.isArray(parsed)) {
    throw new Error(`baseline ${baselinePath} is not the output of --all --json`);
  }
  return parsed.length;
}

function parseArguments(argv) {
  let jsonPath = null;
  let baselinePath = null;
  let report = false;
  const inputs = [];
  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    if (argument === "--") {
      inputs.push(...argv.slice(index + 1));
      break;
    }
    if (argument === "--report") {
      report = true;
      continue;
    }
    if (argument === "--json" || argument === "--compare") {
      index += 1;
      if (index >= argv.length) {
        throw new Error(`${argument} needs a file`);
      }
      if (argument === "--json") {
        jsonPath = argv[index];
      } else {
        baselinePath = argv[index];
      }
      continue;
    }
    if (argument.startsWith("-") && argument !== "-") {
      throw new Error(`unknown option ${argument}`);
    }
    inputs.push(argument);
  }
  return { jsonPath, baselinePath, report, inputs };
}

export async function runAllViolations(argv, stdin = process.stdin) {
  let options = parseArguments(argv);
  if (options.report) {
    options = reportOptions(options);
    if (options.missing.length > 0) {
      await publish(`No table of code rule violations: this run has no ${options.missing.join(", ")}.\n`);
      return 0;
    }
  }
  const root = await workspaceRoot(process.cwd());
  const metadata = await readMetadata(root);
  const packages = memberPackages(root, metadata);
  const { findings: found, checked } = await collectFindings(root, packages, options.inputs, stdin);
  const missing = missingCrates(packages, checked);
  if (missing.length > 0) {
    throw new Error(
      missing.map((name) => `crate ${name} was not checked by the compiler`).join("; "),
    );
  }
  const findings = sortedFindings(found);
  const exemptions = sortedExemptions(await collectExemptions(root, packages));
  const summary = summarize(findings, exemptions);
  const previous = options.baselinePath === null ? null : await baselineTotal(options.baselinePath);
  const delta = previous === null ? null : summary.places - previous;
  const report = renderReport(summary, delta);
  await publish(report);
  if (options.jsonPath !== null) {
    const entries = [
      ...findings.map((finding) => ({
        rule: finding.rule,
        tool: finding.tool,
        file: finding.file,
        line: finding.line,
        column: finding.column,
        crate: finding.crate,
        message: finding.message,
      })),
      ...exemptions.map((entry) => ({
        rule: entry.rule,
        level: entry.level,
        file: entry.file,
        line: entry.line,
        column: entry.column,
        crate: entry.crate,
      })),
    ];
    await writeFile(options.jsonPath, `${JSON.stringify(entries, null, 2)}\n`);
  }
  return options.report || summary.places === 0 ? 0 : 1;
}
