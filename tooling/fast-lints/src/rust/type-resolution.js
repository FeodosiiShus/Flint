import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { createCrateRoots } from "./crate-roots.js";
import { parseTypeModules } from "./items.js";
import { parseRustModuleInfo } from "./module-declarations.js";

function readText(absolutePath) {
  try {
    return readFileSync(absolutePath, "utf8");
  } catch {
    return null;
  }
}

function rustFilesIn(context, directory) {
  if (context.dirCache.has(directory)) {
    return context.dirCache.get(directory);
  }
  let entries = [];
  try {
    entries = readdirSync(directory, { withFileTypes: true })
      .filter((entry) => entry.isFile() && entry.name.endsWith(".rs"))
      .map((entry) => path.join(directory, entry.name))
      .sort();
  } catch {
    entries = [];
  }
  context.dirCache.set(directory, entries);
  return entries;
}

function childDirectories(context, directory) {
  if (context.childCache.has(directory)) {
    return context.childCache.get(directory);
  }
  let entries = [];
  try {
    entries = readdirSync(directory, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map((entry) => path.join(directory, entry.name))
      .sort();
  } catch {
    entries = [];
  }
  context.childCache.set(directory, entries);
  return entries;
}

/** Every `.rs` file at or below `directory`, the walk bounded to `rootAbs`. */
function rustFilesBelow(context, directory) {
  const top = path.resolve(directory);
  const found = [];
  const visit = (current) => {
    if (current !== context.rootAbs && !current.startsWith(`${context.rootAbs}${path.sep}`)) {
      return;
    }
    found.push(...rustFilesIn(context, current));
    for (const child of childDirectories(context, current)) {
      visit(child);
    }
  };
  visit(top);
  return found.sort();
}

function parsedFile(context, absolutePath) {
  const resolved = path.resolve(absolutePath);
  if (context.fileCache.has(resolved)) {
    return context.fileCache.get(resolved);
  }
  const source = readText(resolved);
  const parsed = source === null ? null : parseTypeModules(source);
  context.fileCache.set(resolved, parsed);
  return parsed;
}

function moduleInfo(context, absolutePath) {
  const resolved = path.resolve(absolutePath);
  if (context.infoCache.has(resolved)) {
    return context.infoCache.get(resolved);
  }
  const source = readText(resolved);
  const info = source === null ? null : parseRustModuleInfo(source);
  context.infoCache.set(resolved, info);
  return info;
}

/**
 * The module a `mod name;` in `parentAbs` stands for: a file, or an inline
 * module with the same name in the parent. A `#[path]` attribute moves the
 * file; `crate-roots` style declarations carry it on the declaration.
 */
function declaredChildFile(context, parentAbs, declaration) {
  const parentDirectory = path.dirname(parentAbs);
  const parentBase = path.basename(parentAbs);
  const parentStem = parentBase.endsWith(".rs") ? parentBase.slice(0, -3) : parentBase;
  const isModuleFile = parentBase === "mod.rs";
  const isCrateRoot = context.crateRoots.isCrateRootFile(parentAbs);
  const base = isModuleFile || isCrateRoot ? parentDirectory : path.join(parentDirectory, parentStem);
  const inline = declaration.inlineNames ?? [];
  if (declaration.pathAttr !== null && declaration.pathAttr !== undefined) {
    return path.resolve(inline.length > 0 ? path.join(base, ...inline) : base, declaration.pathAttr);
  }
  const directory = inline.length === 0 ? base : path.join(base, ...inline);
  const direct = path.join(directory, `${declaration.name}.rs`);
  if (existsSync(direct)) {
    return direct;
  }
  const nested = path.join(directory, declaration.name, "mod.rs");
  return existsSync(nested) ? nested : direct;
}

/**
 * The path from a crate root down to `absolutePath`, or null when this root
 * does not reach it. A lib+bin crate has several roots, so the cache is
 * keyed by the root as well as the target.
 */
function modulePathFromRoot(context, rootAbs, absolutePath) {
  const target = path.resolve(absolutePath);
  const root = path.resolve(rootAbs);
  if (root === target) {
    return [];
  }
  const key = `${root}\0${target}`;
  if (context.rootPathCache.has(key)) {
    return context.rootPathCache.get(key);
  }
  context.rootPathCache.set(key, null);
  const result = searchFromRoot(context, root, target, new Set());
  context.rootPathCache.set(key, result);
  return result;
}

function searchFromRoot(context, rootAbs, target, visiting) {
  if (visiting.has(target)) {
    return null;
  }
  visiting.add(path.resolve(rootAbs));
  const info = moduleInfo(context, rootAbs);
  if (info === null) {
    return null;
  }
  for (const declaration of info.declarations) {
    const child = declaredChildFile(context, rootAbs, declaration);
    const head = [...(declaration.inlineNames ?? []), declaration.name];
    if (path.resolve(child) === path.resolve(target)) {
      return head;
    }
    if (existsSync(child)) {
      const rest = searchFromRoot(context, child, target, visiting);
      if (rest !== null) {
        return [...head, ...rest];
      }
    }
  }
  // A file declared inside an inline module of this root stands in that module.
  for (const declaration of info.declarations) {
    if (declaration.inlineNames.length === 0) {
      continue;
    }
    const child = declaredChildFile(context, rootAbs, declaration);
    const head = [...declaration.inlineNames, declaration.name];
    if (path.resolve(child) === path.resolve(target)) {
      return head;
    }
    if (existsSync(child)) {
      const rest = searchFromRoot(context, child, target, visiting);
      if (rest !== null) {
        return [...head, ...rest];
      }
    }
  }
  return null;
}

/**
 * The crate root above `absolutePath`, for the recursion guard in
 * `modulePathFromRoot`. A `lib.rs`/`main.rs`/`build.rs` found walking up wins;
 * a `mod.rs` is only a directory module, remembered as a fallback while the
 * walk continues to the crate root. A `[lib] path` root is not returned here:
 * a lib+bin crate has two roots, and only the one that reaches the file places
 * it — `moduleOfFile` tries each of the manifest's roots itself.
 */
function findCrateRoot(context, absolutePath) {
  const resolved = path.resolve(absolutePath);
  if (context.crateRoots.isCrateRootFile(resolved)) {
    return resolved;
  }
  let current = path.dirname(resolved);
  let fallback = null;
  for (;;) {
    for (const candidate of ["lib.rs", "main.rs", "build.rs"]) {
      const file = path.join(current, candidate);
      if (existsSync(file)) {
        return file;
      }
    }
    const modFile = path.join(current, "mod.rs");
    if (fallback === null && existsSync(modFile)) {
      fallback = modFile;
    }
    if (current === context.rootAbs || path.dirname(current) === current) {
      return fallback;
    }
    current = path.dirname(current);
  }
}

/**
 * Every crate root that can place `absolutePath`: the nearest manifest's
 * roots in order — a `[lib] path = "src/<crate>.rs"` root included, which
 * most crates use instead of `src/lib.rs` — then the walk-up root. The file
 * itself stands in no module when it is one of these roots.
 */
function crateRootsForFile(context, absolutePath) {
  const resolved = path.resolve(absolutePath);
  const roots = [];
  const add = (candidate) => {
    const file = path.resolve(candidate);
    if (file !== resolved && !roots.includes(file)) {
      roots.push(file);
    }
  };
  const manifest = context.crateRoots.nearestManifest(path.dirname(resolved));
  if (manifest !== null) {
    const lib = context.crateRoots.libRoot(manifest);
    if (lib !== null) {
      add(lib);
    }
  }
  const walked = findCrateRoot(context, resolved);
  if (walked !== null) {
    add(walked);
  }
  return roots;
}

/**
 * The module path of the type declared at `line` in `file` (relative to the
 * repository root): the file's place in its crate, then the chain of inline
 * modules around the declaration. Null when the file cannot be placed.
 */
export function createTypeResolver(root) {
  const context = {
    rootAbs: path.resolve(root),
    fileCache: new Map(),
    infoCache: new Map(),
    dirCache: new Map(),
    childCache: new Map(),
    rootPathCache: new Map(),
    crateRoots: createCrateRoots(path.resolve(root)),
    fileModuleCache: new Map(),
    crateFileCache: new Map(),
    uniqueCache: new Map(),
  };

  function moduleOfFile(relativeFile) {
    const absolute = path.join(context.rootAbs, relativeFile);
    if (context.fileModuleCache.has(absolute)) {
      return context.fileModuleCache.get(absolute);
    }
    context.fileModuleCache.set(absolute, null);
    // A lib+bin crate has several roots; the file stands in the first one
    // whose module graph reaches it, and in no module when it is a root.
    let result = null;
    if (context.crateRoots.isCrateRootFile(absolute)) {
      result = [];
    }
    for (const rootFile of result === null ? crateRootsForFile(context, absolute) : []) {
      if (!existsSync(rootFile)) {
        continue;
      }
      const fromRoot = modulePathFromRoot(context, rootFile, absolute);
      if (fromRoot !== null) {
        result = fromRoot;
        break;
      }
    }
    context.fileModuleCache.set(absolute, result);
    return result;
  }

  function declarationModuleOf(relativeFile, name, line) {
    const parsed = parsedFile(context, path.join(context.rootAbs, relativeFile));
    if (parsed === null) {
      return null;
    }
    const declaration = parsed.declarations.find((entry) => entry.name === name && entry.line === line);
    if (declaration === undefined) {
      return null;
    }
    const fileModule = moduleOfFile(relativeFile);
    if (fileModule === null) {
      return null;
    }
    return [...fileModule, ...declaration.module];
  }

  /**
   * The inline-module chain of the declaration at `line` in `relativeFile`,
   * without the file's own module. Null when it cannot be read there.
   */
  function inlineModuleOfDeclaration(relativeFile, name, line) {
    const parsed = parsedFile(context, path.join(context.rootAbs, relativeFile));
    if (parsed === null) {
      return null;
    }
    const declaration = parsed.declarations.find((entry) => entry.name === name && entry.line === line);
    return declaration === undefined ? null : declaration.module;
  }

  /** The module of the type `name` declared in `relativeFile`, wherever it stands there. */
  function moduleOfDeclaration(relativeFile, name) {
    const parsed = parsedFile(context, path.join(context.rootAbs, relativeFile));
    if (parsed === null) {
      return null;
    }
    const declaration = parsed.declarations.find((entry) => entry.name === name);
    if (declaration === undefined) {
      return null;
    }
    const fileModule = moduleOfFile(relativeFile);
    if (fileModule === null) {
      return null;
    }
    return [...fileModule, ...declaration.module];
  }

  /** The crate directory holding `relativeFile`: its crate root's directory. */
  function crateDirectoryOf(relativeFile) {
    const absolute = path.join(context.rootAbs, relativeFile);
    const manifest = context.crateRoots.nearestManifest(path.dirname(absolute));
    if (manifest !== null) {
      return path.dirname(manifest);
    }
    const rootFile = findCrateRoot(context, absolute);
    return rootFile === null ? path.dirname(absolute) : path.dirname(rootFile);
  }

  /** Every Rust file of the crate `relativeFile` stands in, by directory walk from the crate root. */
  function crateFilesOf(relativeFile) {
    const directory = crateDirectoryOf(relativeFile);
    if (context.crateFileCache.has(directory)) {
      return context.crateFileCache.get(directory);
    }
    const files = rustFilesBelow(context, directory).map((file) => path.relative(context.rootAbs, file));
    context.crateFileCache.set(directory, files);
    return files;
  }

  /**
   * Whether `name` is declared exactly once in the crate of `relativeFile`,
   * at module `expectedModule` when one is given. A fallback for layouts
   * whose module graph the resolver cannot walk; the name must be unique in
   * the whole crate, so a second type of the same name anywhere refutes it.
   */
  function declaredOnceInCrate(relativeFile, name, expectedModule) {
    const cacheKey = `${relativeFile}\0${name}\0${expectedModule?.join("\0") ?? ""}`;
    if (context.uniqueCache.has(cacheKey)) {
      return context.uniqueCache.get(cacheKey);
    }
    const result = declaredOnceInCrateUncached(relativeFile, name, expectedModule);
    context.uniqueCache.set(cacheKey, result);
    return result;
  }

  function declaredOnceInCrateUncached(relativeFile, name, expectedModule) {
    const matches = [];
    for (const file of crateFilesOf(relativeFile)) {
      const parsed = parsedFile(context, path.join(context.rootAbs, file));
      if (parsed === null) {
        continue;
      }
      for (const declaration of parsed.declarations) {
        if (declaration.name !== name) {
          continue;
        }
        const modulePath = moduleOfDeclaration(file, name);
        matches.push({ file, declaration, modulePath });
      }
    }
    if (matches.length !== 1) {
      return false;
    }
    if (expectedModule === undefined) {
      return true;
    }
    const found = matches[0].modulePath;
    return (
      found !== null &&
      found.length === expectedModule.length &&
      found.every((segment, index) => segment === expectedModule[index])
    );
  }

  return {
    parsedFile,
    moduleOfFile,
    declarationModuleOf,
    inlineModuleOfDeclaration,
    moduleOfDeclaration,
    crateDirectoryOf,
    crateFilesOf,
    declaredOnceInCrate,
  };
}
