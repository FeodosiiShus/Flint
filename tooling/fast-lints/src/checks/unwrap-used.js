import { UNWRAP_USED_RULE } from "../rust/attributes.js";
import { bySpan } from "../rust/syntax.js";

const INTEGRATION_TEST_PATH = /(^|\/)tests\//;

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
    if (context.isExempt(UNWRAP_USED_RULE, range)) {
      continue;
    }
    if (allowUnwrapInConsts && context.isInConstContext(range)) {
      continue;
    }
    if (
      allowUnwrapInTests &&
      (context.isTestRanged(range) || INTEGRATION_TEST_PATH.test(context.file) || context.isTestModuleFile())
    ) {
      continue;
    }
    const method = unwrapMethod(context.decode(node));
    violations.push({
      line: node.line,
      endLine: node.endLine,
      column: node.column,
      rule: UNWRAP_USED_RULE,
      message: `use ? or .expect("why") instead of .${method}(); do not add allow or expect`,
    });
  }
  return violations;
}
