function stripWhitespaceOutsideStrings(text) {
  let result = "";
  let inString = false;
  let escaped = false;
  for (const character of text) {
    if (!inString && character !== '"') {
      if (!/\s/.test(character)) result += character;
      continue;
    }
    result += character;
    if (!inString) inString = true;
    else if (escaped) escaped = false;
    else if (character === "\\") escaped = true;
    else if (character === '"') inString = false;
  }
  return result;
}

export function skipString(text, start) {
  let index = start + 1;
  while (index < text.length) {
    if (text[index] === "\\") {
      index += 2;
    } else if (text[index] === '"') {
      return index + 1;
    } else {
      index += 1;
    }
  }
  return index;
}

export function findMatchingParen(text, openIndex) {
  let depth = 0;
  for (let index = openIndex; index < text.length; index += 1) {
    const character = text[index];
    if (character === '"') {
      index = skipString(text, index) - 1;
      continue;
    }
    if (character === "(") depth += 1;
    else if (character === ")" && --depth === 0) return index;
  }
  return -1;
}

export function splitTopLevel(text) {
  const parts = [];
  let start = 0;
  let depth = 0;
  let index = 0;
  while (index < text.length) {
    const character = text[index];
    if (character === '"') {
      index = skipString(text, index);
      continue;
    }
    if ("([{".includes(character)) depth += 1;
    else if (")]}".includes(character)) depth -= 1;
    else if (character === "," && depth === 0) {
      parts.push(text.slice(start, index));
      start = index + 1;
    }
    index += 1;
  }
  parts.push(text.slice(start));
  return parts;
}

function attributeBody(text) {
  const normalized = stripWhitespaceOutsideStrings(text);
  if (!normalized.startsWith("#")) {
    return null;
  }
  const body = normalized.startsWith("#!") ? normalized.slice(2) : normalized.slice(1);
  if (!body.startsWith("[") || !body.endsWith("]")) {
    return null;
  }
  return body.slice(1, -1);
}

const NOT_IN_THE_APP = new Set(["test", 'feature="test-support"', 'feature="bench-support"']);

/** Whether a condition is false whenever the app is built, whatever the other settings are. */
function neverInTheApp(condition) {
  const [, operator] = /^(any|all)\(/.exec(condition) ?? [];
  if (operator === undefined) {
    return NOT_IN_THE_APP.has(condition);
  }
  const parts = splitTopLevel(condition.slice(operator.length + 1, -1)).filter((part) => part !== "");
  return operator === "any" ? parts.every(neverInTheApp) : parts.some(neverInTheApp);
}

/** An attribute such as `#[cfg(any(test, feature = "test-support"))]`. */
export function isCfgTestAttribute(text) {
  const [, condition] = /^cfg\((.*?),?\)$/s.exec(attributeBody(text) ?? "") ?? [];
  return condition !== undefined && neverInTheApp(condition);
}

export function isTestLikeAttribute(text) {
  const body = attributeBody(text);
  if (body === null) return false;
  let end = 0;
  while (end < body.length && /[A-Za-z0-9_:]/.test(body[end])) end += 1;
  const pathText = body.slice(0, end);
  if (pathText.length === 0) return false;
  const segments = pathText.split("::");
  return segments[segments.length - 1] === "test";
}

function decodeStringLiteral(literal) {
  const body = literal.slice(1, -1);
  const escapes = { n: "\n", r: "\r", t: "\t", 0: "\0" };
  let result = "";
  for (let index = 0; index < body.length; index += 1) {
    if (body[index] !== "\\") {
      result += body[index];
      continue;
    }
    index += 1;
    const escaped = body[index];
    if (escaped !== undefined) result += escapes[escaped] ?? escaped;
  }
  return result;
}

export function pathFromAttribute(text) {
  const match = /^#\[\s*path\s*=\s*("(?:[^"\\]|\\.)*")\s*\]$/.exec(text.trim());
  return match === null ? null : decodeStringLiteral(match[1]);
}

export function readRustAttribute(tokens, source, index) {
  if (tokens[index]?.value !== "#") {
    return null;
  }
  let cursor = index + 1;
  let inner = false;
  if (tokens[cursor]?.value === "!") {
    inner = true;
    cursor += 1;
  }
  if (tokens[cursor]?.value !== "[") {
    return null;
  }
  let depth = 0;
  let endIndex = cursor;
  while (endIndex < tokens.length) {
    const value = tokens[endIndex].value;
    if (value === "[") {
      depth += 1;
    } else if (value === "]") {
      depth -= 1;
      if (depth === 0) {
        break;
      }
    }
    endIndex += 1;
  }
  if (depth !== 0 || endIndex >= tokens.length) return null;
  const start = tokens[index].start;
  const end = tokens[endIndex].end;
  return { inner, text: source.slice(start, end), start, end, nextIndex: endIndex + 1 };
}
