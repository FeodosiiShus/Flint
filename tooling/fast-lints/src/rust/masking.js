/**
 * The same text with string literals blanked (and comments too, if asked), keeping newlines and
 * length, so a search cannot see words inside a string or a comment, and positions still match.
 */
export function maskRust(source, maskComments) {
  let result = "";
  let index = 0;
  const blank = (text) => text.replace(/[^\n]/g, " ");
  while (index < source.length) {
    const rest = source.slice(index);
    if (rest.startsWith("//")) {
      const end = rest.indexOf("\n");
      const comment = end === -1 ? rest : rest.slice(0, end);
      result += maskComments ? blank(comment) : comment;
      index += comment.length;
      continue;
    }
    if (rest.startsWith("/*")) {
      let depth = 0;
      let end = 0;
      while ((end < rest.length && depth > 0) || end === 0) {
        if (rest.startsWith("/*", end)) { depth += 1; end += 2; }
        else if (rest.startsWith("*/", end)) { depth -= 1; end += 2; }
        else end += 1;
        if (depth === 0 && end >= 2) break;
      }
      const comment = rest.slice(0, end);
      result += maskComments ? blank(comment) : comment;
      index += comment.length;
      continue;
    }
    const rawString = /^(?:b|c)?r(#+)"/.exec(rest);
    if (rawString !== null) {
      const closing = `"${rawString[1]}`;
      const closeAt = rest.indexOf(closing, rawString[0].length);
      const literal = closeAt === -1 ? rest : rest.slice(0, closeAt + closing.length);
      result += blank(literal);
      index += literal.length;
      continue;
    }
    if (source[index] === '"') {
      let end = index + 1;
      while (end < source.length && source[end] !== '"') {
        end += source[end] === "\\" ? 2 : 1;
      }
      end += 1;
      result += blank(source.slice(index, end));
      index = end;
      continue;
    }
    const charLiteral = /^'(?:\\.|[^'\\])'/.exec(rest);
    if (charLiteral !== null) {
      result += blank(charLiteral[0]);
      index += charLiteral[0].length;
      continue;
    }
    result += source[index];
    index += 1;
  }
  return result;
}
