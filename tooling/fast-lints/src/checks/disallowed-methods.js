import { normalizeDisallowedPath } from "../config/clippy.js";
import { DISALLOWED_METHODS_RULE } from "../rust/attributes.js";
import { bySpan } from "../rust/syntax.js";

export function findDisallowedMethodsViolations(context) {
  const nodes = context.nodes.filter((node) => node.kind === DISALLOWED_METHODS_RULE).sort(bySpan);
  const violations = [];
  for (const node of nodes) {
    const range = context.indexRange(node);
    if (context.isExempt(DISALLOWED_METHODS_RULE, range)) {
      continue;
    }
    const text = context.decode(node);
    const open = text.indexOf("(");
    if (open === -1) {
      continue;
    }
    const callee = normalizeDisallowedPath(text.slice(0, open));
    const entry = context.config.disallowedMethods.find((method) => method.path === callee);
    if (entry === undefined) {
      continue;
    }
    let message = `${entry.path} is disallowed`;
    if (entry.reason !== undefined) {
      message += `: ${entry.reason}`;
    }
    if (entry.replacement !== undefined) {
      message += `; use ${entry.replacement}`;
    }
    message += "; do not add allow or expect";
    violations.push({
      line: node.line,
      endLine: node.endLine,
      column: node.column,
      rule: DISALLOWED_METHODS_RULE,
      message,
    });
  }
  return violations;
}
