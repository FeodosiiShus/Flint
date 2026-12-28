import { bySpan, containsSpan, decodeRange } from "./syntax.js";
import { tokenizeRust } from "./tokens.js";
import {
  findMatchingParen,
  isCfgTestAttribute,
  isTestLikeAttribute,
  skipString,
  splitTopLevel,
} from "./attribute-text.js";
import { gapIsTrivia, statementRangeForAttribute } from "./statements.js";

export const TOO_MANY_LINES_RULE = "too_many_lines";
export const EXCESSIVE_NESTING_RULE = "excessive_nesting";
export const UNWRAP_USED_RULE = "unwrap_used";
export const DISALLOWED_METHODS_RULE = "disallowed_methods";

const ATTRIBUTE_LEVELS = new Set(["allow", "expect", "warn", "deny", "forbid"]);
const RULE_NAMES = new Set(
  [TOO_MANY_LINES_RULE, EXCESSIVE_NESTING_RULE, UNWRAP_USED_RULE, DISALLOWED_METHODS_RULE].map(
    (rule) => `clippy::${rule}`,
  ),
);
const ITEM_KINDS = new Set(["function_item", "impl_item", "trait_item", "mod_item", "const_item", "static_item"]);

function ruleDirectiveAt(text, start, word) {
  let cursor = start;
  while (cursor < text.length && /\s/.test(text[cursor])) {
    cursor += 1;
  }
  if (text[cursor] !== "(") {
    return null;
  }
  const closeIndex = findMatchingParen(text, cursor);
  if (closeIndex === -1) {
    return null;
  }
  const rules = splitTopLevel(text.slice(cursor + 1, closeIndex))
    .map((part) => part.trim())
    .filter((ruleName) => RULE_NAMES.has(ruleName))
    .map((ruleName) => ruleName.slice("clippy::".length));
  if (rules.length === 0 || (word !== "allow" && word !== "expect")) {
    return { closeIndex };
  }
  return { closeIndex, directive: { level: word, rules: [...new Set(rules)] } };
}

function scanRuleAttributes(text) {
  const directives = [];
  let index = 0;
  while (index < text.length) {
    const character = text[index];
    if (character === '"') {
      index = skipString(text, index);
      continue;
    }
    if (!/[A-Za-z_]/.test(character)) {
      index += 1;
      continue;
    }
    let end = index + 1;
    while (end < text.length && /[A-Za-z0-9_]/.test(text[end])) {
      end += 1;
    }
    const word = text.slice(index, end);
    if (ATTRIBUTE_LEVELS.has(word)) {
      const parsed = ruleDirectiveAt(text, end, word);
      if (parsed !== null) {
        if (parsed.directive !== undefined) directives.push(parsed.directive);
        index = parsed.closeIndex + 1;
        continue;
      }
    }
    index = end;
  }
  return directives;
}

function attachedOuterAttributes(item, outerAttributes, buffer) {
  let low = 0;
  let high = outerAttributes.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (outerAttributes[middle].end <= item.start) {
      low = middle + 1;
    } else {
      high = middle;
    }
  }
  const attached = [];
  let cursor = item.start;
  for (let index = low - 1; index >= 0; index -= 1) {
    const attribute = outerAttributes[index];
    if (attribute.end > cursor) {
      break;
    }
    if (!gapIsTrivia(decodeRange(buffer, attribute.end, cursor))) {
      break;
    }
    attached.unshift(attribute);
    cursor = attribute.start;
  }
  return attached;
}

function recordExemption(exemptions, testRanges, attributeText, targetRange) {
  if (targetRange === null) {
    return;
  }
  for (const directive of scanRuleAttributes(attributeText)) {
    for (const rule of directive.rules) {
      const ranges = exemptions.get(rule);
      if (ranges !== undefined) {
        ranges.push(targetRange);
      }
    }
  }
  if (isCfgTestAttribute(attributeText) || isTestLikeAttribute(attributeText)) {
    testRanges.push(targetRange);
  }
}

export function collectRuleExemptions({ source, buffer, nodes, indexRange }) {
  const outerAttributes = nodes.filter((node) => node.kind === "attribute_item").sort(bySpan);
  const innerAttributes = nodes.filter((node) => node.kind === "inner_attribute_item").sort(bySpan);
  const blocks = nodes.filter((node) => node.kind === "block").sort(bySpan);
  const items = nodes.filter((node) => ITEM_KINDS.has(node.kind)).sort(bySpan);
  const exemptions = new Map(
    [TOO_MANY_LINES_RULE, EXCESSIVE_NESTING_RULE, UNWRAP_USED_RULE, DISALLOWED_METHODS_RULE].map((rule) => [rule, []]),
  );
  const testRanges = [];
  const attachedTargets = new Map();
  for (const item of items) {
    for (const attribute of attachedOuterAttributes(item, outerAttributes, buffer)) {
      if (!attachedTargets.has(attribute)) {
        attachedTargets.set(attribute, indexRange(item));
      }
    }
  }
  let tokens = null;
  for (const attribute of outerAttributes) {
    const target =
      attachedTargets.get(attribute) ??
      statementRangeForAttribute((tokens ??= tokenizeRust(source)), source, indexRange(attribute).end);
    recordExemption(exemptions, testRanges, decodeRange(buffer, attribute.start, attribute.end), target);
  }
  const containers = [...blocks, ...items].map((node) => indexRange(node));
  for (const attribute of innerAttributes) {
    const attrRange = indexRange(attribute);
    let targetRange = { start: 0, end: source.length };
    let targetSpan = Number.POSITIVE_INFINITY;
    for (const range of containers) {
      if (containsSpan(range, attrRange) && range.end - range.start < targetSpan) {
        targetRange = range;
        targetSpan = range.end - range.start;
      }
    }
    recordExemption(exemptions, testRanges, decodeRange(buffer, attribute.start, attribute.end), targetRange);
  }
  return { exemptions, testRanges };
}
