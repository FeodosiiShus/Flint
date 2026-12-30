import { statSync } from "node:fs";
import path from "node:path";
import { run } from "../tools/run.js";

const MAX_BATCH_BYTES = 4 * 1024 * 1024;
const NODE_KINDS = [
  "function_item",
  "block",
  "impl_item",
  "trait_item",
  "mod_item",
  "declaration_list",
  "const_item",
  "static_item",
  "const_block",
  "attribute_item",
  "inner_attribute_item",
  "index_expression",
];
const GETTERS = [
  "get",
  "get_mut",
  "first",
  "first_mut",
  "last",
  "last_mut",
  "front",
  "front_mut",
  "back",
  "back_mut",
  "nth",
  "split_first",
  "split_last",
  "split_at_checked",
];

function rule(id, body) {
  return `id: ${id}\nlanguage: Rust\nseverity: hint\nrule:\n${body}`;
}

function anyOf(id, patterns) {
  return rule(id, `  any:\n${patterns.map((pattern) => `    - pattern: ${JSON.stringify(pattern)}\n`).join("")}`);
}

const BASE_RULES = [
  ...NODE_KINDS.map((kind) => rule(`sg-${kind}`, `  kind: ${kind}\n`)),
  anyOf("sg-unwrap_used", ["$A.unwrap()", "$A.unwrap_err()"]),
  anyOf("sg-panic", ["panic!($$$)"]),
  anyOf("sg-unimplemented", ["unimplemented!($$$)"]),
  anyOf(
    "sg-disguised_indexing",
    GETTERS.map((getter) => `$A.${getter}($$$).expect($$$)`),
  ),
].join("---\n");

function rulesText(disallowedPaths) {
  if (disallowedPaths.length === 0) {
    return BASE_RULES;
  }
  const patterns = disallowedPaths.flatMap((disallowedPath) => [
    `${disallowedPath}($$$ARGS)`,
    `::${disallowedPath}($$$ARGS)`,
  ]);
  return `${BASE_RULES}---\n${anyOf("sg-disallowed_methods", patterns)}`;
}

function parseMatches(stdout, root) {
  const nodes = [];
  for (const line of stdout.split("\n")) {
    if (line.length === 0) {
      continue;
    }
    let match;
    try {
      match = JSON.parse(line);
    } catch (error) {
      throw new Error(`ast-grep returned invalid JSON: ${error.message}`);
    }
    const ruleId = match.ruleId ?? "";
    nodes.push({
      kind: ruleId.startsWith("sg-") ? ruleId.slice(3) : ruleId,
      file: path.resolve(root, match.file),
      start: match.range.byteOffset.start,
      end: match.range.byteOffset.end,
      line: match.range.start.line + 1,
      endLine: match.range.end.line + 1,
      column: match.range.start.column + 1,
    });
  }
  return nodes;
}

function batchesBySourceSize(files) {
  const batches = [];
  let batch = [];
  let batchBytes = 0;
  for (const file of files) {
    const bytes = statSync(file).size;
    if (batch.length > 0 && batchBytes + bytes > MAX_BATCH_BYTES) {
      batches.push(batch);
      batch = [];
      batchBytes = 0;
    }
    batch.push(file);
    batchBytes += bytes;
  }
  if (batch.length > 0) {
    batches.push(batch);
  }
  return batches;
}

async function scanBatch(root, files, rules) {
  const result = await run("ast-grep", ["scan", "--inline-rules", rules, "--json=stream", ...files], {
    cwd: root,
    timeoutMs: 60000,
  });
  if (result.status !== 0) {
    const detail = (result.stderr ?? "").trim();
    throw new Error(`ast-grep scan failed${detail.length > 0 ? `: ${detail}` : ` with status ${result.status}`}`);
  }
  return parseMatches(result.stdout ?? "", root);
}

export async function scanRustSyntax(root, absoluteFiles, disallowedPaths) {
  const paths = [...new Set(disallowedPaths)].sort();
  const rules = rulesText(paths);
  const nodes = [];
  for (const batch of batchesBySourceSize(absoluteFiles)) {
    nodes.push(...(await scanBatch(root, batch, rules)));
  }
  return nodes;
}

export function byteIndexMap(source, byteLength) {
  const map = new Uint32Array(byteLength + 1);
  let byte = 0;
  let index = 0;
  while (index < source.length) {
    map[byte] = index;
    const codePoint = source.codePointAt(index);
    const length = codePoint > 0xffff ? 2 : 1;
    const bytes = codePoint <= 0x7f ? 1 : codePoint <= 0x7ff ? 2 : codePoint <= 0xffff ? 3 : 4;
    for (let offset = 1; offset < bytes; offset += 1) {
      map[byte + offset] = index;
    }
    byte += bytes;
    index += length;
  }
  map[byte] = source.length;
  return map;
}

export function decodeRange(buffer, start, end) {
  return buffer.subarray(start, end).toString("utf8");
}

export function bySpan(left, right) {
  return left.start - right.start || right.end - left.end;
}

export function containsSpan(container, inner) {
  return container.start <= inner.start && inner.end <= container.end;
}
