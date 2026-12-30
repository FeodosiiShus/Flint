import { UNWRAP_USED_RULE } from "../rust/attributes.js";
import { bySpan } from "../rust/syntax.js";

function unwrapMethod(text) {
  const match = /\.(unwrap_err|unwrap)\s*\(\s*\)\s*$/.exec(text.trim());
  return match === null ? "unwrap" : match[1];
}

export function findUnwrapUsedViolations(context) {
  const nodes = context.nodes.filter((node) => node.kind === UNWRAP_USED_RULE).sort(bySpan);
  const { allowUnwrapInConsts, allowUnwrapInTests } = context.config;
  const violations = [];
  for (const node of nodes) {
    const range = context.indexRange(node);
    if (allowUnwrapInConsts && context.isInConstContext(range)) {
      continue;
    }
    if (allowUnwrapInTests && context.isTestCode(range)) {
      continue;
    }
    const method = unwrapMethod(context.decode(node));
    violations.push({
      line: node.line,
      endLine: node.endLine,
      column: node.column,
      rule: UNWRAP_USED_RULE,
      message: `.${method}() can close the app; handle the missing value with ?, let else or unwrap_or. .expect("why") is only for what the code around it guarantees. Do not add allow or expect`,
    });
  }
  return violations;
}
