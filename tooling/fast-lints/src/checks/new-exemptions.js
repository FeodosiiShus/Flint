import { PANIC_RULES } from "../panic-rules.js";
import { scanRuleAttributes } from "../rust/attributes.js";
import { bySpan } from "../rust/syntax.js";

const NEW_EXEMPTION_RULE = "new_exemption";
const LIMITS = ["too_many_lines", "excessive_nesting", "let_underscore_must_use", "mod_module_files"];
// Groups that contain one of the rules.
const GROUPS = ["all", "restriction", "pedantic", "complexity", "warnings"];
const GUARDED = new Set([...PANIC_RULES, ...LIMITS, ...GROUPS]);

function onlyInTests(attributeText) {
  return /\bcfg_attr\(\s*test\s*,/.test(attributeText);
}

function guardedRules(attributeText) {
  const rules = scanRuleAttributes(attributeText).flatMap((directive) => directive.rules);
  return [...new Set(rules)].filter((rule) => GUARDED.has(rule));
}

/** Attributes that switch off a rule. Only the changed ones are reported, see pipeline.js. */
export function findNewExemptions(context) {
  const violations = [];
  const attributes = context.nodes.filter((node) => ["attribute_item", "inner_attribute_item"].includes(node.kind));
  for (const node of attributes.sort(bySpan)) {
    const text = context.decode(node);
    const exempted = guardedRules(text);
    if (exempted.length === 0 || onlyInTests(text) || context.isTestCode(context.indexRange(node))) {
      continue;
    }
    const { line, endLine, column } = node;
    violations.push({
      line,
      endLine,
      column,
      rule: NEW_EXEMPTION_RULE,
      exempted,
      message: `change the code instead of switching off ${exempted.join(", ")}`,
    });
  }
  return violations;
}

/**
 * Old code that moves to another file may take the attribute for its length with it. So each limit
 * may be switched off as often as the change removes such an attribute elsewhere.
 */
export function withoutMovedExemptions(violations, removedLines) {
  const movable = new Map(
    LIMITS.map((limit) => {
      const attribute = new RegExp(`clippy::${limit}\\b`);
      return [limit, removedLines.filter((line) => attribute.test(line) && !/\b(deny|forbid)\b/.test(line)).length];
    }),
  );
  return violations.filter((violation) => {
    if (violation.rule !== NEW_EXEMPTION_RULE || !violation.exempted.every((rule) => movable.get(rule) > 0)) {
      return true;
    }
    for (const rule of violation.exempted) {
      movable.set(rule, movable.get(rule) - 1);
    }
    return false;
  });
}
