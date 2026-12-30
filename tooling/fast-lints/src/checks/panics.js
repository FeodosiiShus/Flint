import { bySpan } from "../rust/syntax.js";

const MISSING = "take it with .get(..) and handle None";
const CHECKS = [
  {
    kind: "index_expression",
    rule: "indexing_slicing",
    message: `[..] closes the app when there is nothing at that place or it isn't the start of a letter; ${MISSING}`,
  },
  {
    kind: "disguised_indexing",
    rule: "disguised_indexing",
    message: ".expect(..) on a place that may be empty closes the app like an index; handle None",
  },
  { kind: "panic", rule: "panic", message: "panic! closes the app; return an error" },
  { kind: "unimplemented", rule: "unimplemented", message: "unimplemented! closes the app; return an error" },
];

/**
 * `color[3]` is fine for an array and wrong for a `Vec`, and `json["name"]` is fine for JSON. Only
 * the lints in CI know the type. `items[..]` is always fine.
 */
function mayBeFine(text) {
  return /\[\s*([\d_]+(usize)?|"[^"]*"|\.\.)\s*\]$/.test(text);
}

function isRange(text) {
  return /\.\.[^[\]]*\]$/.test(text);
}

export function findPanics(context) {
  const violations = [];
  for (const { kind, rule, message } of CHECKS) {
    for (const node of context.nodes.filter((candidate) => candidate.kind === kind).sort(bySpan)) {
      const range = context.indexRange(node);
      if (context.isTestCode(range) || context.isInConstContext(range)) {
        continue;
      }
      const isIndex = kind === "index_expression";
      const text = context.decode(node);
      if (isIndex && mayBeFine(text)) {
        continue;
      }
      const { line, endLine, column } = node;
      violations.push({
        line,
        endLine,
        column,
        rule,
        message: `${message}. Do not add allow or expect`,
        // A type may define `[..]` itself, in a way that can't fail.
        dependsOnType: isIndex && !isRange(text),
      });
    }
  }
  return violations;
}
