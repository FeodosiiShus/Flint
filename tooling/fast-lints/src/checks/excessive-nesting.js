import { EXCESSIVE_NESTING_RULE } from "../rust/attributes.js";
import { bySpan, containsSpan } from "../rust/syntax.js";

function findBodyDeclarationList(item, declarationLists) {
  let best = null;
  for (const declaration of declarationLists) {
    if (
      declaration.start > item.start &&
      declaration.end === item.end &&
      (best === null || declaration.start < best.start)
    ) {
      best = declaration;
    }
  }
  return best;
}

export function findExcessiveNestingViolations(context) {
  const limit = context.config.excessiveNesting;
  if (limit === 0) {
    return [];
  }
  const declarationLists = context.nodes.filter((node) => node.kind === "declaration_list");
  const specs = [
    ...context.nodes.filter((node) => node.kind === "block").map((node) => ({ node, kind: "block" })),
    ...context.nodes.filter((node) => node.kind === "impl_item").map((node) => ({ node, kind: "item" })),
    ...context.nodes.filter((node) => node.kind === "trait_item").map((node) => ({ node, kind: "item" })),
    ...context.nodes
      .filter((node) => node.kind === "mod_item" && findBodyDeclarationList(node, declarationLists) !== null)
      .map((node) => ({ node, kind: "item" })),
  ].sort((left, right) => bySpan(left.node, right.node));
  const stack = [];
  const violations = [];
  for (const spec of specs) {
    const node = spec.node;
    while (stack.length > 0 && !containsSpan(stack[stack.length - 1].node, node)) {
      stack.pop();
    }
    const depth = stack.length + 1;
    const inheritedBlocked = stack.length > 0 ? stack[stack.length - 1].blocked : false;
    let blocked = inheritedBlocked;
    if (!inheritedBlocked && depth > limit) {
      if (!context.isExempt(EXCESSIVE_NESTING_RULE, context.indexRange(node))) {
        violations.push({
          line: node.line,
          endLine: node.endLine,
          column: node.column,
          rule: EXCESSIVE_NESTING_RULE,
          message: `this block is too nested (${depth}/${limit}); do not add allow or expect`,
        });
      }
      blocked = true;
    }
    stack.push({ node, blocked });
  }
  return violations;
}
