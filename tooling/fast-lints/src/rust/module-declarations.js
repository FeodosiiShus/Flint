import { isCfgTestAttribute, pathFromAttribute, readRustAttribute } from "./attribute-text.js";
import { tokenizeRust } from "./tokens.js";

function skipVisibility(tokens, index) {
  if (tokens[index]?.value !== "(") {
    return index;
  }
  let depth = 0;
  while (index < tokens.length) {
    if (tokens[index].value === "(") {
      depth += 1;
    } else if (tokens[index].value === ")") {
      depth -= 1;
      if (depth === 0) {
        return index + 1;
      }
    }
    index += 1;
  }
  return index;
}

function inModuleContext(braceStack) {
  return !braceStack.some((entry) => entry.kind === "other");
}

function markCfgTest(braceStack, state) {
  if (braceStack.length === 0) {
    state.fileCfgTest = true;
    return;
  }
  const top = braceStack[braceStack.length - 1];
  if (top.kind === "module") {
    top.cfgTest = true;
  }
}

function handleAttribute(tokens, source, index, braceStack, state) {
  const attribute = readRustAttribute(tokens, source, index);
  if (attribute === null) {
    return null;
  }
  if (attribute.inner) {
    if (isCfgTestAttribute(attribute.text)) {
      markCfgTest(braceStack, state);
    }
  } else {
    state.pendingAttributes.push(attribute.text);
  }
  return attribute.nextIndex;
}

function findPathAttr(attributes) {
  for (const text of attributes) {
    const value = pathFromAttribute(text);
    if (value !== null) {
      return value;
    }
  }
  return null;
}

function buildDeclaration(tokens, index, braceStack, pendingAttributes) {
  const nameToken = tokens[index + 1];
  const after = tokens[index + 2];
  if (nameToken?.kind !== "ident" || (after?.value !== ";" && after?.value !== "{")) {
    return null;
  }
  const inlineNames = braceStack.filter((entry) => entry.kind === "module").map((entry) => entry.name);
  const inheritedCfgTest = braceStack.some((entry) => entry.kind === "module" && entry.cfgTest);
  const ownCfgTest = pendingAttributes.some((text) => isCfgTestAttribute(text));
  const name = nameToken.value.replace(/^r#/, "");
  const declaration = {
    name,
    pathAttr: findPathAttr(pendingAttributes),
    cfgTest: inheritedCfgTest || ownCfgTest,
    inlineNames,
  };
  return { declaration, inline: after.value === "{" };
}

function tryModuleDeclaration(tokens, index, braceStack, state, declarations) {
  if (tokens[index].value !== "mod" || !inModuleContext(braceStack)) {
    return null;
  }
  const result = buildDeclaration(tokens, index, braceStack, state.pendingAttributes);
  if (result === null) {
    return null;
  }
  if (result.inline) {
    braceStack.push({ kind: "module", name: result.declaration.name, cfgTest: result.declaration.cfgTest });
  } else {
    declarations.push(result.declaration);
  }
  state.pendingAttributes = [];
  return index + 3;
}

export function parseRustModuleInfo(source) {
  const tokens = tokenizeRust(source);
  const declarations = [];
  const state = { fileCfgTest: false, pendingAttributes: [] };
  const braceStack = [];
  let index = 0;
  while (index < tokens.length) {
    const token = tokens[index];
    if (token.value === "#") {
      const next = handleAttribute(tokens, source, index, braceStack, state);
      if (next !== null) {
        index = next;
        continue;
      }
    }
    if (token.value === "pub") {
      index = skipVisibility(tokens, index + 1);
      continue;
    }
    const next = tryModuleDeclaration(tokens, index, braceStack, state, declarations);
    if (next !== null) {
      index = next;
      continue;
    }
    if (token.value === "{") {
      braceStack.push({ kind: "other" });
    } else if (token.value === "}") {
      braceStack.pop();
    }
    state.pendingAttributes = [];
    index += 1;
  }
  return { fileCfgTest: state.fileCfgTest, declarations };
}
