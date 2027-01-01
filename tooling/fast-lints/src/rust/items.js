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

function stripRawIdent(value) {
  return value.replace(/^r#/, "");
}

function pathSeparatorAt(tokens, index) {
  return tokens[index]?.value === ":" && tokens[index + 1]?.value === ":";
}

/** The segments of the type path starting at `start`, and the token after it. */
function readPathSegments(tokens, start) {
  const segments = [];
  let cursor = start;
  let expectSegment = true;
  while (cursor < tokens.length) {
    const token = tokens[cursor];
    if (expectSegment) {
      if (pathSeparatorAt(tokens, cursor)) {
        cursor += 2;
        continue;
      }
      if (token.kind !== "ident") {
        break;
      }
      segments.push(stripRawIdent(token.value));
      expectSegment = false;
      cursor += 1;
      continue;
    }
    if (pathSeparatorAt(tokens, cursor)) {
      expectSegment = true;
      cursor += 2;
      continue;
    }
    break;
  }
  return { segments, next: cursor };
}

/** The imports of one `use` statement after the `use` keyword: local name, full path, or a glob prefix. */
function parseUseStatement(tokens, start) {
  const uses = [];
  const emit = (local, pathSegments, glob = false) => {
    if (pathSegments.length > 0) {
      uses.push({ local, path: [...pathSegments], glob });
    }
  };
  function parseGroup(index, prefix) {
    let cursor = index + 1;
    while (cursor < tokens.length && tokens[cursor].value !== "}") {
      const token = tokens[cursor];
      if (token.value === ",") {
        cursor += 1;
        continue;
      }
      if (token.value === "*") {
        emit(null, prefix, true);
        cursor += 1;
        continue;
      }
      const next = parsePath(cursor, prefix);
      cursor = next > cursor ? next : cursor + 1;
    }
    return cursor + 1;
  }
  function parsePath(index, prefix) {
    let pathSegments = [...prefix];
    let cursor = index;
    if (pathSeparatorAt(tokens, cursor)) {
      cursor += 2;
    }
    while (cursor < tokens.length) {
      const token = tokens[cursor];
      if (token.value === "{") {
        return parseGroup(cursor, pathSegments);
      }
      if (token.kind !== "ident") {
        break;
      }
      const name = stripRawIdent(token.value);
      const after = tokens[cursor + 1];
      if (name === "self" && pathSegments.length > 0 && (after?.value === "," || after?.value === "}")) {
        emit(pathSegments[pathSegments.length - 1], pathSegments);
        return cursor + 1;
      }
      pathSegments.push(name);
      cursor += 1;
      if (tokens[cursor]?.value === "as") {
        const alias = tokens[cursor + 1];
        if (alias?.kind === "ident") {
          emit(stripRawIdent(alias.value), pathSegments);
        }
        return cursor + 2;
      }
      if (pathSeparatorAt(tokens, cursor)) {
        cursor += 2;
        if (tokens[cursor]?.value === "{") {
          return parseGroup(cursor, pathSegments);
        }
        if (tokens[cursor]?.value === "*") {
          emit(null, pathSegments, true);
          return cursor + 1;
        }
        continue;
      }
      break;
    }
    if (pathSegments.length > prefix.length) {
      emit(pathSegments[pathSegments.length - 1], pathSegments);
    }
    return cursor;
  }
  parsePath(start, []);
  return uses;
}

/**
 * The types declared in `source`, the inherent `impl`s standing in it and its
 * `use` imports, each with the chain of inline modules around it. Only items
 * in module context count, so a type inside a function or an `impl` is left
 * out; the file's own module is for the caller to prepend.
 */
export function parseTypeModules(source) {
  const tokens = tokenizeRust(source);
  const lineAt = createLineIndex(source);
  const declarations = [];
  const impls = [];
  const uses = [];
  const inlineModules = [];
  const braceStack = [];
  const moduleOf = () => braceStack.filter((entry) => entry.kind === "module").map((entry) => entry.name);
  const inModuleContext = () => braceStack.every((entry) => entry.kind === "module");
  for (let index = 0; index < tokens.length; index += 1) {
    const token = tokens[index];
    if (token.value === "{") {
      const before = tokens[index - 1];
      const beforeThat = tokens[index - 2];
      if (before?.kind === "ident" && beforeThat?.value === "mod" && inModuleContext()) {
        braceStack.push({ kind: "module", name: stripRawIdent(before.value) });
        inlineModules.push({ name: stripRawIdent(before.value), module: moduleOf() });
      } else {
        braceStack.push({ kind: "other" });
      }
      continue;
    }
    if (token.value === "}") {
      braceStack.pop();
      continue;
    }
    if (token.kind !== "ident" || !inModuleContext() || !atItemBoundary(tokens, index)) {
      continue;
    }
    if (token.value === "struct" || token.value === "enum" || token.value === "trait" || token.value === "union") {
      const name = tokens[index + 1];
      if (name?.kind === "ident") {
        declarations.push({ name: stripRawIdent(name.value), line: lineAt(name.start), module: moduleOf() });
      }
    } else if (token.value === "use") {
      for (const imported of parseUseStatement(tokens, index + 1)) {
        uses.push({ ...imported, module: moduleOf() });
      }
    } else if (token.value === "impl") {
      let cursor = index + 1;
      if (tokens[cursor]?.value === "<") {
        let depth = 0;
        while (cursor < tokens.length) {
          if (tokens[cursor].value === "<") depth += 1;
          else if (tokens[cursor].value === ">") depth -= 1;
          cursor += 1;
          if (depth === 0) break;
        }
      }
      const { segments, next } = readPathSegments(tokens, cursor);
      if (segments.length > 0 && tokens[next]?.value !== "for") {
        const endToken = tokens[itemEndTokenIndex(tokens, index)];
        if (endToken !== undefined) {
          impls.push({
            name: segments[segments.length - 1],
            path: segments,
            startLine: lineAt(tokens[index].start),
            endLine: lineAt(endToken.end),
            module: moduleOf(),
          });
        }
      }
    }
  }
  return { declarations, impls, uses, inlineModules };
}

function dedupePaths(paths) {
  const seen = new Set();
  const result = [];
  for (const pathSegments of paths) {
    const key = pathSegments.join("\0");
    if (!seen.has(key)) {
      seen.add(key);
      result.push(pathSegments);
    }
  }
  return result;
}

/**
 * What a module path can mean from `contextModule`: `crate::`, `self::` and
 * each leading `super::` are resolved where they stand, a plain leading
 * segment is tried from the current module, from the crate root, and through
 * an import of that name in `uses`.
 */
function sameModule(a, b) {
  return a.length === b.length && a.every((segment, index) => segment === b[index]);
}

export function modulePathCandidates(contextModule, segments, uses, seen = new Set()) {
  if (segments.length === 0) {
    return [contextModule];
  }
  const [first, ...rest] = segments;
  if (first === "crate") {
    return [rest];
  }
  if (first === "self") {
    return [[...contextModule, ...rest]];
  }
  if (first === "super") {
    let count = 0;
    while (count < segments.length && segments[count] === "super") {
      count += 1;
    }
    if (count > contextModule.length) {
      return [];
    }
    return [[...contextModule.slice(0, contextModule.length - count), ...segments.slice(count)]];
  }
  const candidates = [[...contextModule, ...segments], [...segments]];
  for (const imported of uses) {
    if (imported.glob || imported.local !== first || seen.has(imported)) {
      continue;
    }
    // An import brings its name into the module it stands in only; resolving a
    // path written in another module through it would name the wrong type.
    if (!sameModule(imported.module, contextModule)) {
      continue;
    }
    const nextSeen = new Set(seen);
    nextSeen.add(imported);
    for (const base of modulePathCandidates(imported.module, imported.path, uses, nextSeen)) {
      candidates.push([...base, ...rest]);
    }
  }
  return dedupePaths(candidates);
}

/** The modules whose type an `impl` path can name, from the module the `impl` stands in. */
export function implTargetModules(impl_, uses) {
  if (impl_.path.length === 1) {
    const candidates = [[...impl_.module]];
    for (const imported of uses) {
      if (!sameModule(imported.module, impl_.module)) {
        continue;
      }
      if (imported.glob) {
        candidates.push(...modulePathCandidates(imported.module, imported.path, uses, new Set([imported])));
      } else if (imported.local === impl_.name) {
        candidates.push(...modulePathCandidates(imported.module, imported.path.slice(0, -1), uses, new Set([imported])));
      }
    }
    return dedupePaths(candidates);
  }
  return modulePathCandidates(impl_.module, impl_.path.slice(0, -1), uses);
}

/** Whether this inherent `impl` is for the type declared in `declarationModule`. */

/** Whether this inherent `impl` is for the type declared in `declarationModule`. */
export function implMatchesDeclaration(impl_, declarationModule, uses) {
  return implTargetModules(impl_, uses).some(
    (candidate) =>
      candidate.length === declarationModule.length &&
      candidate.every((segment, index) => segment === declarationModule[index]),
  );
}
