import { TOO_MANY_LINES_RULE } from "../rust/attributes.js";
import { bySpan } from "../rust/syntax.js";

function rustLines(text) {
  const lines = [];
  let start = 0;
  for (let index = 0; index < text.length; index += 1) {
    if (text[index] === "\n") {
      let end = index;
      if (end > start && text[end - 1] === "\r") {
        end -= 1;
      }
      lines.push(text.slice(start, end));
      start = index + 1;
    }
  }
  if (start < text.length) {
    let end = text.length;
    if (end > start && text[end - 1] === "\r") {
      end -= 1;
    }
    lines.push(text.slice(start, end));
  }
  return lines;
}

function countFunctionBodyLines(bodyText) {
  const withoutBraces = bodyText.startsWith("{") && bodyText.endsWith("}") ? bodyText.slice(1, -1) : bodyText;
  const trimmed = withoutBraces.trim();
  let inComment = false;
  let count = 0;
  for (let line of rustLines(trimmed)) {
    let codeInLine = false;
    while (true) {
      line = line.trimStart();
      if (line.length === 0) {
        break;
      }
      if (inComment) {
        const end = line.indexOf("*/");
        if (end !== -1) {
          line = line.slice(end + 2);
          inComment = false;
          continue;
        }
      } else {
        const multi = line.indexOf("/*");
        const single = line.indexOf("//");
        const multiIndex = multi === -1 ? line.length : multi;
        const singleIndex = single === -1 ? line.length : single;
        if (multiIndex > 0 && singleIndex > 0) {
          codeInLine = true;
        }
        if (multiIndex < singleIndex) {
          line = line.slice(multiIndex + 2);
          inComment = true;
          continue;
        }
      }
      break;
    }
    if (codeInLine) {
      count += 1;
    }
  }
  return count;
}

function findFunctionBody(node, blocks) {
  let best = null;
  for (const block of blocks) {
    if (
      block.start >= node.start &&
      block.start < node.end &&
      block.end === node.end &&
      (best === null || block.start < best.start)
    ) {
      best = block;
    }
  }
  return best;
}

export function findTooManyLinesViolations(context) {
  const functions = context.nodes.filter((node) => node.kind === "function_item").sort(bySpan);
  const blocks = context.nodes.filter((node) => node.kind === "block").sort(bySpan);
  const limit = context.config.tooManyLines;
  const violations = [];
  for (const node of functions) {
    const body = findFunctionBody(node, blocks);
    if (body === null) {
      continue;
    }
    const value = countFunctionBodyLines(context.decode(body));
    if (value <= limit || context.isExempt(TOO_MANY_LINES_RULE, context.indexRange(node))) {
      continue;
    }
    violations.push({
      line: node.line,
      endLine: node.endLine,
      column: node.column,
      rule: TOO_MANY_LINES_RULE,
      message: `this function has too many lines (${value}/${limit}); do not add allow or expect`,
    });
  }
  return violations;
}
