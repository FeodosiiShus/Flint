import { maskRust } from "./masking.js";

export const COGNITIVE_LIMIT_RULE = "clippy::cognitive_complexity limit";
export const COGNITIVE_LIMIT_MESSAGE =
  "change the code instead of switching off cognitive_complexity; split the function instead of raising the clippy::cognitive_complexity limit for one item";

const COGNITIVE_LIMIT = /\bclippy\s*::\s*cognitive_complexity\s*=/;

/** The offset where `text` sets a `clippy::cognitive_complexity` limit, or -1. */
export function cognitiveComplexityLimitIndex(text) {
  const match = COGNITIVE_LIMIT.exec(maskRust(text, true));
  return match === null ? -1 : match.index;
}

export function hasCognitiveComplexityLimit(text) {
  return cognitiveComplexityLimitIndex(text) !== -1;
}

/** The lines of `source` that set a `clippy::cognitive_complexity` limit attribute. */
export function cognitiveComplexityLimitLines(source) {
  const masked = maskRust(source, true);
  const pattern = new RegExp(COGNITIVE_LIMIT.source, "g");
  const lines = [];
  let line = 1;
  let cursor = 0;
  for (const match of masked.matchAll(pattern)) {
    while (cursor < match.index) {
      if (masked[cursor] === "\n") {
        line += 1;
      }
      cursor += 1;
    }
    lines.push(line);
  }
  return lines;
}
