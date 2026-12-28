const IDENT_START = /[\p{ID_Start}_]/u;
const IDENT_CONTINUE = /[\p{ID_Continue}]/u;

function codePointAt(text, index) {
  if (index >= text.length) return { character: "", length: 1 };
  const codePoint = text.codePointAt(index);
  return { character: String.fromCodePoint(codePoint), length: codePoint > 0xffff ? 2 : 1 };
}

function blockCommentEnd(text, start) {
  let index = start + 2;
  let depth = 1;
  while (index < text.length && depth > 0) {
    if (text[index] === "/" && text[index + 1] === "*") {
      depth += 1;
      index += 2;
    } else if (text[index] === "*" && text[index + 1] === "/") {
      depth -= 1;
      index += 2;
    } else index += 1;
  }
  return index;
}

function skipTrivia(text, start) {
  let index = start;
  while (index < text.length) {
    if (/\s/.test(text[index])) {
      index += 1;
      continue;
    }
    if (text[index] === "/" && text[index + 1] === "/") {
      const newline = text.indexOf("\n", index + 2);
      index = newline === -1 ? text.length : newline + 1;
      continue;
    }
    if (text[index] === "/" && text[index + 1] === "*") {
      index = blockCommentEnd(text, index);
      continue;
    }
    return index;
  }
  return index;
}

function rawStringEnd(text, start) {
  let index = start;
  if (text[index] === "b" || text[index] === "c") index += 1;
  if (text[index] !== "r") return -1;
  index += 1;
  let hashes = 0;
  while (text[index] === "#") {
    hashes += 1;
    index += 1;
  }
  if (text[index] !== '"') return -1;
  const closing = `"${"#".repeat(hashes)}`;
  const end = text.indexOf(closing, index + 1);
  return end === -1 ? text.length : end + closing.length;
}

function quotedEnd(text, start, quote) {
  let index = start + 1;
  while (index < text.length) {
    const character = text[index];
    if (character === "\\") {
      index += 2;
      continue;
    }
    if (character === quote) return index + 1;
    index += 1;
  }
  return text.length;
}

function charLiteralEnd(text, index) {
  const next = text[index + 1];
  if (next === "\\") {
    let cursor = index + 2;
    while (cursor < text.length && text[cursor] !== "'") cursor += 1;
    return cursor < text.length ? cursor + 1 : text.length;
  }
  return next !== undefined && text[index + 2] === "'" ? index + 3 : -1;
}

function literalTokenEnd(text, start) {
  const rawEnd = rawStringEnd(text, start);
  if (rawEnd !== -1) return rawEnd;
  if (text[start] === '"') return quotedEnd(text, start, '"');
  if ((text[start] === "b" || text[start] === "c") && text[start + 1] === '"') {
    return quotedEnd(text, start + 1, '"');
  }
  if (text[start] === "'") return charLiteralEnd(text, start);
  return -1;
}

function continueIdent(text, cursor) {
  let end = cursor;
  while (end < text.length) {
    const next = codePointAt(text, end);
    if (!IDENT_CONTINUE.test(next.character)) break;
    end += next.length;
  }
  return end;
}

function rawIdentEnd(text, index) {
  const after = codePointAt(text, index + 2);
  if (!IDENT_START.test(after.character)) return -1;
  return continueIdent(text, index + 2 + after.length);
}

function identOrPunct(text, index) {
  const current = codePointAt(text, index);
  if (!IDENT_START.test(current.character)) {
    return { kind: "punct", value: current.character, start: index, end: index + current.length };
  }
  const end = continueIdent(text, index + current.length);
  return { kind: "ident", value: text.slice(index, end), start: index, end };
}

function nextToken(text, index) {
  const literalEnd = literalTokenEnd(text, index);
  if (literalEnd !== -1) return { kind: "literal", start: index, end: literalEnd };
  if (text[index] === "r" && text[index + 1] === "#") {
    const end = rawIdentEnd(text, index);
    if (end !== -1) return { kind: "ident", value: text.slice(index, end), start: index, end };
  }
  return identOrPunct(text, index);
}

export function tokenizeRust(text) {
  const tokens = [];
  let index = 0;
  while (index < text.length) {
    index = skipTrivia(text, index);
    if (index >= text.length) break;
    const token = nextToken(text, index);
    tokens.push(token);
    index = token.end;
  }
  return tokens;
}
