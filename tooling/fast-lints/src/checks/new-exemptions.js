import path from "node:path";
import { findMatchingParen } from "../rust/attribute-text.js";
import { scanRuleAttributes } from "../rust/attributes.js";
import { bySpan } from "../rust/syntax.js";

export const NEW_EXEMPTION_RULE = "new_exemption";

const ATTRIBUTE_KINDS = new Set(["attribute_item", "inner_attribute_item"]);
// A #[warn(..)] turns a lint on rather than off, but the task puts it with the other levels:
// a new #[warn(..)] is a new way to set a lint's level where it may not be on, so reject it too.
const LEVELS = new Set(["allow", "expect", "warn"]);
const CHANGED_CODE = "change the code instead of switching off";
const COMMENT_MARKERS = [
  "ast-grep-ignore",
  "ast_grep_ignore",
  "#lizard forgives",
  "lizard forgives",
  "lizard: forgives",
  "lizard-ignore",
  "lizard ignore",
];
const TOOL_FILES = new Set(["clippy.toml", ".clippy.toml", "whitelizer.txt", ".lizardignore"]);

function deadCodeAdvice(exempted) {
  return exempted.includes("dead_code")
    ? "change the code instead of switching off dead_code; for an item that is only dead on one platform, use cfg(target_os = ..) or delete the item"
    : null;
}

function push(violations, node, exempted, message) {
  violations.push({ line: node.line, endLine: node.endLine, column: node.column, rule: NEW_EXEMPTION_RULE, exempted, message });
}

function lineAt(source, index) {
  const prefix = source.slice(0, index);
  return { line: prefix.split("\n").length, column: index - (prefix.lastIndexOf("\n") + 1) + 1 };
}

/**
 * The same text with string literals blanked (and comments too, if asked), keeping newlines and
 * length, so a search cannot see words inside a string or a comment, and positions still match.
 */
function maskRust(source, maskComments) {
  let result = "";
  let index = 0;
  const blank = (text) => text.replace(/[^\n]/g, " ");
  while (index < source.length) {
    const rest = source.slice(index);
    if (rest.startsWith("//")) {
      const end = rest.indexOf("\n");
      const comment = end === -1 ? rest : rest.slice(0, end);
      result += maskComments ? blank(comment) : comment;
      index += comment.length;
      continue;
    }
    if (rest.startsWith("/*")) {
      let depth = 0;
      let end = 0;
      while (end < rest.length && depth > 0 || end === 0) {
        if (rest.startsWith("/*", end)) { depth += 1; end += 2; }
        else if (rest.startsWith("*/", end)) { depth -= 1; end += 2; }
        else end += 1;
        if (depth === 0 && end >= 2) break;
      }
      const comment = rest.slice(0, end);
      result += maskComments ? blank(comment) : comment;
      index += comment.length;
      continue;
    }
    const rawString = /^(?:b|c)?r(#+)"/.exec(rest);
    if (rawString !== null) {
      const closing = `"${rawString[1]}`;
      const closeAt = rest.indexOf(closing, rawString[0].length);
      const literal = closeAt === -1 ? rest : rest.slice(0, closeAt + closing.length);
      result += blank(literal);
      index += literal.length;
      continue;
    }
    if (source[index] === '"') {
      let end = index + 1;
      while (end < source.length && source[end] !== '"') {
        end += source[end] === "\\" ? 2 : 1;
      }
      end += 1;
      result += blank(source.slice(index, end));
      index = end;
      continue;
    }
    const charLiteral = /^'(?:\\.|[^'\\])'/.exec(rest);
    if (charLiteral !== null) {
      result += blank(charLiteral[0]);
      index += charLiteral[0].length;
      continue;
    }
    result += source[index];
    index += 1;
  }
  return result;
}

function rustfmtSkip(text) {
  return /(^|[^A-Za-z0-9_])rustfmt\s*::\s*skip\b/.test(maskRust(text, false));
}

function pathAttribute(text) {
  const match = /^\s*#\s*\[\s*path\s*=\s*"((?:\\.|[^"\\])*)"\s*\]\s*$/.exec(text);
  return match === null ? null : match[1].replace(/\\(.)/g, "$1");
}

/** Absolute, or outside the directory of the crate that owns `file` (the parent of its `src`). */
function pathLeavesCrate(file, target) {
  if (path.posix.isAbsolute(target)) {
    return true;
  }
  const parts = file.split("/");
  let boundaryParts;
  const srcAt = parts.indexOf("src");
  if (srcAt > 0) {
    boundaryParts = parts.slice(0, srcAt);
  } else if (parts[0] === "crates" && parts.length > 2) {
    boundaryParts = parts.slice(0, 2);
  } else {
    boundaryParts = [];
  }
  const boundary = boundaryParts.join("/");
  const resolved = path.posix.normalize(path.posix.join(path.posix.dirname(file), target));
  if (boundary === "") {
    return resolved.startsWith("../") || resolved === ".." || path.posix.isAbsolute(resolved);
  }
  return resolved !== boundary && !resolved.startsWith(`${boundary}/`);
}

function cfgFindings(text) {
  const findings = [];
  const clean = maskRust(text, false);
  let clippy = false;
  let dylint = false;
  const pattern = /\bcfg(?:_attr)?\s*\(/g;
  let match;
  while ((match = pattern.exec(clean)) !== null) {
    const open = clean.indexOf("(", match.index);
    const close = findMatchingParen(clean, open);
    const inside = clean.slice(open + 1, close === -1 ? clean.length : close);
    // `clippy` as a cfg atom, also under all()/any()/not(); `clippy::lint` is a lint name, not cfg.
    if (/(^|[^\w:])clippy(?![\w:])/.test(inside)) {
      clippy = true;
    }
    if (/\bdylint_lib\b/.test(inside)) {
      dylint = true;
    }
  }
  if (clippy) {
    findings.push({ rules: ["cfg(clippy)"], message: `${CHANGED_CODE} cfg(clippy); write code that passes the lints instead of hiding it from Clippy` });
  }
  if (dylint) {
    findings.push({ rules: ["cfg(dylint_lib)"], message: `${CHANGED_CODE} cfg(dylint_lib = ..); write code that passes the lints instead of hiding it from Dylint` });
  }
  return findings;
}

function attributeViolations(context, node, text) {
  const violations = [];
  const directives = scanRuleAttributes(text).filter((directive) => LEVELS.has(directive.level));
  for (const directive of directives) {
    const advice = deadCodeAdvice(directive.rules);
    push(violations, node, directive.rules, advice ?? `${CHANGED_CODE} ${directive.rules.join(", ")}`);
  }
  for (const finding of cfgFindings(text)) {
    push(violations, node, finding.rules, finding.message);
  }
  if (rustfmtSkip(text)) {
    push(violations, node, ["rustfmt::skip"], "change the code instead of #[rustfmt::skip]; let rustfmt format it");
  }
  const target = pathAttribute(text);
  if (target !== null && pathLeavesCrate(context.file, target)) {
    push(violations, node, [`#[path = "${target}"]`], `#[path = "${target}"] points outside the crate; put the file inside the crate, or use a normal mod declaration`);
  }
  return violations;
}

/** The marker a comment starts with, or null. `///` is a doc comment; `////` is a plain one. */
function commentMarker(commentText) {
  let rest = commentText;
  if (rest.startsWith("///") && !rest.startsWith("////")) {
    return null;
  }
  rest = rest.replace(/^[/*\s]+/, "");
  const lower = rest.toLowerCase();
  return COMMENT_MARKERS.find((name) => lower.startsWith(name)) ?? null;
}

function findCommentMarkers(context) {
  const violations = [];
  const source = maskRust(context.buffer.toString("utf8"), false);
  const lines = source.split("\n");
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    const lineComment = line.indexOf("//");
    const blockComment = line.indexOf("/*");
    const starts = [lineComment, blockComment].filter((at) => at !== -1);
    if (starts.length === 0) {
      continue;
    }
    const at = Math.min(...starts);
    const marker = commentMarker(line.slice(at));
    if (marker !== null) {
      violations.push({
        line: index + 1,
        endLine: index + 1,
        column: at + 1,
        rule: NEW_EXEMPTION_RULE,
        exempted: [marker],
        message: `change the code instead of a "${marker}" comment that switches off a tool`,
      });
    }
  }
  return violations;
}

function findIncludeViolations(context) {
  const source = context.buffer.toString("utf8");
  const masked = maskRust(source, true);
  const violations = [];
  const pattern = /\binclude\s*!\s*\(/g;
  let match;
  while ((match = pattern.exec(masked)) !== null) {
    const open = masked.indexOf("(", match.index);
    const close = findMatchingParen(masked, open);
    const argument = source.slice(open, close === -1 ? source.length : close + 1);
    if (argument.includes(".rs")) {
      const { line, column } = lineAt(source, match.index);
      violations.push({
        line,
        endLine: line,
        column,
        rule: NEW_EXEMPTION_RULE,
        exempted: ["include!"],
        message: "change the code instead of include! of a .rs file; use a normal mod declaration",
      });
    }
  }
  return violations;
}

function findMacroExemptions(context) {
  const source = context.buffer.toString("utf8");
  const violations = [];
  const pattern = /macro_rules!\s*[A-Za-z0-9_]+/g;
  let match;
  while ((match = pattern.exec(source)) !== null) {
    const brace = maskRust(source.slice(match.index), true).indexOf("{");
    if (brace === -1) continue;
    const bodyStart = match.index + brace;
    let depth = 0;
    let end = bodyStart;
    const maskedBodySource = maskRust(source.slice(bodyStart), true);
    for (; end < source.length; end += 1) {
      if (maskedBodySource[end - bodyStart] === "{") depth += 1;
      else if (maskedBodySource[end - bodyStart] === "}") {
        depth -= 1;
        if (depth === 0) break;
      }
    }
    const body = source.slice(bodyStart, end + 1);
    const masked = maskRust(body, false);
    for (const directive of scanRuleAttributes(masked)) {
      if (!LEVELS.has(directive.level)) continue;
      const at = bodyStart + (directive.at ?? masked.indexOf(directive.level));
      const { line, column } = lineAt(source, at);
      violations.push({
        line,
        endLine: line,
        column,
        rule: NEW_EXEMPTION_RULE,
        exempted: directive.rules,
        message: deadCodeAdvice(directive.rules) ?? `${CHANGED_CODE} ${directive.rules.join(", ")}`,
      });
    }
    for (const finding of cfgFindings(body)) {
      const needle = finding.rules[0] === "cfg(clippy)" ? "clippy" : "dylint_lib";
      const at = bodyStart + Math.max(masked.indexOf(needle), 0);
      const { line, column } = lineAt(source, at);
      violations.push({
        line,
        endLine: line,
        column,
        rule: NEW_EXEMPTION_RULE,
        exempted: finding.rules,
        message: finding.message,
      });
    }
    if (rustfmtSkip(body)) {
      const at = bodyStart + masked.indexOf("rustfmt");
      const { line, column } = lineAt(source, at);
      violations.push({
        line,
        endLine: line,
        column,
        rule: NEW_EXEMPTION_RULE,
        exempted: ["rustfmt::skip"],
        message: "change the code instead of #[rustfmt::skip]; let rustfmt format it",
      });
    }
  }
  return violations;
}

/** Attributes that switch off a rule, in new code. Only the changed ones are reported, see pipeline.js. */
export function findNewExemptions(context) {
  const violations = [];
  const attributes = context.nodes.filter((node) => ATTRIBUTE_KINDS.has(node.kind));
  const seen = new Set();
  const add = (violation) => {
    const key = `${violation.line}:${violation.column}:${violation.exempted.join(",")}`;
    if (seen.has(key)) return;
    seen.add(key);
    violations.push(violation);
  };
  for (const node of attributes.sort(bySpan)) {
    for (const violation of attributeViolations(context, node, context.decode(node))) {
      add(violation);
    }
  }
  for (const violation of findMacroExemptions(context)) {
    add(violation);
  }
  for (const violation of findCommentMarkers(context)) {
    add(violation);
  }
  for (const violation of findIncludeViolations(context)) {
    add(violation);
  }
  return violations.sort((left, right) => left.line - right.line || left.column - right.column);
}

/** Tool configuration files that must not appear for the first time. */
export function findNewToolFiles(files) {
  const violations = [];
  for (const file of files) {
    const base = path.posix.basename(file);
    if (TOOL_FILES.has(base)) {
      violations.push({
        file,
        line: 1,
        rule: NEW_EXEMPTION_RULE,
        exempted: [base],
        message: `${base} would switch off a tool for its directory; change the code instead of adding it`,
      });
    }
  }
  return violations;
}

function codePart(line) {
  const masked = maskRust(line, false);
  const commentAt = masked.indexOf("//");
  return (commentAt === -1 ? line : line.slice(0, commentAt));
}

function removedRules(line) {
  const code = codePart(line);
  if (code.trim().startsWith("/*")) {
    return [];
  }
  const directives = scanRuleAttributes(code);
  const rules = directives.filter((d) => LEVELS.has(d.level)).flatMap((d) => d.rules);
  if (rules.length > 0) {
    return [...new Set(rules)];
  }
  // A rule named on its own line of a multi-line attribute: `clippy::name,` or a bare name.
  const bare = code.replace(/^-\s*/, "").trim().replace(/,$/, "");
  if (/^(?:clippy|rustc)::[A-Za-z0-9_]+$/.test(bare) || /^[A-Za-z][A-Za-z0-9_]*$/.test(bare)) {
    const rule = bare.replace(/^(?:clippy|rustc)::/, "");
    if (!["allow", "expect", "warn", "deny", "forbid"].includes(rule)) {
      return [rule];
    }
  }
  return [];
}

function removedFixed(line) {
  const found = [];
  const code = codePart(line);
  const clean = maskRust(code, false);
  if (cfgFindings(code).some((finding) => finding.rules[0] === "cfg(clippy)")) {
    found.push("cfg(clippy)");
  }
  if (/\bdylint_lib\s*=/.test(clean) && (clean.includes("cfg(") || clean.includes("cfg_attr(") || /^\s*-?\s*(?:all|any|not)\s*\(/.test(clean) || /^\s*-?\s*dylint_lib\s*=/.test(clean))) {
    found.push("cfg(dylint_lib)");
  }
  if (/#\s*\[.*rustfmt\s*::\s*skip\b/.test(clean)) {
    found.push("rustfmt::skip");
  }
  const pathMatch = /#\s*\[\s*path\s*=\s*"((?:\\.|[^"\\])*)"/.exec(code);
  if (pathMatch !== null) {
    found.push(`#[path = "${pathMatch[1]}"]`);
  }
  const include = /\binclude\s*!\s*\(/.exec(maskRust(code, true));
  if (include !== null) {
    const open = code.indexOf("(", include.index);
    const close = findMatchingParen(maskRust(code, true), open);
    if (code.slice(open, close === -1 ? code.length : close + 1).includes(".rs")) {
      found.push("include!");
    }
  }
  const commentAt = maskRust(line, false).search(/\/\/|\/\*/);
  if (commentAt !== -1) {
    const marker = commentMarker(line.slice(commentAt).replace(/\s+$/, ""));
    if (marker !== null) {
      found.push(marker);
    }
  }
  return found;
}

/**
 * Old code that moves to another file may take its exemption with it. Each exemption may be added
 * as often as the change removes the same one (same lint) elsewhere. Trading one lint for another
 * does not pass. Only a removed directive counts, never a mention of a lint in prose or a string.
 */
export function withoutMovedExemptions(violations, removedLines) {
  const movable = new Map();
  const credit = (keyName) => movable.set(keyName, (movable.get(keyName) ?? 0) + 1);
  for (const line of removedLines) {
    for (const rule of removedRules(line)) {
      credit(rule);
    }
    for (const fixed of removedFixed(line)) {
      credit(fixed);
    }
  }
  return violations.filter((violation) => {
    if (violation.rule !== NEW_EXEMPTION_RULE) {
      return true;
    }
    if (!violation.exempted.every((rule) => (movable.get(rule) ?? 0) > 0)) {
      return true;
    }
    for (const rule of violation.exempted) {
      movable.set(rule, movable.get(rule) - 1);
    }
    return false;
  });
}
