import { expect, test } from "bun:test";
import { parseTypeModules, implTargetModules, implMatchesDeclaration } from "../src/rust/items.js";

function implOf(source) {
  const parsed = parseTypeModules(source);
  return { parsed, impl: parsed.impls[0], uses: parsed.uses };
}

test("parseTypeModules reads declarations, impl paths, uses and inline modules", () => {
  const parsed = parseTypeModules(
    "use crate::a::Many;\n" +
      "pub struct Many;\n" +
      "mod inner {\n    pub struct Many;\n    impl super::Many {}\n    impl Many {}\n}\n",
  );
  expect(parsed.declarations).toEqual([
    { name: "Many", line: 2, module: [] },
    { name: "Many", line: 4, module: ["inner"] },
  ]);
  expect(parsed.impls.map((entry) => [entry.name, entry.path, entry.module])).toEqual([
    ["Many", ["super", "Many"], ["inner"]],
    ["Many", ["Many"], ["inner"]],
  ]);
  expect(parsed.uses).toEqual([
    { local: "Many", path: ["crate", "a", "Many"], glob: false, module: [] },
  ]);
});

test("a qualified impl resolves to the module its path names", () => {
  const { impl, uses } = implOf("mod inner {\n    impl super::Many {}\n}\n");
  expect(implMatchesDeclaration(impl, [], uses)).toBe(true);
  expect(implMatchesDeclaration(impl, ["inner"], uses)).toBe(false);
});

test("a bare impl in a submodule does not resolve to the parent type", () => {
  const { impl, uses } = implOf("mod inner {\n    impl Many {}\n}\n");
  expect(implMatchesDeclaration(impl, [], uses)).toBe(false);
  expect(implMatchesDeclaration(impl, ["inner"], uses)).toBe(true);
});

test("a bare impl resolves through a use import", () => {
  const { impl, uses } = implOf("mod b {\n    use crate::a::Many;\n    impl Many {}\n}\n");
  // The import is the only candidate that names a different module; the
  // importing module's own bare name is kept as a candidate too, because a
  // local type of that name shadows the import.
  expect(implMatchesDeclaration(impl, ["a"], uses)).toBe(true);
  expect(implMatchesDeclaration(impl, ["b"], uses)).toBe(true);
  expect(implMatchesDeclaration(impl, ["c"], uses)).toBe(false);
});

test("a glob import brings the type of the globbed module into scope", () => {
  const { impl, uses } = implOf("use crate::a::*;\nimpl Many {}\n");
  expect(implMatchesDeclaration(impl, ["a"], uses)).toBe(true);
  expect(implMatchesDeclaration(impl, ["b"], uses)).toBe(false);
});

test("an import elsewhere in the file does not bring a bare impl's name into scope", () => {
  const { impl, uses } = implOf("use crate::a::Many;\nmod inner {\n    pub struct Many;\n    impl Many {}\n}\n");
  expect(implMatchesDeclaration(impl, ["a"], uses)).toBe(false);
  expect(implMatchesDeclaration(impl, ["inner"], uses)).toBe(true);
});

test("a glob import in another module does not bring a bare impl's name into scope", () => {
  const { impl, uses } = implOf("mod g {\n    use crate::a::*;\n}\nmod inner {\n    impl Many {}\n}\n");
  expect(implMatchesDeclaration(impl, ["a"], uses)).toBe(false);
  expect(implMatchesDeclaration(impl, ["inner"], uses)).toBe(true);
});

test("implTargetModules resolves crate, self and super paths", () => {
  const cases = [
    ["impl crate::a::Many {}\n", ["x"], [["a"]]],
    ["impl self::Many {}\n", ["x"], [["x"]]],
    ["impl super::Many {}\n", ["x", "y"], [["x"]]],
    ["impl super::super::Many {}\n", ["x", "y"], [[]]],
  ];
  for (const [source, modulePath, expected] of cases) {
    const parsed = parseTypeModules(source);
    const impl = { ...parsed.impls[0], module: modulePath };
    expect(implTargetModules(impl, parsed.uses)).toEqual(expected);
  }
});
