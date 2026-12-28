import { readRustAttribute } from "./attribute-text.js";

function firstTokenAtOrAfter(tokens, index) {
  let low = 0;
  let high = tokens.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (tokens[middle].start < index) {
      low = middle + 1;
    } else {
      high = middle;
    }
  }
  return low;
}

function nextDeclarationToken(tokens, source, index) {
  while (index < tokens.length && tokens[index].value === "#") {
    const attribute = readRustAttribute(tokens, source, index);
    if (attribute === null) {
      break;
    }
    index = attribute.nextIndex;
  }
  return index;
}

function openDelimiter(value, state) {
  if (value === "(") {
    state.paren += 1;
  } else if (value === "[") {
    state.bracket += 1;
  } else if (value === "{") {
    state.brace += 1;
  }
}

function closeDelimiter(value, state) {
  if (value === ")") {
    if (!state.paren && !state.bracket && !state.brace) {
      return state.lastEnd;
    }
    state.paren -= 1;
  } else if (value === "]") {
    if (!state.bracket && !state.brace && !state.paren) {
      return state.lastEnd;
    }
    state.bracket -= 1;
  } else if (value === "}") {
    if (!state.brace) {
      return state.lastEnd;
    }
    state.brace -= 1;
  }
  return null;
}

function statementEnd(tokens, startIndex) {
  const state = {
    paren: 0,
    bracket: 0,
    brace: 0,
    sawArrow: false,
    lastEnd: tokens[startIndex].start,
  };
  for (let cursor = startIndex; cursor < tokens.length; cursor += 1) {
    const token = tokens[cursor];
    const value = token.value;
    openDelimiter(value, state);
    const closed = closeDelimiter(value, state);
    if (closed !== null) {
      return closed;
    }
    if (value === ">" && cursor > startIndex && tokens[cursor - 1].value === "=") {
      state.sawArrow = true;
    }
    const top = !state.paren && !state.bracket && !state.brace;
    if (top && value === ";") {
      return token.end;
    }
    if (top && value === "," && state.sawArrow) {
      return token.end;
    }
    state.lastEnd = token.end;
    if (top && value === "}") {
      const next = tokens[cursor + 1];
      if (next === undefined || ![".", "?", ";", "else", ")", "]", ","].includes(next.value)) {
        return token.end;
      }
    }
  }
  return state.lastEnd;
}

export function statementRangeForAttribute(tokens, source, attrEndIndex) {
  const startIndex = nextDeclarationToken(tokens, source, firstTokenAtOrAfter(tokens, attrEndIndex));
  if (startIndex >= tokens.length) {
    return null;
  }
  const start = tokens[startIndex].start;
  const end = statementEnd(tokens, startIndex);
  return end > start ? { start, end } : null;
}

export function gapIsTrivia(text) {
  let index = 0;
  while (index < text.length) {
    if (/\s/.test(text[index])) {
      index += 1;
      continue;
    }
    if (text.startsWith("//", index)) {
      const newline = text.indexOf("\n", index + 2);
      index = newline === -1 ? text.length : newline + 1;
      continue;
    }
    if (text.startsWith("/*", index)) {
      index += 2;
      let depth = 1;
      while (index < text.length && depth > 0) {
        if (text.startsWith("/*", index)) {
          depth += 1;
          index += 2;
        } else if (text.startsWith("*/", index)) {
          depth -= 1;
          index += 2;
        } else {
          index += 1;
        }
      }
      continue;
    }
    return false;
  }
  return true;
}
