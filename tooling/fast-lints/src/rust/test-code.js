import path from "node:path";
import { createModuleTestResolver } from "./test-modules.js";
import { isCfgTestAttribute, isTestLikeAttribute, readRustAttribute } from "./attribute-text.js";
import { createLineIndex } from "./items.js";
import { statementRangeForAttribute } from "./statements.js";
import { tokenizeRust } from "./tokens.js";

function isTestAttribute(text) {
  return isCfgTestAttribute(text) || isTestLikeAttribute(text);
}

/** The line ranges that are test code in one file because of their attributes: a `#[cfg(test)]` or test item and everything in it. */
export function testLineRanges(source) {
  const tokens = tokenizeRust(source);
  const lineAt = createLineIndex(source);
  const ranges = [];
  let depth = 0;
  for (let index = 0; index < tokens.length; index += 1) {
    const token = tokens[index];
    if (token.value === "#") {
      const attribute = readRustAttribute(tokens, source, index);
      if (attribute !== null) {
        if (attribute.inner && depth === 0 && isCfgTestAttribute(attribute.text)) {
          ranges.push({ startLine: 1, endLine: lineAt(source.length) });
        } else if (!attribute.inner && isTestAttribute(attribute.text)) {
          const range = statementRangeForAttribute(tokens, source, attribute.end);
          if (range !== null) {
            ranges.push({ startLine: lineAt(attribute.start), endLine: lineAt(range.end) });
          }
        }
        index = attribute.nextIndex - 1;
        continue;
      }
    }
    if (token.value === "{") {
      depth += 1;
    } else if (token.value === "}") {
      depth -= 1;
    }
  }
  return ranges;
}

export function lineInRanges(ranges, line) {
  return ranges.some((range) => range.startLine <= line && line <= range.endLine);
}

export function isInTestFolder(file) {
  return file.split(/[\\/]/).some((part) => ["tests", "benches", "examples"].includes(part));
}

export function createTestCodeChecker(root, sourceOf) {
  const moduleResolver = createModuleTestResolver(root);
  return async function isTestCode(place) {
    if (isInTestFolder(place.file)) {
      return true;
    }
    const absolute = path.join(root, place.file);
    if (moduleResolver.isTestModuleFile(absolute)) {
      return true;
    }
    const source = await sourceOf(place.file);
    if (source === null) {
      return false;
    }
    return lineInRanges(testLineRanges(source), place.line);
  };
}
