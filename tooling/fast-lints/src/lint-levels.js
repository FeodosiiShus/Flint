import { readRustAttribute } from "./rust/attribute-text.js";
import { createLineIndex } from "./rust/items.js";
import { statementRangeForAttribute } from "./rust/statements.js";
import { tokenizeRust } from "./rust/tokens.js";

// Where the attributes of one file set the level of a Clippy rule.

function attributesNaming(source, tokens, rule, levels) {
  const name = new RegExp(`\\bclippy::${rule}\\b`);
  const level = new RegExp(`\\b(?:${levels})\\(`);
  const found = [];
  let depth = 0;
  for (let index = 0; index < tokens.length; index += 1) {
    const attribute = tokens[index].value === "#" ? readRustAttribute(tokens, source, index) : null;
    if (attribute !== null) {
      if (level.test(attribute.text) && name.test(attribute.text)) {
        found.push({ attribute, depth });
      }
      index = attribute.nextIndex - 1;
    } else if (tokens[index].value === "{") {
      depth += 1;
    } else if (tokens[index].value === "}") {
      depth -= 1;
    }
  }
  return found;
}

/** Whether the root of a crate forbids the rule for the whole crate. */
export function forbidsRule(source, rule) {
  return attributesNaming(source, tokenizeRust(source), rule, "forbid").some(
    ({ attribute, depth }) => attribute.inner && depth === 0,
  );
}

/** The line ranges in which an `allow` or `expect` covers the rule. */
export function coveredRanges(source, rule) {
  const tokens = tokenizeRust(source);
  const lineAt = createLineIndex(source);
  return attributesNaming(source, tokens, rule, "allow|expect").flatMap(({ attribute, depth }) => {
    if (attribute.inner) {
      // Inside a block it covers that block. Taking the whole file for it only reports less.
      return [{ startLine: depth === 0 ? 1 : lineAt(attribute.start), endLine: lineAt(source.length) }];
    }
    const range = statementRangeForAttribute(tokens, source, attribute.end);
    return range === null ? [] : [{ startLine: lineAt(attribute.start), endLine: lineAt(range.end) }];
  });
}
