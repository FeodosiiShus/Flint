import { tokenizeRust } from "./tokens.js";

const ITEM_KEYWORDS = new Set(["fn", "struct", "enum", "trait", "impl"]);
const MODIFIERS = new Set(["pub", "async", "unsafe", "const", "default", "extern"]);

export function createLineIndex(source) {
  const starts = [0];
  for (let index = 0; index < source.length; index += 1) {
    if (source[index] === "\n") {
      starts.push(index + 1);
    }
  }
  return (offset) => {
    let low = 0;
    let high = starts.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (starts[middle] <= offset) {
        low = middle + 1;
      } else {
        high = middle;
      }
    }
    return low;
  };
}

function matchingBrace(tokens, openIndex) {
  let depth = 0;
  for (let index = openIndex; index < tokens.length; index += 1) {
    if (tokens[index].value === "{") {
      depth += 1;
    } else if (tokens[index].value === "}") {
      depth -= 1;
      if (depth === 0) {
        return index;
      }
    }
  }
  return tokens.length - 1;
}

/** The token that ends the item starting at `startIndex`: its closing brace, or the `;` before it. */
export function itemEndTokenIndex(tokens, startIndex) {
  let paren = 0;
  let bracket = 0;
  for (let index = startIndex; index < tokens.length; index += 1) {
    const value = tokens[index].value;
    if (value === "(") {
      paren += 1;
    } else if (value === ")") {
      paren -= 1;
    } else if (value === "[") {
      bracket += 1;
    } else if (value === "]") {
      bracket -= 1;
    } else if (paren === 0 && bracket === 0 && value === "{") {
      return matchingBrace(tokens, index);
    } else if (paren === 0 && bracket === 0 && value === ";") {
      return index;
    } else if (paren === 0 && bracket === 0 && value === "}") {
      return index - 1;
    }
  }
  return tokens.length - 1;
}

function matchingParen(tokens, closeIndex) {
  let depth = 0;
  for (let index = closeIndex; index >= 0; index -= 1) {
    if (tokens[index].value === ")") {
      depth += 1;
    } else if (tokens[index].value === "(") {
      depth -= 1;
      if (depth === 0) {
        return index;
      }
    }
  }
  return -1;
}

function atItemBoundary(tokens, index) {
  let cursor = index - 1;
  // Walk back over a stretch of modifiers and a restricted visibility `pub(..)`, so a `pub(crate) fn`
  // and a plain `pub fn` are both recognised; the stretch must end where an item can start.
  while (cursor >= 0) {
    const token = tokens[cursor];
    if (token.value === ")") {
      const open = matchingParen(tokens, cursor);
      if (open > 0 && tokens[open - 1].value === "pub") {
        cursor = open - 2;
        continue;
      }
      return false;
    }
    if (token.kind === "literal" && tokens[cursor - 1]?.value === "extern") {
      cursor -= 2;
      continue;
    }
    if (MODIFIERS.has(token.value)) {
      cursor -= 1;
      continue;
    }
    break;
  }
  const before = tokens[cursor];
  if (before === undefined) {
    return true;
  }
  return (
    before.value === "]" ||
    before.value === "{" ||
    before.value === "}" ||
    before.value === ";"
  );
}

function withAttributesAbove(lines, startLine) {
  let start = startLine;
  while (start > 1 && lines[start - 2].trimStart().startsWith("#[")) {
    start -= 1;
  }
  return start;
}

/** The line ranges of the functions, structs, enums, traits and impls in one file, nested items included. */
export function findItems(source) {
  const tokens = tokenizeRust(source);
  const lineAt = createLineIndex(source);
  const lines = source.split("\n");
  const items = [];
  for (let index = 0; index < tokens.length; index += 1) {
    const token = tokens[index];
    if (!ITEM_KEYWORDS.has(token.value) || !atItemBoundary(tokens, index)) {
      continue;
    }
    const endToken = tokens[itemEndTokenIndex(tokens, index)];
    if (endToken === undefined) {
      continue;
    }
    const startLine = withAttributesAbove(lines, lineAt(token.start));
    items.push({ startLine, endLine: lineAt(endToken.end) });
  }
  return items;
}

/** The smallest item that contains `line`, or null when no item does. */
export function smallestItemContaining(items, line) {
  let best = null;
  for (const item of items) {
    if (item.startLine <= line && line <= item.endLine) {
      if (best === null || item.endLine - item.startLine < best.endLine - best.startLine) {
        best = item;
      }
    }
  }
  return best;
}
